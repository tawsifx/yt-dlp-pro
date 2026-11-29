//! STREAKS base and player extractors (`StreaksBaseIE`, `StreaksIE`).
//!
//! Mirrors `yt_dlp/extractor/streaks.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::helpers::{
    clean_html, finalize_info, json_f64, json_str, mimetype2ext, parse_context_json, parse_iso8601,
    url_or_none,
};

static STREAKS_PLAYER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://players\.streaks\.jp/(?P<project_id>[\w-]+)/(?P<api_key>[\da-f]+)/index\.html\?(?:[^#]+&)?m=(?P<id>(?:ref:)?[\w-]+)",
    )
    .expect("valid Streaks player regex")
});

static STREAKS_API_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://playback\.api\.streaks\.jp/v1/projects/(?P<project_id>[\w-]+)/medias/(?P<id>(?:ref:)?[\w-]+)",
    )
    .expect("valid Streaks API regex")
});

/// Build the STREAKS playback API URL.
pub fn streaks_playback_api_url(project_id: &str, media_id: &str) -> String {
    format!("https://playback.api.streaks.jp/v1/projects/{project_id}/medias/{media_id}")
}

/// Parse a STREAKS playback API JSON response (`StreaksBaseIE._extract_from_streaks_api`).
pub fn parse_streaks_api_response(
    response: &Value,
    project_id: &str,
    media_id: &str,
) -> Result<InfoDict, ExtractorError> {
    let streaks_id = response
        .get("id")
        .and_then(json_str)
        .ok_or_else(|| ExtractorError::MissingField("id".to_owned()))?;

    let live_status = match response.get("type").and_then(json_str).as_deref() {
        Some("clip") => Some("was_live".to_owned()),
        Some("file") => Some("not_live".to_owned()),
        Some("linear" | "live") => Some("is_live".to_owned()),
        _ => None,
    };
    let is_live = live_status.as_deref().map(|s| s == "is_live");

    let mut formats = Vec::new();
    let mut drm_formats = false;
    if let Some(sources) = response.get("sources").and_then(|v| v.as_array()) {
        for source in sources {
            let Some(src_url) = source
                .get("src")
                .and_then(json_str)
                .and_then(|s| url_or_none(Some(&s)))
            else {
                continue;
            };
            if source
                .get("key_systems")
                .is_some_and(|v| !v.is_null() && v != &Value::Object(Default::default()))
            {
                drm_formats = true;
                continue;
            }
            let ext = mimetype2ext(source.get("type").and_then(json_str).as_deref());
            if ext.as_deref() != Some("m3u8") {
                continue;
            }
            formats.push(Format {
                format_id: "hls".to_owned(),
                url: src_url,
                ext: "mp4".to_owned(),
                protocol: Some("m3u8_native".to_owned()),
                ..Format::default()
            });
        }
    }

    if formats.is_empty() && drm_formats {
        return Err(ExtractorError::extractor(
            "This video is DRM protected",
            true,
        ));
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(tracks) = response.get("tracks").and_then(|v| v.as_array()) {
        for track in tracks {
            let kind = track.get("kind").and_then(json_str);
            if !matches!(kind.as_deref(), Some("captions" | "subtitles")) {
                continue;
            }
            let Some(src_url) = track
                .get("src")
                .and_then(json_str)
                .and_then(|s| url_or_none(Some(&s)))
            else {
                continue;
            };
            let lang = track
                .get("srclang")
                .and_then(json_str)
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_else(|| "ja".to_owned());
            subtitles.entry(lang).or_default().push(Subtitle {
                url: Some(src_url),
                ext: "vtt".to_owned(),
                ..Subtitle::default()
            });
        }
    }

    let mut thumbnails = Vec::new();
    if let Some(thumb_url) = response
        .get("thumbnail")
        .or_else(|| response.get("poster"))
        .and_then(|t| t.get("src"))
        .and_then(json_str)
        .and_then(|s| url_or_none(Some(&s)))
    {
        thumbnails.push(Thumbnail {
            url: thumb_url,
            ..Thumbnail::default()
        });
    }

    let tags = response
        .get("tags")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(json_str)
                .map(|s| clean_html(&s))
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let mut extra = IndexMap::new();
    extra.insert("display_id".to_owned(), Value::String(media_id.to_owned()));
    if let Some(mod_ts) = response
        .get("updated_at")
        .and_then(json_str)
        .and_then(|s| parse_iso8601(&s))
    {
        extra.insert("modified_timestamp".to_owned(), Value::from(mod_ts));
    }

    Ok(InfoDict {
        id: streaks_id.clone(),
        title: response
            .get("name")
            .and_then(json_str)
            .map(|s| clean_html(&s))
            .unwrap_or(streaks_id),
        description: response
            .get("description")
            .and_then(json_str)
            .map(|s| clean_html(&s)),
        uploader_id: Some(project_id.to_owned()),
        duration: response.get("duration").and_then(json_f64),
        timestamp: response
            .get("created_at")
            .and_then(json_str)
            .and_then(|s| parse_iso8601(&s)),
        live_status,
        is_live,
        formats,
        subtitles,
        thumbnails,
        tags,
        extra,
        ..InfoDict::default()
    })
}

/// Base & standard extractor for STREAKS (`StreaksBaseIE` / `StreaksIE`).
#[derive(Debug, Default, Clone, Copy)]
pub struct StreaksBaseIe;

impl StreaksBaseIe {
    pub fn new() -> Self {
        Self
    }

    /// Match a STREAKS player or playback API URL and return `(project_id, media_id, api_key)`.
    pub fn match_url(url: &str) -> Option<(String, String, Option<String>)> {
        if let Some(caps) = STREAKS_PLAYER_RE.captures(url) {
            return Some((
                caps["project_id"].to_owned(),
                caps["id"].to_owned(),
                Some(caps["api_key"].to_owned()),
            ));
        }
        if let Some(caps) = STREAKS_API_RE.captures(url) {
            return Some((caps["project_id"].to_owned(), caps["id"].to_owned(), None));
        }
        None
    }
}

impl InfoExtractor for StreaksBaseIe {
    fn ie_key(&self) -> &'static str {
        "Streaks"
    }

    fn suitable(&self, url: &str) -> bool {
        STREAKS_PLAYER_RE.is_match(url) || STREAKS_API_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (project_id, media_id, _api_key) =
            Self::match_url(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let response = parse_context_json(ctx, "STREAKS playback API JSON")?;
        let info = parse_streaks_api_response(&response, &project_id, &media_id)?;
        Ok(finalize_info(info, self.ie_key(), url))
    }
}
