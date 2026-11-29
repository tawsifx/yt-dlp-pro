//! France TV extractors (`francetv.py`):
//! - `FranceTVIE`
//! - `FranceTVSiteIE`
//! - `FranceTVInfoIE`

use std::sync::OnceLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::util::{
    determine_ext, extract_html_meta, extract_json_after_marker, json_bool, json_f64, json_i64,
    json_str, make_format, parse_iso8601, parse_json_value, push_subtitle,
};

fn francetv_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^francetv:(?P<id>[^@#]+)").expect("valid FranceTVIE regex"))
}

fn francetv_site_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^https?://(?:(?:www\.)?france\.tv|mobile\.france\.tv)/(?:[^/]+/)*(?P<id>[^/]+)\.html",
        )
        .expect("valid FranceTVSiteIE regex")
    })
}

fn francetv_info_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^https?://(?:www|mobile|france3-regions)\.france(?:tv)?info\.fr/(?:[^/?#]+/)*(?P<id>[^/?#&.]+)",
        )
        .expect("valid FranceTVInfoIE regex")
    })
}

/// Extract video ID from a `FranceTVIE` (`francetv:<id>`) URL.
pub fn extract_francetv_id(url: &str) -> Option<String> {
    francetv_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract display ID from a `FranceTVSiteIE` URL.
pub fn extract_francetv_site_id(url: &str) -> Option<String> {
    francetv_site_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract display ID from a `FranceTVInfoIE` URL.
pub fn extract_francetv_info_id(url: &str) -> Option<String> {
    francetv_info_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Parse FranceTV `k7.ftven.fr/videos/{id}` JSON into [`InfoDict`].
pub fn parse_francetv_video_json(
    json_input: &str,
    video_id: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_input, "FranceTV video JSON")?;

    if let Some(code) = json_i64(&root, "code") {
        if code == 2009 {
            return Err(ExtractorError::extractor(
                "Video is geo-restricted to FR",
                true,
            ));
        }
        let msg = json_str(&root, "message").unwrap_or("FranceTV API error");
        return Err(ExtractorError::extractor(
            format!("FranceTV error {code}: {msg}"),
            true,
        ));
    }

    let video = root
        .get("video")
        .ok_or_else(|| ExtractorError::MissingField("video".to_owned()))?;
    let meta = root.get("meta").unwrap_or(&Value::Null);

    let mut formats = Vec::new();
    if let Some(v_url) = json_str(video, "url") {
        let fmt_name = json_str(video, "format").unwrap_or("hls");
        let ext = determine_ext(v_url).unwrap_or_else(|| {
            if fmt_name.contains("dash") {
                "mpd".to_owned()
            } else {
                "m3u8".to_owned()
            }
        });
        let mut fmt = make_format(fmt_name, v_url, ext);
        if fmt_name.contains("hls") {
            fmt.protocol = Some("m3u8_native".to_owned());
        } else if fmt_name.contains("dash") {
            fmt.protocol = Some("http_dash_segments".to_owned());
        }
        formats.push(fmt);
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(subs) = root.get("subtitles").and_then(Value::as_array) {
        for sub in subs {
            if let Some(sub_url) = json_str(sub, "url") {
                let lang = json_str(sub, "language").unwrap_or("fr");
                let ext = json_str(sub, "format")
                    .or_else(|| determine_ext(sub_url).as_deref().map(|_| ""))
                    .and_then(|s| {
                        if s.is_empty() {
                            None
                        } else {
                            Some(s.to_owned())
                        }
                    })
                    .unwrap_or_else(|| determine_ext(sub_url).unwrap_or_else(|| "vtt".to_owned()));
                push_subtitle(
                    &mut subtitles,
                    lang,
                    Subtitle {
                        url: Some(sub_url.to_owned()),
                        ext,
                        ..Subtitle::default()
                    },
                );
            }
        }
    }

    let mut thumbnails = Vec::new();
    if let Some(img) = json_str(meta, "image_url") {
        thumbnails.push(Thumbnail {
            url: img.to_owned(),
            ..Thumbnail::default()
        });
    }

    let title = json_str(meta, "title").unwrap_or(video_id).to_owned();
    let is_live = json_bool(video, "is_live").unwrap_or(false);

    let mut extra = IndexMap::new();
    if let Some(sub_title) = json_str(meta, "additional_title") {
        extra.insert("episode".to_owned(), json!(sub_title));
    }

    Ok(InfoDict {
        id: json_str(meta, "id").unwrap_or(video_id).to_owned(),
        title,
        extractor: Some("FranceTV".to_owned()),
        extractor_key: Some("FranceTV".to_owned()),
        description: json_str(meta, "description").map(str::to_owned),
        duration: json_f64(video, "duration"),
        timestamp: json_str(meta, "broadcasted_at").and_then(parse_iso8601),
        is_live: Some(is_live),
        live_status: Some(if is_live { "is_live" } else { "not_live" }.to_owned()),
        formats,
        subtitles,
        thumbnails,
        extra,
        ..InfoDict::default()
    })
}

/// Extract embedded FranceTV video ID from a `france.tv` or `franceinfo.fr` HTML page.
pub fn extract_francetv_id_from_html(html: &str) -> Option<String> {
    static NEXT_V13_RE: OnceLock<Regex> = OnceLock::new();
    let re = NEXT_V13_RE
        .get_or_init(|| Regex::new(r"(?i)options\s*[:=]\s*").expect("valid options marker"));
    if let Some(json_str_slice) = extract_json_after_marker(html, re)
        && let Ok(val) = serde_json::from_str::<Value>(json_str_slice)
        && let Some(id) = json_str(&val, "id")
    {
        return Some(id.to_owned());
    }

    static DATA_VIDEO_RE: OnceLock<Regex> = OnceLock::new();
    let data_re = DATA_VIDEO_RE.get_or_init(|| {
        Regex::new(r#"(?i)data-main-video=["'](?P<id>[0-9a-f-]{8,}|[^"']+)["']"#)
            .expect("valid data-main-video regex")
    });
    if let Some(caps) = data_re.captures(html)
        && let Some(id) = caps.name("id")
    {
        return Some(id.as_str().to_owned());
    }
    None
}

/// `FranceTVIE` (`francetv:<id>`).
pub struct FranceTVIE;

impl InfoExtractor for FranceTVIE {
    fn ie_key(&self) -> &'static str {
        "FranceTV"
    }

    fn suitable(&self, url: &str) -> bool {
        francetv_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id = extract_francetv_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "FranceTVIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        parse_francetv_video_json(json_body, &video_id)
    }
}

/// `FranceTVSiteIE` (`france.tv/.../*.html`).
pub struct FranceTVSiteIE;

impl InfoExtractor for FranceTVSiteIE {
    fn ie_key(&self) -> &'static str {
        "FranceTVSite"
    }

    fn suitable(&self, url: &str) -> bool {
        francetv_site_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let display_id = extract_francetv_site_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        if let Some(json_body) = ctx.player_response_json.as_deref() {
            let mut info = parse_francetv_video_json(json_body, &display_id)?;
            info.webpage_url = Some(url.to_owned());
            return Ok(info);
        }
        let html = ctx.webpage.as_deref().ok_or_else(|| {
            ExtractorError::MissingField(
                "FranceTVSiteIE requires webpage or player_response_json".to_owned(),
            )
        })?;
        let video_id = extract_francetv_id_from_html(html)
            .ok_or_else(|| ExtractorError::MissingField("FranceTV video id in HTML".to_owned()))?;
        Ok(InfoDict {
            id: video_id,
            title: extract_html_meta(html, "og:title").unwrap_or(display_id),
            description: extract_html_meta(html, "og:description"),
            webpage_url: Some(url.to_owned()),
            extractor: Some(self.ie_key().to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            ..InfoDict::default()
        })
    }
}

/// `FranceTVInfoIE` (`franceinfo.fr` / `francetvinfo.fr`).
pub struct FranceTVInfoIE;

impl InfoExtractor for FranceTVInfoIE {
    fn ie_key(&self) -> &'static str {
        "FranceTVInfo"
    }

    fn suitable(&self, url: &str) -> bool {
        francetv_info_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let display_id = extract_francetv_info_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        if let Some(json_body) = ctx.player_response_json.as_deref() {
            let mut info = parse_francetv_video_json(json_body, &display_id)?;
            info.webpage_url = Some(url.to_owned());
            return Ok(info);
        }
        let html = ctx.webpage.as_deref().ok_or_else(|| {
            ExtractorError::MissingField(
                "FranceTVInfoIE requires webpage or player_response_json".to_owned(),
            )
        })?;
        let video_id = extract_francetv_id_from_html(html).unwrap_or_else(|| display_id.clone());
        Ok(InfoDict {
            id: video_id,
            title: extract_html_meta(html, "og:title").unwrap_or(display_id),
            description: extract_html_meta(html, "og:description"),
            webpage_url: Some(url.to_owned()),
            extractor: Some(self.ie_key().to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            ..InfoDict::default()
        })
    }
}
