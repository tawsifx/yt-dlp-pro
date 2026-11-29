//! SVT / SVT Play extractors (`svt.py`):
//! - `SVTIE`
//! - `SVTPlayIE`
//! - `SVTSeriesIE`
//! - `SVTPageIE`

use std::sync::OnceLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{ExtractionContext, ExtractorError, InfoDict, InfoExtractor, Subtitle};

use crate::util::{
    determine_ext, extract_html_meta, json_bool, json_f64, json_i64, json_str, make_format,
    parse_iso8601, parse_json_value, push_subtitle,
};

fn svt_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^https?://(?:www\.)?svt\.se/videoplayer-embed/(?P<id>[^/?#&]+)")
            .expect("valid SVTIE regex")
    })
}

fn svt_play_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:(?:svt:|https?://(?:www\.)?svt\.se/barnkanalen/barnplay/[^/]+/)(?P<svt_id>[^/?#&]+)|https?://(?:www\.)?(?:svtplay|oppetarkiv)\.se/(?:video|klipp|kanaler)/(?P<id>[^/?#&]+)(?:.*?(?:modalId|id)=(?P<modal_id>[\da-zA-Z-]+))?)",
        )
        .expect("valid SVTPlayIE regex")
    })
}

fn svt_series_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^https?://(?:www\.)?svtplay\.se/(?P<id>[^/?&#]+)(?:.+?\btab=(?P<season_slug>[^&#]+))?",
        )
        .expect("valid SVTSeriesIE regex")
    })
}

fn svt_page_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^https?://(?:www\.)?svt\.se/(?:[^/?#]+/)*(?P<id>[^/?&#]+)")
            .expect("valid SVTPageIE regex")
    })
}

/// Extract video ID from an `SVTIE` embed URL.
pub fn extract_svt_embed_id(url: &str) -> Option<String> {
    svt_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract video ID from an `SVTPlayIE` URL.
pub fn extract_svt_play_id(url: &str) -> Option<String> {
    let caps = svt_play_re().captures(url)?;
    caps.name("svt_id")
        .or_else(|| caps.name("modal_id"))
        .or_else(|| caps.name("id"))
        .map(|m| m.as_str().to_owned())
}

/// Extract series slug from an `SVTSeriesIE` URL (excluding `SVTPlayIE` URLs).
pub fn extract_svt_series_id(url: &str) -> Option<String> {
    if svt_play_re().is_match(url) {
        return None;
    }
    svt_series_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract article/page ID from an `SVTPageIE` URL.
pub fn extract_svt_page_id(url: &str) -> Option<String> {
    if svt_re().is_match(url) || svt_play_re().is_match(url) {
        return None;
    }
    svt_page_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Parse SVT video API JSON (`https://api.svt.se/video/{id}`) into [`InfoDict`].
pub fn parse_svt_video_json(json_input: &str, video_id: &str) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_input, "SVT video JSON")?;
    let is_live = json_bool(&root, "live")
        .or_else(|| json_bool(&root, "simulcast"))
        .unwrap_or(false);

    let mut formats = Vec::new();
    if let Some(refs) = root.get("videoReferences").and_then(Value::as_array) {
        for vr in refs {
            let Some(vurl) = json_str(vr, "url") else {
                continue;
            };
            let player_type = json_str(vr, "playerType")
                .or_else(|| json_str(vr, "format"))
                .unwrap_or("default");
            let ext = determine_ext(vurl).unwrap_or_else(|| "mp4".to_owned());
            let mut fmt = make_format(player_type, vurl, ext.clone());
            if ext == "m3u8" {
                fmt.protocol = Some(if is_live { "m3u8" } else { "m3u8_native" }.to_owned());
            } else if ext == "mpd" {
                fmt.protocol = Some("http_dash_segments".to_owned());
            }
            formats.push(fmt);
        }
    }

    if formats.is_empty()
        && root
            .pointer("/rights/geoBlockedSweden")
            .and_then(Value::as_bool)
            == Some(true)
    {
        return Err(ExtractorError::extractor(
            "This video is only available in Sweden",
            true,
        ));
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    let sub_refs = root
        .get("subtitles")
        .or_else(|| root.get("subtitleReferences"))
        .and_then(Value::as_array);
    if let Some(subs) = sub_refs {
        for sr in subs {
            if let Some(surl) = json_str(sr, "url") {
                let lang = json_str(sr, "language").unwrap_or("sv");
                let fixed_lang = if surl.contains("text-open") {
                    format!("{lang}-forced")
                } else {
                    lang.to_owned()
                };
                let ext = if determine_ext(surl).as_deref() == Some("m3u8") {
                    "vtt".to_owned()
                } else {
                    determine_ext(surl).unwrap_or_else(|| "vtt".to_owned())
                };
                push_subtitle(
                    &mut subtitles,
                    &fixed_lang,
                    Subtitle {
                        url: Some(surl.to_owned()),
                        ext,
                        ..Subtitle::default()
                    },
                );
            }
        }
    }

    let title = json_str(&root, "title")
        .or_else(|| json_str(&root, "episodeTitle"))
        .or_else(|| json_str(&root, "programTitle"))
        .unwrap_or(video_id)
        .to_owned();
    let duration = json_f64(&root, "materialLength").or_else(|| json_f64(&root, "contentDuration"));
    let timestamp = root
        .pointer("/rights/validFrom")
        .and_then(Value::as_str)
        .and_then(parse_iso8601);

    let mut extra = IndexMap::new();
    if let Some(series) = json_str(&root, "programTitle") {
        extra.insert("series".to_owned(), json!(series));
    }
    if let Some(ep) = json_str(&root, "episodeTitle") {
        extra.insert("episode".to_owned(), json!(ep));
    }
    if let Some(snum) = json_i64(&root, "season") {
        extra.insert("season_number".to_owned(), json!(snum));
    }
    if let Some(enum_) = json_i64(&root, "episodeNumber") {
        extra.insert("episode_number".to_owned(), json!(enum_));
    }

    Ok(InfoDict {
        id: json_str(&root, "svtId").unwrap_or(video_id).to_owned(),
        title,
        extractor: Some("SVTPlay".to_owned()),
        extractor_key: Some("SVTPlay".to_owned()),
        duration,
        timestamp,
        is_live: Some(is_live),
        live_status: Some(if is_live { "is_live" } else { "not_live" }.to_owned()),
        formats,
        subtitles,
        extra,
        ..InfoDict::default()
    })
}

/// `SVTIE` (`svt.se/videoplayer-embed/...`).
pub struct SVTIE;

impl InfoExtractor for SVTIE {
    fn ie_key(&self) -> &'static str {
        "SVT"
    }

    fn suitable(&self, url: &str) -> bool {
        svt_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id = extract_svt_embed_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "SVTIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_svt_video_json(json_body, &video_id)?;
        info.extractor = Some(self.ie_key().to_owned());
        info.extractor_key = Some(self.ie_key().to_owned());
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}

/// `SVTPlayIE` (`svtplay.se/video/...`, `oppetarkiv.se/...`, `svt:<id>`).
pub struct SVTPlayIE;

impl InfoExtractor for SVTPlayIE {
    fn ie_key(&self) -> &'static str {
        "SVTPlay"
    }

    fn suitable(&self, url: &str) -> bool {
        svt_play_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id = extract_svt_play_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "SVTPlayIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_svt_video_json(json_body, &video_id)?;
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}

/// `SVTSeriesIE` (`svtplay.se/<series>`).
pub struct SVTSeriesIE;

impl InfoExtractor for SVTSeriesIE {
    fn ie_key(&self) -> &'static str {
        "SVTSeries"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_svt_series_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let series_id = extract_svt_series_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "SVTSeriesIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let root = parse_json_value(json_body, "SVT series GraphQL")?;
        let series = root.pointer("/data/listablesBySlug/0").unwrap_or(&root);
        let title = json_str(series, "name").unwrap_or(&series_id).to_owned();
        let description = json_str(series, "longDescription")
            .or_else(|| json_str(series, "shortDescription"))
            .map(str::to_owned);

        let mut entries = Vec::new();
        if let Some(items) = series
            .pointer("/associatedContent/items")
            .and_then(Value::as_array)
        {
            for item_wrap in items {
                let item = item_wrap.get("item").unwrap_or(item_wrap);
                if let Some(svt_id) = json_str(item, "videoSvtId") {
                    entries.push(json!({
                        "id": svt_id,
                        "url": format!("svt:{svt_id}"),
                        "title": json_str(item, "name"),
                    }));
                }
            }
        }

        let mut extra = IndexMap::new();
        extra.insert("_type".to_owned(), json!("playlist"));
        extra.insert("entries".to_owned(), Value::Array(entries));

        Ok(InfoDict {
            id: json_str(series, "id").unwrap_or(&series_id).to_owned(),
            title,
            description,
            webpage_url: Some(url.to_owned()),
            extractor: Some(self.ie_key().to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            extra,
            ..InfoDict::default()
        })
    }
}

/// `SVTPageIE` (`svt.se/.../<article>`).
pub struct SVTPageIE;

impl InfoExtractor for SVTPageIE {
    fn ie_key(&self) -> &'static str {
        "SVTPage"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_svt_page_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let page_id = extract_svt_page_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let html = ctx
            .webpage
            .as_deref()
            .ok_or_else(|| ExtractorError::MissingField("SVTPageIE requires webpage".to_owned()))?;
        static VID_RE: OnceLock<Regex> = OnceLock::new();
        let re = VID_RE.get_or_init(|| {
            Regex::new(r#"data-video-id=["'](?P<id>[^"']+)["']"#)
                .expect("valid data-video-id regex")
        });
        let entries: Vec<Value> = re
            .captures_iter(html)
            .filter_map(|c| {
                c.name("id")
                    .map(|m| json!({ "id": m.as_str(), "url": format!("svt:{}", m.as_str()) }))
            })
            .collect();

        let mut extra = IndexMap::new();
        extra.insert("_type".to_owned(), json!("playlist"));
        extra.insert("entries".to_owned(), Value::Array(entries));

        Ok(InfoDict {
            id: page_id.clone(),
            title: extract_html_meta(html, "og:title").unwrap_or(page_id),
            description: extract_html_meta(html, "og:description"),
            webpage_url: Some(url.to_owned()),
            extractor: Some(self.ie_key().to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            extra,
            ..InfoDict::default()
        })
    }
}
