//! Anvato extractor (`AnvatoIE`).
//!
//! Mirrors `yt_dlp/extractor/anvato.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::helpers::{
    determine_ext, finalize_info, json_f64, json_i64, json_str, json_u32, parse_context_json,
    unescape_html, url_or_none,
};

static ANVATO_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^anvato:(?P<access_key_or_mcp>[^:]+):(?P<id>\d+)$").expect("valid AnvatoIE regex")
});

static ANVP_ATTR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"<script[^>]+\bdata-anvp\s*=\s*(?P<q>["'])(?P<anvp>[^"']+)"#)
        .expect("valid data-anvp regex")
});

/// Map short Anvato MCP codes to full access keys (`_MCP_TO_ACCESS_KEY_TABLE`).
pub fn resolve_anvato_access_key(key_or_mcp: &str) -> &str {
    match key_or_mcp {
        "qa" => "anvato_mcpqa_demo_web_stage_18b55e00db5a13faa8d03ae6e41f6f5bcb15b922",
        "lin" => "anvato_mcp_lin_web_prod_4c36fbfd4d8d8ecae6488656e21ac6d1ac972749",
        "univison" | "uni" => {
            "anvato_mcp_univision_web_prod_37fe34850c99a3b5cdb71dab10a417dd5cdecafa"
        }
        "dev" => "anvato_mcp_fs2go_web_prod_c7b90a93e171469cdca00a931211a2f556370d0a",
        "sps" | "spsstg" => "anvato_mcp_sps_web_prod_54bdc90dd6ba21710e9f7074338365bba28da336",
        "anv" => "anvato_mcp_anv_web_prod_791407490f4c1ef2a4bcb21103e0cb1bcb3352b3",
        "gray" => "anvato_mcp_gray_web_prod_4c10f067c393ed8fc453d3930f8ab2b159973900",
        "hearst" => "anvato_mcp_hearst_web_prod_5356c3de0fc7c90a3727b4863ca7fec3a4524a99",
        "cbs" => "anvato_mcp_cbs_web_prod_02f26581ff80e5bda7aad28226a8d369037f2cbe",
        "telemundo" => "anvato_mcp_telemundo_web_prod_c5278d51ad46fda4b6ca3d0ea44a7846a054f582",
        other => other,
    }
}

/// Extract `anvato:<access_key>:<video_id>` URLs from `data-anvp` script tags in HTML.
pub fn extract_anvato_from_webpage(webpage: &str) -> Vec<String> {
    let mut results = Vec::new();
    for caps in ANVP_ATTR_RE.captures_iter(webpage) {
        let raw_json = unescape_html(&caps["anvp"]);
        let Ok(val) = serde_json::from_str::<Value>(&raw_json) else {
            continue;
        };
        let Some(video_id) = val.get("video").and_then(json_str) else {
            continue;
        };
        if !video_id.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let access_key = val.get("accessKey").and_then(json_str).or_else(|| {
            val.get("mcp")
                .and_then(json_str)
                .map(|m| resolve_anvato_access_key(&m.to_ascii_lowercase()).to_owned())
        });
        if let Some(ak) = access_key {
            results.push(format!("anvato:{ak}:{video_id}"));
        }
    }
    results
}

/// Parse Anvato MCP video JSON (`AnvatoIE._get_anvato_videos`).
pub fn parse_anvato_video(video_data: &Value, video_id: &str) -> Result<InfoDict, ExtractorError> {
    let mut formats = Vec::new();
    if let Some(published) = video_data.get("published_urls").and_then(|v| v.as_array()) {
        for item in published {
            let Some(embed_url) = item
                .get("embed_url")
                .and_then(json_str)
                .and_then(|s| url_or_none(Some(&s)))
            else {
                continue;
            };
            let media_format = item.get("format").and_then(json_str);
            let ext = determine_ext(&embed_url);
            if media_format.as_deref() == Some("vtt") {
                continue;
            }
            let tbr = item.get("kbps").and_then(json_f64);
            let cdn = item.get("cdn_name").and_then(json_str);

            if media_format.as_deref() == Some("m3u8") && tbr.is_some() {
                formats.push(Format {
                    format_id: format!("hls-{}", tbr.unwrap_or(0.0) as u64),
                    url: embed_url,
                    ext: "mp4".to_owned(),
                    tbr,
                    protocol: Some("m3u8_native".to_owned()),
                    ..Format::default()
                });
            } else if media_format.as_deref() == Some("m3u8-variant") || ext == "m3u8" {
                formats.push(Format {
                    format_id: "hls".to_owned(),
                    url: embed_url,
                    ext: "mp4".to_owned(),
                    protocol: Some("m3u8_native".to_owned()),
                    ..Format::default()
                });
            } else if ext == "mp3" || media_format.as_deref() == Some("mp3") {
                formats.push(Format {
                    format_id: cdn
                        .map(|c| format!("http-{}", c.to_ascii_lowercase()))
                        .unwrap_or_else(|| "http".to_owned()),
                    url: embed_url,
                    ext: "mp3".to_owned(),
                    tbr,
                    vcodec: Some("none".to_owned()),
                    ..Format::default()
                });
            } else {
                formats.push(Format {
                    format_id: cdn
                        .map(|c| format!("http-{}", c.to_ascii_lowercase()))
                        .unwrap_or_else(|| "http".to_owned()),
                    url: embed_url,
                    ext,
                    tbr,
                    width: item.get("width").and_then(json_u32),
                    height: item.get("height").and_then(json_u32),
                    ..Format::default()
                });
            }
        }
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(captions) = video_data.get("captions").and_then(|v| v.as_array()) {
        for cap in captions {
            let Some(cap_url) = cap
                .get("url")
                .and_then(json_str)
                .and_then(|s| url_or_none(Some(&s)))
            else {
                continue;
            };
            let lang = cap
                .get("language")
                .and_then(json_str)
                .unwrap_or_else(|| "en".to_owned());
            let ext = if cap.get("format").and_then(json_str).as_deref() == Some("SMPTE-TT") {
                "tt".to_owned()
            } else {
                determine_ext(&cap_url)
            };
            subtitles.entry(lang).or_default().push(Subtitle {
                url: Some(cap_url),
                ext,
                ..Subtitle::default()
            });
        }
    }

    let mut thumbnails = Vec::new();
    if let Some(thumb) = video_data
        .get("src_image_url")
        .and_then(json_str)
        .or_else(|| video_data.get("thumbnail").and_then(json_str))
        .and_then(|s| url_or_none(Some(&s)))
    {
        thumbnails.push(Thumbnail {
            url: thumb,
            ..Thumbnail::default()
        });
    }

    let tags = video_data
        .get("def_tags")
        .and_then(json_str)
        .map(|s| {
            s.split(',')
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let categories = video_data
        .get("categories")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(json_str).collect())
        .unwrap_or_default();

    Ok(InfoDict {
        id: video_id.to_owned(),
        title: video_data
            .get("def_title")
            .and_then(json_str)
            .unwrap_or_else(|| video_id.to_owned()),
        description: video_data.get("def_description").and_then(json_str),
        uploader: video_data.get("mcp_id").and_then(json_str),
        duration: video_data.get("duration").and_then(json_f64),
        timestamp: video_data
            .get("ts_published")
            .or_else(|| video_data.get("ts_added"))
            .and_then(json_i64),
        formats,
        subtitles,
        thumbnails,
        tags,
        categories,
        ..InfoDict::default()
    })
}

/// Extractor for `anvato:<access_key_or_mcp>:<video_id>` (`AnvatoIE`).
#[derive(Debug, Default, Clone, Copy)]
pub struct AnvatoIe;

impl AnvatoIe {
    pub fn new() -> Self {
        Self
    }

    /// Match an `anvato:` URL and return `(resolved_access_key, video_id)`.
    pub fn match_url(url: &str) -> Option<(String, String)> {
        let caps = ANVATO_URL_RE.captures(url)?;
        let raw_key = &caps["access_key_or_mcp"];
        Some((
            resolve_anvato_access_key(raw_key).to_owned(),
            caps["id"].to_owned(),
        ))
    }
}

impl InfoExtractor for AnvatoIe {
    fn ie_key(&self) -> &'static str {
        "Anvato"
    }

    fn suitable(&self, url: &str) -> bool {
        ANVATO_URL_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (_access_key, video_id) =
            Self::match_url(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let video_data = parse_context_json(ctx, "Anvato MCP video JSON")?;
        let info = parse_anvato_video(&video_data, &video_id)?;
        Ok(finalize_info(info, self.ie_key(), url))
    }
}
