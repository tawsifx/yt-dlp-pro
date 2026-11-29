//! JWPlatform extractor (`JWPlatformIE`) and shared JWPlayer parser.
//!
//! Mirrors `yt_dlp/extractor/jwplatform.py` and `InfoExtractor._parse_jwplayer_data`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::helpers::{
    clean_html, determine_ext, finalize_info, json_f64, json_i64, json_str, json_u32, mimetype2ext,
    parse_context_json, proto_relative_url, unescape_html, url_or_none,
};

static JWPLATFORM_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:https?://(?:content\.jwplatform|cdn\.jwplayer)\.com/(?:(?:feed|player|thumb|preview|manifest)s|jw6|v2/media)/|jwplatform:)(?P<id>[a-zA-Z0-9]{8})",
    )
    .expect("valid JWPlatformIE regex")
});

static JWPLATFORM_EMBED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?:<(?:script|iframe)[^>]+?src=\\?["']?(?P<url>(?:https?:)?//(?:content\.jwplatform|cdn\.jwplayer)\.com/players/[a-zA-Z0-9]{8})|<div\b[^>]* data-video-jw-id="(?P<id>[a-zA-Z0-9]{8})")"#,
    )
    .expect("valid JWPlatform embed regex")
});

/// Extract JWPlatform embed URLs (or `jwplatform:<id>`) from an HTML webpage.
pub fn extract_jwplayer_embed_urls(webpage: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for caps in JWPLATFORM_EMBED_RE.captures_iter(webpage) {
        if let Some(u) = caps.name("url") {
            let s = u.as_str().to_owned();
            if !urls.contains(&s) {
                urls.push(s);
            }
        } else if let Some(id) = caps.name("id") {
            let s = format!("jwplatform:{}", id.as_str());
            if !urls.contains(&s) {
                urls.push(s);
            }
        }
    }
    urls
}

/// Parse JWPlayer media/playlist JSON (`InfoExtractor._parse_jwplayer_data`).
pub fn parse_jwplayer_data(
    jwplayer_data: &Value,
    video_id: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let video_data = jwplayer_data
        .get("playlist")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.first())
        .or_else(|| jwplayer_data.get("playlist").filter(|v| v.is_object()))
        .unwrap_or(jwplayer_data);

    let this_id = video_id
        .map(str::to_owned)
        .or_else(|| video_data.get("mediaid").and_then(json_str))
        .ok_or_else(|| ExtractorError::MissingField("mediaid".to_owned()))?;

    let mut formats = Vec::new();
    let sources: Vec<&Value> = video_data
        .get("sources")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().collect())
        .unwrap_or_else(|| vec![video_data]);

    for src_obj in sources {
        let Some(raw_url) = src_obj.get("file").and_then(json_str) else {
            continue;
        };
        let src_url = proto_relative_url(&raw_url, "https:");
        let ext = mimetype2ext(src_obj.get("type").and_then(json_str).as_deref())
            .unwrap_or_else(|| determine_ext(&src_url));
        let label = src_obj.get("label").and_then(json_str);
        let protocol = match ext.as_str() {
            "m3u8" => Some("m3u8_native".to_owned()),
            "mpd" => Some("http_dash_segments".to_owned()),
            _ => None,
        };
        let format_id = label.clone().unwrap_or_else(|| ext.clone());
        formats.push(Format {
            format_id,
            format: label,
            url: src_url,
            ext,
            width: src_obj.get("width").and_then(json_u32),
            height: src_obj.get("height").and_then(json_u32),
            tbr: src_obj.get("bitrate").and_then(json_f64),
            filesize: src_obj.get("filesize").and_then(|v| v.as_u64()),
            protocol,
            ..Format::default()
        });
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(tracks) = video_data.get("tracks").and_then(|v| v.as_array()) {
        for track in tracks {
            let kind = track
                .get("kind")
                .and_then(json_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            if kind != "captions" && kind != "subtitles" {
                continue;
            }
            let Some(file) = track.get("file").and_then(json_str) else {
                continue;
            };
            let track_url = proto_relative_url(&file, "https:");
            let lang = track
                .get("label")
                .and_then(json_str)
                .unwrap_or_else(|| "en".to_owned());
            let ext = determine_ext(&track_url);
            subtitles.entry(lang).or_default().push(Subtitle {
                url: Some(track_url),
                ext,
                ..Subtitle::default()
            });
        }
    }

    let mut thumbnails = Vec::new();
    if let Some(img) = video_data
        .get("image")
        .and_then(json_str)
        .and_then(|s| url_or_none(Some(&s)))
    {
        thumbnails.push(Thumbnail {
            url: proto_relative_url(&img, "https:"),
            ..Thumbnail::default()
        });
    }

    let title = video_data
        .get("title")
        .and_then(json_str)
        .map(|s| unescape_html(&s))
        .unwrap_or_else(|| this_id.clone());
    let description = video_data
        .get("description")
        .and_then(json_str)
        .map(|s| clean_html(&s));
    let channel = video_data
        .get("category")
        .and_then(json_str)
        .or_else(|| video_data.get("channel").and_then(json_str))
        .map(|s| clean_html(&s));

    Ok(InfoDict {
        id: this_id,
        title,
        description,
        channel,
        timestamp: video_data.get("pubdate").and_then(json_i64),
        duration: jwplayer_data
            .get("duration")
            .and_then(json_f64)
            .or_else(|| video_data.get("duration").and_then(json_f64)),
        formats,
        subtitles,
        thumbnails,
        ..InfoDict::default()
    })
}

/// Extractor for `content.jwplatform.com`, `cdn.jwplayer.com`, and `jwplatform:<id>` (`JWPlatformIE`).
#[derive(Debug, Default, Clone, Copy)]
pub struct JwPlatformIe;

impl JwPlatformIe {
    pub fn new() -> Self {
        Self
    }

    /// Match a JWPlatform URL and return the 8-character media ID.
    pub fn match_id(url: &str) -> Option<String> {
        JWPLATFORM_URL_RE.captures(url).map(|c| c["id"].to_owned())
    }
}

impl InfoExtractor for JwPlatformIe {
    fn ie_key(&self) -> &'static str {
        "JWPlatform"
    }

    fn suitable(&self, url: &str) -> bool {
        JWPLATFORM_URL_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::match_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_data = parse_context_json(ctx, "JWPlatform v2 media JSON")?;
        let info = parse_jwplayer_data(&json_data, Some(&video_id))?;
        Ok(finalize_info(info, self.ie_key(), url))
    }
}
