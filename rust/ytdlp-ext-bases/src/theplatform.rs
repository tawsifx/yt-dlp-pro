//! ThePlatform base, player, and feed extractors (`ThePlatformIE`, `ThePlatformFeedIE`).
//!
//! Mirrors `yt_dlp/extractor/theplatform.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use quick_xml::Reader;
use quick_xml::events::Event;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    Chapter, ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle,
    Thumbnail,
};

use crate::helpers::{
    context_payload, determine_ext, finalize_info, json_f64_scaled, json_i64, json_str, json_u32,
    merge_subtitles, mimetype2ext, parse_context_json, url_or_none,
};

static THEPLATFORM_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:https?://(?:link|player)\.theplatform\.com/[sp]/(?P<provider_id>[^/]+)/(?:(?:(?:[^/]+/)+select/)?(?P<media>media/(?:guid/\d+/)?)?|(?P<config>(?:[^/?]+/(?:swf|config)|onsite)/select/))?|theplatform:)(?P<id>[^/?&]+)",
    )
    .expect("valid ThePlatformIE regex")
});

static THEPLATFORM_FEED_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://feed\.theplatform\.com/f/(?P<provider_id>[^/]+)/(?P<feed_id>[^?/]+)\?(?:[^&]+&)*(?P<filter>by(?:Gui|I)d=(?P<id>[^&]+))",
    )
    .expect("valid ThePlatformFeedIE regex")
});

/// Parse ThePlatform preview metadata JSON (`_parse_theplatform_metadata`).
pub fn parse_theplatform_metadata(tp_metadata: &Value, video_id: &str) -> InfoDict {
    let title = tp_metadata
        .get("title")
        .and_then(json_str)
        .unwrap_or_else(|| video_id.to_owned());
    let description = tp_metadata.get("description").and_then(json_str);
    let thumbnail = tp_metadata
        .get("defaultThumbnailUrl")
        .and_then(json_str)
        .and_then(|s| url_or_none(Some(&s)));
    let duration = tp_metadata
        .get("duration")
        .and_then(|v| json_f64_scaled(v, 1000.0));
    let timestamp = tp_metadata
        .get("pubDate")
        .and_then(|v| json_f64_scaled(v, 1000.0))
        .map(|f| f as i64);
    let uploader = tp_metadata.get("billingCode").and_then(json_str);

    let categories = tp_metadata
        .get("categories")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter(|c| {
                    let lbl = c.get("label").and_then(json_str);
                    lbl.is_none() || lbl.as_deref() == Some("category")
                })
                .filter_map(|c| c.get("name").and_then(json_str))
                .collect()
        })
        .unwrap_or_default();

    let tags = tp_metadata
        .get("keywords")
        .and_then(json_str)
        .map(|kw| {
            kw.split([',', ';'])
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let mut chapters = Vec::new();
    if let Some(ch_arr) = tp_metadata.get("chapters").and_then(|v| v.as_array()) {
        for ch in ch_arr {
            if let (Some(start), Some(end)) = (
                ch.get("startTime").and_then(|v| json_f64_scaled(v, 1000.0)),
                ch.get("endTime").and_then(|v| json_f64_scaled(v, 1000.0)),
            ) {
                chapters.push(Chapter {
                    start_time: start,
                    end_time: end,
                    title: None,
                });
            }
        }
    }
    if chapters.len() == 1 && chapters[0].end_time == 0.0 {
        chapters.clear();
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(captions) = tp_metadata.get("captions").and_then(|v| v.as_array()) {
        for cap in captions {
            let Some(src) = cap
                .get("src")
                .and_then(json_str)
                .and_then(|s| url_or_none(Some(&s)))
            else {
                continue;
            };
            let lang = cap
                .get("lang")
                .and_then(json_str)
                .unwrap_or_else(|| "en".to_owned());
            let ext = mimetype2ext(cap.get("type").and_then(json_str).as_deref())
                .unwrap_or_else(|| determine_ext(&src));
            subtitles.entry(lang).or_default().push(Subtitle {
                url: Some(src),
                ext,
                ..Subtitle::default()
            });
        }
    }

    let mut thumbnails = Vec::new();
    if let Some(t) = thumbnail {
        thumbnails.push(Thumbnail {
            url: t,
            ..Thumbnail::default()
        });
    }

    let mut extra = IndexMap::new();
    if let Some(obj) = tp_metadata.as_object() {
        for (k, v) in obj {
            if k.ends_with("$seasonNumber")
                && let Some(n) = json_i64(v)
            {
                extra.insert("season_number".to_owned(), Value::from(n));
            } else if (k.ends_with("$episodeNumber") || k.ends_with("$airOrder"))
                && let Some(n) = json_i64(v)
            {
                extra.insert("episode_number".to_owned(), Value::from(n));
            } else if (k.ends_with("$show") || k.ends_with("$seriesTitle"))
                && let Some(s) = json_str(v)
            {
                extra.insert("series".to_owned(), Value::String(s));
            }
        }
    }

    InfoDict {
        id: video_id.to_owned(),
        title,
        description,
        uploader,
        duration,
        timestamp,
        chapters,
        subtitles,
        thumbnails,
        tags,
        categories,
        extra,
        ..InfoDict::default()
    }
}

/// Parsed SMIL `(formats, subtitles)` pair.
pub type SmilStreams = (Vec<Format>, IndexMap<String, Vec<Subtitle>>);

/// Parse a ThePlatform SMIL XML document into `(formats, subtitles)`.
pub fn parse_theplatform_smil(xml: &str) -> Result<SmilStreams, ExtractorError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut formats = Vec::new();
    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    let mut current_ref_abstract: Option<String> = None;
    let mut current_ref_src: Option<String> = None;

    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) => {
                let local_name = e.local_name().as_ref().to_owned();
                let mut attrs: IndexMap<String, String> = IndexMap::new();
                for attr in e.attributes().flatten() {
                    let k = attr.key.local_name().as_ref().to_owned();
                    let v = attr.value.into_owned();
                    attrs.insert(k, v);
                }

                match local_name.as_str() {
                    "ref" => {
                        current_ref_src = attrs.get("src").cloned();
                        current_ref_abstract = attrs.get("abstract").cloned();
                    }
                    "param" => {
                        if attrs.get("name").map(String::as_str) == Some("exception") {
                            let val = attrs.get("value").map(String::as_str).unwrap_or("");
                            if val == "GeoLocationBlocked" {
                                return Err(ExtractorError::extractor(
                                    current_ref_abstract
                                        .clone()
                                        .unwrap_or_else(|| "Geo-restricted".to_owned()),
                                    true,
                                ));
                            } else if current_ref_src
                                .as_deref()
                                .is_some_and(|s| s.contains("/errorFiles/Unavailable."))
                            {
                                return Err(ExtractorError::extractor(
                                    current_ref_abstract
                                        .clone()
                                        .unwrap_or_else(|| "Video unavailable".to_owned()),
                                    true,
                                ));
                            }
                        }
                    }
                    "video" => {
                        if let Some(src) = attrs.get("src").and_then(|s| url_or_none(Some(s))) {
                            let ext = determine_ext(&src);
                            let tbr = attrs
                                .get("system-bitrate")
                                .and_then(|s| s.parse::<f64>().ok())
                                .map(|b| b / 1000.0);
                            let width = attrs.get("width").and_then(|s| s.parse::<u32>().ok());
                            let height = attrs.get("height").and_then(|s| s.parse::<u32>().ok());
                            let protocol = match ext.as_str() {
                                "m3u8" => Some("m3u8_native".to_owned()),
                                "mpd" => Some("http_dash_segments".to_owned()),
                                _ => None,
                            };
                            let format_id = match (tbr, height) {
                                (Some(b), Some(h)) => format!("{ext}-{}k-{h}p", b as u64),
                                (Some(b), None) => format!("{ext}-{}k", b as u64),
                                (None, Some(h)) => format!("{ext}-{h}p"),
                                (None, None) => ext.clone(),
                            };
                            formats.push(Format {
                                format_id,
                                url: src,
                                ext,
                                tbr,
                                width,
                                height,
                                protocol,
                                ..Format::default()
                            });
                        }
                    }
                    "textstream" => {
                        if let Some(src) = attrs.get("src").and_then(|s| url_or_none(Some(s))) {
                            let lang = attrs
                                .get("lang")
                                .cloned()
                                .unwrap_or_else(|| "en".to_owned());
                            let ext = mimetype2ext(attrs.get("type").map(String::as_str))
                                .unwrap_or_else(|| determine_ext(&src));
                            subtitles.entry(lang).or_default().push(Subtitle {
                                url: Some(src),
                                ext,
                                ..Subtitle::default()
                            });
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(ExtractorError::parse("ThePlatform SMIL", e.to_string())),
            _ => {}
        }
        buf.clear();
    }

    Ok((formats, subtitles))
}

/// Parse a ThePlatform Feed JSON response (`ThePlatformFeedIE._extract_feed_info`).
pub fn parse_theplatform_feed(
    feed_json: &Value,
    video_id: &str,
) -> Result<InfoDict, ExtractorError> {
    let entry = feed_json
        .get("entries")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .ok_or_else(|| ExtractorError::MissingField("entries[0]".to_owned()))?;

    let mut formats = Vec::new();
    let mut duration: Option<f64> = None;

    if let Some(contents) = entry.get("media$content").and_then(|v| v.as_array()) {
        for item in contents {
            let Some(smil_url) = item
                .get("plfile$url")
                .and_then(json_str)
                .and_then(|s| url_or_none(Some(&s)))
            else {
                continue;
            };
            if duration.is_none() {
                duration = item
                    .get("plfile$duration")
                    .and_then(serde_json::Value::as_f64);
            }
            let fmt_name = item
                .get("plfile$format")
                .and_then(json_str)
                .unwrap_or_else(|| "mp4".to_owned());
            let ext = fmt_name.to_ascii_lowercase();
            formats.push(Format {
                format_id: fmt_name,
                url: smil_url,
                ext: if ext == "mpeg4" {
                    "mp4".to_owned()
                } else {
                    ext
                },
                tbr: item
                    .get("plfile$bitrate")
                    .and_then(|v| json_f64_scaled(v, 1000.0)),
                width: item.get("plfile$width").and_then(json_u32),
                height: item.get("plfile$height").and_then(json_u32),
                ..Format::default()
            });
        }
    }

    let thumbnails = entry
        .get("media$thumbnails")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|t| {
                    let url = t
                        .get("plfile$url")
                        .and_then(json_str)
                        .and_then(|s| url_or_none(Some(&s)))?;
                    Some(Thumbnail {
                        url,
                        width: t.get("plfile$width").and_then(json_u32),
                        height: t.get("plfile$height").and_then(json_u32),
                        ..Thumbnail::default()
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let timestamp = entry
        .get("media$availableDate")
        .and_then(|v| json_f64_scaled(v, 1000.0))
        .map(|f| f as i64);

    let categories = entry
        .get("media$categories")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|c| c.get("media$name").and_then(json_str))
                .collect()
        })
        .unwrap_or_default();

    let title = entry
        .get("title")
        .and_then(json_str)
        .unwrap_or_else(|| video_id.to_owned());
    let description = entry.get("description").and_then(json_str);
    let uploader = entry.get("pl1$billingCode").and_then(json_str);

    Ok(InfoDict {
        id: video_id.to_owned(),
        title,
        description,
        uploader,
        duration,
        timestamp,
        formats,
        thumbnails,
        categories,
        ..InfoDict::default()
    })
}

/// Extractor for `link.theplatform.com`, `player.theplatform.com`, and `theplatform:...` (`ThePlatformIE`).
#[derive(Debug, Default, Clone, Copy)]
pub struct ThePlatformIe;

impl ThePlatformIe {
    pub fn new() -> Self {
        Self
    }

    /// Match a ThePlatform URL and return `(provider_id, video_id)`.
    pub fn match_url(url: &str) -> Option<(String, String)> {
        let caps = THEPLATFORM_URL_RE.captures(url)?;
        let provider_id = caps
            .name("provider_id")
            .map(|m| m.as_str().to_owned())
            .unwrap_or_else(|| "dJ5BDC".to_owned());
        let video_id = caps["id"].to_owned();
        Some((provider_id, video_id))
    }
}

impl InfoExtractor for ThePlatformIe {
    fn ie_key(&self) -> &'static str {
        "ThePlatform"
    }

    fn suitable(&self, url: &str) -> bool {
        THEPLATFORM_URL_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (_provider_id, video_id) =
            Self::match_url(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let payload = context_payload(ctx)?;
        let trimmed = payload.trim();

        if trimmed.starts_with('<') {
            let (formats, subtitles) = parse_theplatform_smil(trimmed)?;
            let mut info = InfoDict {
                id: video_id.clone(),
                title: video_id,
                formats,
                subtitles,
                ..InfoDict::default()
            };
            if let Some(meta_json) = ctx.player_response_json.as_deref()
                && trimmed != meta_json.trim()
                && let Ok(val) = serde_json::from_str::<Value>(meta_json)
            {
                let mut meta_info = parse_theplatform_metadata(&val, &info.id);
                meta_info.formats = info.formats;
                merge_subtitles(&mut meta_info.subtitles, info.subtitles);
                info = meta_info;
            }
            return Ok(finalize_info(info, self.ie_key(), url));
        }

        let json_val = parse_context_json(ctx, "ThePlatform metadata")?;
        let info = parse_theplatform_metadata(&json_val, &video_id);
        Ok(finalize_info(info, self.ie_key(), url))
    }
}

/// Extractor for `feed.theplatform.com/f/...` (`ThePlatformFeedIE`).
#[derive(Debug, Default, Clone, Copy)]
pub struct ThePlatformFeedIe;

impl ThePlatformFeedIe {
    pub fn new() -> Self {
        Self
    }

    /// Match a ThePlatform feed URL and return `(provider_id, feed_id, video_id)`.
    pub fn match_url(url: &str) -> Option<(String, String, String)> {
        let caps = THEPLATFORM_FEED_URL_RE.captures(url)?;
        Some((
            caps["provider_id"].to_owned(),
            caps["feed_id"].to_owned(),
            caps["id"].to_owned(),
        ))
    }
}

impl InfoExtractor for ThePlatformFeedIe {
    fn ie_key(&self) -> &'static str {
        "ThePlatformFeed"
    }

    fn suitable(&self, url: &str) -> bool {
        THEPLATFORM_FEED_URL_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (_provider_id, _feed_id, video_id) =
            Self::match_url(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let feed_json = parse_context_json(ctx, "ThePlatform feed")?;
        let info = parse_theplatform_feed(&feed_json, &video_id)?;
        Ok(finalize_info(info, self.ie_key(), url))
    }
}
