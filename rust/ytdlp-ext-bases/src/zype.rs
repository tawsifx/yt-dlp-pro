//! Zype extractor (`ZypeIE`).
//!
//! Mirrors `yt_dlp/extractor/zype.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::helpers::{
    determine_ext, finalize_info, json_f64, json_i64, json_str, json_u32, json_u64,
    parse_context_json, parse_iso8601, url_or_none,
};

static ZYPE_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://player\.zype\.com/embed/(?P<id>[\da-fA-F]+)\.(?:js|json|html)\?.*?(?:access_token|(?:ap[ip]|player)_key)=[^&]+",
    )
    .expect("valid ZypeIE regex")
});

static ZYPE_EMBED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"<script[^>]+\bsrc=["'](?P<url>(?:https?:)?//player\.zype\.com/embed/[\da-fA-F]+\.(?:js|json|html)\?[^"']+)["']"#,
    )
    .expect("valid Zype embed regex")
});

static ZYPE_BODY_M3U8_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"["'](?P<url>https?://[^"']+\.m3u8[^"']*)["']"#).expect("valid Zype m3u8 regex")
});

/// Extract Zype embed URLs from an HTML webpage.
pub fn extract_zype_embed_urls(webpage: &str) -> Vec<String> {
    ZYPE_EMBED_RE
        .captures_iter(webpage)
        .filter_map(|c| c.name("url").map(|m| m.as_str().to_owned()))
        .collect()
}

/// Parse a Zype player `.json` response (`ZypeIE._real_extract`).
pub fn parse_zype_response(json_data: &Value, video_id: &str) -> Result<InfoDict, ExtractorError> {
    let response = json_data.get("response").unwrap_or(json_data);
    let body = response
        .get("body")
        .ok_or_else(|| ExtractorError::MissingField("response.body".to_owned()))?;
    let video = response
        .get("video")
        .ok_or_else(|| ExtractorError::MissingField("response.video".to_owned()))?;

    let mut formats = Vec::new();
    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    let mut text_tracks: Vec<Value> = Vec::new();

    if body.is_object() {
        if let Some(outputs) = body.get("outputs").and_then(|v| v.as_array()) {
            for output in outputs {
                let Some(output_url) = output
                    .get("url")
                    .and_then(json_str)
                    .and_then(|s| url_or_none(Some(&s)))
                else {
                    continue;
                };
                let name = output
                    .get("name")
                    .and_then(json_str)
                    .unwrap_or_else(|| "mp4".to_owned());
                if name == "m3u8" {
                    formats.push(Format {
                        format_id: "hls".to_owned(),
                        url: output_url,
                        ext: "mp4".to_owned(),
                        protocol: Some("m3u8_native".to_owned()),
                        ..Format::default()
                    });
                } else {
                    let is_audio = matches!(name.as_str(), "m4a" | "mp3");
                    formats.push(Format {
                        format_id: name.clone(),
                        url: output_url.clone(),
                        ext: determine_ext(&output_url),
                        tbr: output.get("bitrate").and_then(json_f64),
                        vcodec: if is_audio {
                            Some("none".to_owned())
                        } else {
                            None
                        },
                        width: if is_audio {
                            None
                        } else {
                            output.get("width").and_then(json_u32)
                        },
                        height: if is_audio {
                            None
                        } else {
                            output.get("height").and_then(json_u32)
                        },
                        ..Format::default()
                    });
                }
            }
        }
        if let Some(subs) = body.get("subtitles").and_then(|v| v.as_array()) {
            text_tracks = subs.clone();
        }
    } else if let Some(body_str) = body.as_str()
        && let Some(caps) = ZYPE_BODY_M3U8_RE.captures(body_str)
    {
        formats.push(Format {
            format_id: "hls".to_owned(),
            url: caps["url"].to_owned(),
            ext: "mp4".to_owned(),
            protocol: Some("m3u8_native".to_owned()),
            ..Format::default()
        });
    }

    for tt in &text_tracks {
        let Some(tt_url) = tt
            .get("file")
            .or_else(|| tt.get("src"))
            .and_then(json_str)
            .and_then(|s| url_or_none(Some(&s)))
        else {
            continue;
        };
        let lang = tt
            .get("label")
            .and_then(json_str)
            .unwrap_or_else(|| "English".to_owned());
        subtitles.entry(lang).or_default().push(Subtitle {
            url: Some(tt_url),
            ext: "vtt".to_owned(),
            ..Subtitle::default()
        });
    }

    let thumbnails = video
        .get("thumbnails")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|t| {
                    let u = t
                        .get("url")
                        .and_then(json_str)
                        .and_then(|s| url_or_none(Some(&s)))?;
                    Some(Thumbnail {
                        url: u,
                        width: t.get("width").and_then(json_u32),
                        height: t.get("height").and_then(json_u32),
                        ..Thumbnail::default()
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let mut extra = IndexMap::new();
    if let Some(friendly) = video.get("friendly_title").and_then(json_str) {
        extra.insert("display_id".to_owned(), Value::String(friendly));
    }
    if let Some(season) = video.get("season").and_then(json_i64) {
        extra.insert("season_number".to_owned(), Value::from(season));
    }
    if let Some(ep) = video.get("episode").and_then(json_i64) {
        extra.insert("episode_number".to_owned(), Value::from(ep));
    }

    Ok(InfoDict {
        id: video_id.to_owned(),
        title: video
            .get("title")
            .and_then(json_str)
            .unwrap_or_else(|| video_id.to_owned()),
        description: video
            .get("description")
            .or_else(|| video.get("ott_description"))
            .or_else(|| video.get("short_description"))
            .and_then(json_str),
        timestamp: video
            .get("published_at")
            .and_then(json_str)
            .and_then(|s| parse_iso8601(&s)),
        duration: video.get("duration").and_then(json_f64),
        view_count: video.get("request_count").and_then(json_u64),
        formats,
        subtitles,
        thumbnails,
        extra,
        ..InfoDict::default()
    })
}

/// Extractor for `player.zype.com/embed/...` (`ZypeIE`).
#[derive(Debug, Default, Clone, Copy)]
pub struct ZypeIe;

impl ZypeIe {
    pub fn new() -> Self {
        Self
    }

    /// Match a Zype embed URL and return the hex video ID.
    pub fn match_id(url: &str) -> Option<String> {
        ZYPE_URL_RE.captures(url).map(|c| c["id"].to_owned())
    }
}

impl InfoExtractor for ZypeIe {
    fn ie_key(&self) -> &'static str {
        "Zype"
    }

    fn suitable(&self, url: &str) -> bool {
        ZYPE_URL_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::match_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_data = parse_context_json(ctx, "Zype player JSON")?;
        let info = parse_zype_response(&json_data, &video_id)?;
        Ok(finalize_info(info, self.ie_key(), url))
    }
}
