//! MTVServices base extractor and MTV extractor (`MTVServicesBaseIE`, `MTVIE`).
//!
//! Mirrors `yt_dlp/extractor/mtv.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Thumbnail,
};

use crate::helpers::{
    finalize_info, json_f64_scaled, json_i64, json_str, parse_context_json, parse_iso8601,
    url_or_none,
};

static MTV_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?mtv\.com/(?:video-clips|episodes)/(?P<id>[\da-z]{6})")
        .expect("valid MTVIE regex")
});

/// Recursively locate `videoDetail` in MTVServices page JSON (`?json=true`).
pub fn find_mtv_video_detail(val: &Value) -> Option<&Value> {
    if let Some(obj) = val.as_object() {
        if let Some(vd) = obj.get("videoDetail")
            && vd.is_object()
        {
            return Some(vd);
        }
        for v in obj.values() {
            if let Some(found) = find_mtv_video_detail(v) {
                return Some(found);
            }
        }
    } else if let Some(arr) = val.as_array() {
        for item in arr {
            if let Some(found) = find_mtv_video_detail(item) {
                return Some(found);
            }
        }
    }
    None
}

/// Parse MTVServices `videoDetail` and optional `stitchedstream` JSON into an [`InfoDict`].
pub fn parse_mtv_services_data(
    page_or_detail: &Value,
    stream_json: Option<&Value>,
    display_id: &str,
) -> Result<InfoDict, ExtractorError> {
    let video_detail = find_mtv_video_detail(page_or_detail).unwrap_or(page_or_detail);
    let mgid = video_detail
        .get("mgid")
        .and_then(json_str)
        .ok_or_else(|| ExtractorError::MissingField("videoDetail.mgid".to_owned()))?;
    let video_id = mgid.rsplit(':').next().unwrap_or(&mgid).to_owned();

    let mut formats = Vec::new();
    if let Some(stream) = stream_json.map(|s| s.get("stitchedstream").unwrap_or(s)) {
        let manifest_type = stream
            .get("manifesttype")
            .and_then(json_str)
            .unwrap_or_else(|| "hls".to_owned());
        if let Some(source) = stream
            .get("source")
            .and_then(json_str)
            .and_then(|s| url_or_none(Some(&s)))
        {
            let protocol = match manifest_type.as_str() {
                "hls" => "m3u8_native",
                "dash" => "http_dash_segments",
                other => {
                    return Err(ExtractorError::extractor(
                        format!("Unsupported manifest type \"{other}\""),
                        true,
                    ));
                }
            };
            formats.push(Format {
                format_id: manifest_type,
                url: source,
                ext: "mp4".to_owned(),
                protocol: Some(protocol.to_owned()),
                ..Format::default()
            });
        }
    }

    let thumbnails = video_detail
        .get("images")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|img| {
                    let u = img
                        .get("url")
                        .and_then(json_str)
                        .and_then(|s| url_or_none(Some(&s)))?;
                    Some(Thumbnail {
                        url: u,
                        ..Thumbnail::default()
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let timestamp = video_detail
        .get("originalPublishDate")
        .and_then(json_str)
        .and_then(|s| parse_iso8601(&s))
        .or_else(|| {
            video_detail
                .get("publishDate")
                .and_then(|p| p.get("timestamp"))
                .and_then(json_i64)
        });

    let mut extra = IndexMap::new();
    extra.insert(
        "display_id".to_owned(),
        Value::String(display_id.to_owned()),
    );
    if let Some(series) = video_detail
        .get("parentEntity")
        .and_then(|p| p.get("title"))
        .and_then(json_str)
    {
        extra.insert("series".to_owned(), Value::String(series));
    }
    if let Some(season) = video_detail.get("seasonNumber").and_then(json_i64) {
        extra.insert("season_number".to_owned(), Value::from(season));
    }
    if let Some(ep) = video_detail.get("episodeAiringOrder").and_then(json_i64) {
        extra.insert("episode_number".to_owned(), Value::from(ep));
    }

    Ok(InfoDict {
        id: video_id.clone(),
        title: video_detail
            .get("title")
            .and_then(json_str)
            .unwrap_or(video_id),
        description: video_detail
            .get("fullDescription")
            .and_then(json_str)
            .or_else(|| video_detail.get("description").and_then(json_str)),
        channel: video_detail
            .get("channel")
            .and_then(|c| c.get("name"))
            .and_then(json_str),
        duration: video_detail
            .get("duration")
            .and_then(|d| d.get("milliseconds"))
            .and_then(|v| json_f64_scaled(v, 1000.0)),
        timestamp,
        formats,
        thumbnails,
        extra,
        ..InfoDict::default()
    })
}

/// Shared base extractor for MTVServices / Paramount sites (`MTVServicesBaseIE`).
#[derive(Debug, Default, Clone, Copy)]
pub struct MtvServicesBaseIe;

impl MtvServicesBaseIe {
    pub fn new() -> Self {
        Self
    }

    pub fn parse_page_and_stream(
        page_json: &Value,
        stream_json: Option<&Value>,
        display_id: &str,
    ) -> Result<InfoDict, ExtractorError> {
        parse_mtv_services_data(page_json, stream_json, display_id)
    }
}

/// Extractor for `mtv.com/video-clips/...` and `mtv.com/episodes/...` (`MTVIE`).
#[derive(Debug, Default, Clone, Copy)]
pub struct MtvIe;

impl MtvIe {
    pub fn new() -> Self {
        Self
    }

    /// Match an MTV URL and return the 6-character display ID.
    pub fn match_id(url: &str) -> Option<String> {
        MTV_URL_RE.captures(url).map(|c| c["id"].to_owned())
    }
}

impl InfoExtractor for MtvIe {
    fn ie_key(&self) -> &'static str {
        "mtv"
    }

    fn suitable(&self, url: &str) -> bool {
        MTV_URL_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let display_id =
            Self::match_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let page_json = parse_context_json(ctx, "MTVServices page JSON")?;
        let stream_json = ctx
            .webpage
            .as_deref()
            .filter(|w| ctx.player_response_json.is_some() && !w.trim().is_empty())
            .and_then(|w| serde_json::from_str::<Value>(w).ok());
        let info = parse_mtv_services_data(&page_json, stream_json.as_ref(), &display_id)?;
        Ok(finalize_info(info, self.ie_key(), url))
    }
}
