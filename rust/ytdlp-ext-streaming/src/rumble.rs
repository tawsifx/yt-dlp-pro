//! Rumble extractors (`RumbleIE`, `RumbleEmbedIE`, `RumbleChannelIE`).

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::common::{
    build_playlist_info, dig, dig_bool, dig_f64, dig_i64, dig_str, dig_u32, dig_u64, dig_url,
    make_subtitle, parse_json_value, require_json_from_ctx, set_iso8601_timestamp,
    simple_thumbnail, unescape_html,
};

static RUMBLE_EMBED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?rumble\.com/embed/(?:[0-9a-z]+\.)?(?P<id>[0-9a-z]+)")
        .expect("valid RumbleEmbedIE regex")
});

static RUMBLE_VIDEO_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?rumble\.com/(?P<id>v[\w.-]+)[^/]*$")
        .expect("valid RumbleIE regex")
});

static RUMBLE_CHANNEL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?rumble\.com/(?:c|user)/(?P<id>[^&?#$/]+)")
        .expect("valid RumbleChannelIE regex")
});

static RUMBLE_JS_EMBED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"Rumble\(\s*"play"\s*,\s*\{[^}]*['"]?video['"]?\s*:\s*['"]([0-9a-z]+)['"]"#)
        .expect("valid Rumble JS embed regex")
});

/// Rumble video page extractor (`Rumble`).
#[derive(Debug, Default, Clone, Copy)]
pub struct RumbleIE;

/// Rumble embed extractor (`RumbleEmbed`).
#[derive(Debug, Default, Clone, Copy)]
pub struct RumbleEmbedIE;

/// Rumble channel/user extractor (`RumbleChannel`).
#[derive(Debug, Default, Clone, Copy)]
pub struct RumbleChannelIE;

impl RumbleEmbedIE {
    pub fn extract_id(url: &str) -> Option<String> {
        RUMBLE_EMBED_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }

    /// Discover embedded Rumble video ID from webpage HTML.
    pub fn extract_embed_id_from_html(html: &str) -> Option<String> {
        RUMBLE_JS_EMBED_RE
            .captures(html)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_owned())
    }
}

impl RumbleIE {
    pub fn extract_id(url: &str) -> Option<String> {
        RUMBLE_VIDEO_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
            .filter(|id| !id.starts_with("videos"))
    }
}

impl RumbleChannelIE {
    pub fn extract_id(url: &str) -> Option<String> {
        RUMBLE_CHANNEL_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

fn push_rumble_format(
    formats: &mut Vec<Format>,
    format_type: &str,
    height_key: Option<&str>,
    video_info: &Value,
    default_fps: Option<f64>,
    is_live: bool,
) {
    let Some(f_url) = dig_url(video_info, &["url"]) else {
        return;
    };
    if format_type == "tar" {
        return;
    }
    if format_type == "hls" {
        formats.push(Format {
            format_id: "hls".to_owned(),
            url: f_url,
            ext: "mp4".to_owned(),
            protocol: Some(if is_live { "m3u8" } else { "m3u8_native" }.to_owned()),
            ..Format::default()
        });
        return;
    }

    let meta = dig(video_info, &["meta"]);
    let height = meta
        .and_then(|m| dig_u32(m, &["h"]))
        .or_else(|| height_key.and_then(|h| h.parse::<u32>().ok()));
    let is_timeline = format_type == "timeline";
    let is_audio = format_type == "audio";
    let format_id = match height {
        Some(h) => format!("{format_type}-{h}p"),
        None => format_type.to_owned(),
    };

    formats.push(Format {
        format_id,
        url: f_url,
        ext: if is_audio { "m4a" } else { "mp4" }.to_owned(),
        acodec: is_timeline.then(|| "none".to_owned()),
        vcodec: is_audio.then(|| "none".to_owned()),
        format_note: is_timeline.then(|| "Timeline".to_owned()),
        fps: if is_timeline || is_audio {
            None
        } else {
            default_fps
        },
        tbr: meta.and_then(|m| dig_f64(m, &["bitrate"])),
        filesize: meta.and_then(|m| dig_u64(m, &["size"])),
        width: meta.and_then(|m| dig_u32(m, &["w"])),
        height,
        ..Format::default()
    });
}

/// Parse a Rumble `embedJS/u3/` JSON response into an `InfoDict`.
pub fn parse_rumble_embed(
    raw_json: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let video = parse_json_value(raw_json, "Rumble embedJS")?;

    let live_flag = dig_i64(&video, &["live"]);
    let has_dvr = dig_bool(&video, &["livestream_has_dvr"]);
    let mut live_status = match live_flag {
        Some(0) => Some(if has_dvr.is_none() {
            "not_live"
        } else {
            "was_live"
        }),
        Some(1) => Some(if has_dvr == Some(true) {
            "is_upcoming"
        } else {
            "was_live"
        }),
        Some(2) => Some("is_live"),
        _ => None,
    };

    let default_fps = dig_f64(&video, &["fps"]);
    let mut formats = Vec::new();
    if let Some(ua) = dig(&video, &["ua"]).and_then(Value::as_object) {
        for (format_type, format_info) in ua {
            if let Some(obj) = format_info.as_object() {
                for (h_key, v_info) in obj {
                    if format_type == "hls"
                        && dig_bool(v_info, &["meta", "live"]) == Some(true)
                        && live_flag == Some(1)
                    {
                        live_status = Some("post_live");
                    }
                    push_rumble_format(
                        &mut formats,
                        format_type,
                        Some(h_key),
                        v_info,
                        default_fps,
                        live_status == Some("is_live"),
                    );
                }
            } else if let Some(arr) = format_info.as_array() {
                for v_info in arr {
                    push_rumble_format(
                        &mut formats,
                        format_type,
                        None,
                        v_info,
                        default_fps,
                        live_status == Some("is_live"),
                    );
                }
            }
        }
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(cc) = dig(&video, &["cc"]).and_then(Value::as_object) {
        for (lang, sub_info) in cc {
            if let Some(path) = dig_url(sub_info, &["path"]) {
                let name = dig_str(sub_info, &["language"]).map(str::to_owned);
                subtitles
                    .entry(lang.clone())
                    .or_default()
                    .push(make_subtitle(path, "vtt", name));
            }
        }
    }

    let mut thumbnails = Vec::new();
    if let Some(t_arr) = dig(&video, &["t"]).and_then(Value::as_array) {
        for t in t_arr {
            if let Some(t_url) = dig_url(t, &["i"]) {
                thumbnails.push(Thumbnail {
                    url: t_url,
                    width: dig_u32(t, &["w"]),
                    height: dig_u32(t, &["h"]),
                    ..Thumbnail::default()
                });
            }
        }
    }
    if thumbnails.is_empty()
        && let Some(t_url) = dig_url(&video, &["i"])
    {
        thumbnails.push(simple_thumbnail(t_url));
    }

    let duration = if matches!(live_status, Some("is_live" | "post_live")) {
        None
    } else {
        dig_f64(&video, &["duration"])
    };

    let channel = dig_str(&video, &["author", "name"]).map(str::to_owned);
    let mut info = InfoDict {
        id: video_id.to_owned(),
        title: dig_str(&video, &["title"])
            .map(unescape_html)
            .unwrap_or_else(|| video_id.to_owned()),
        webpage_url: url.map(str::to_owned),
        extractor: Some("RumbleEmbed".to_owned()),
        extractor_key: Some("RumbleEmbed".to_owned()),
        uploader: channel.clone(),
        channel,
        channel_url: dig_url(&video, &["author", "url"]),
        duration,
        live_status: live_status.map(str::to_owned),
        is_live: live_status.map(|s| s == "is_live"),
        ext: Some("mp4".to_owned()),
        formats,
        subtitles,
        thumbnails,
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut info, dig_str(&video, &["pubDate"]));
    Ok(info)
}

/// Parse a Rumble channel JSON/listing into a playlist `InfoDict`.
pub fn parse_rumble_channel(
    raw_json: &str,
    channel_id: &str,
    url: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "RumbleChannel")?;
    let title = dig_str(&root, &["title"]).unwrap_or(channel_id).to_owned();
    let items = dig(&root, &["items"])
        .and_then(Value::as_array)
        .or_else(|| root.as_array());
    let mut entries = Vec::new();
    if let Some(arr) = items {
        for item in arr {
            if let Some(v_url) = dig_url(item, &["url"]) {
                entries.push(InfoDict {
                    id: dig_str(item, &["id"]).unwrap_or(&v_url).to_owned(),
                    title: dig_str(item, &["title"]).unwrap_or("Untitled").to_owned(),
                    url: Some(v_url),
                    extractor_key: Some("Rumble".to_owned()),
                    ..InfoDict::default()
                });
            }
        }
    }
    Ok(build_playlist_info(
        channel_id.to_owned(),
        title,
        "RumbleChannel",
        url,
        entries,
    ))
}

impl InfoExtractor for RumbleEmbedIE {
    fn ie_key(&self) -> &'static str {
        "RumbleEmbed"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "RumbleEmbed")?;
        parse_rumble_embed(raw, &id, Some(url))
    }
}

impl InfoExtractor for RumbleIE {
    fn ie_key(&self) -> &'static str {
        "Rumble"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "Rumble")?;
        if let Some(embed_id) = RumbleEmbedIE::extract_embed_id_from_html(raw) {
            return Ok(InfoDict {
                id: embed_id.clone(),
                title: id,
                url: Some(format!("https://rumble.com/embed/{embed_id}")),
                webpage_url: Some(url.to_owned()),
                extractor: Some("Rumble".to_owned()),
                extractor_key: Some("Rumble".to_owned()),
                ..InfoDict::default()
            });
        }
        let mut info = parse_rumble_embed(raw, &id, Some(url))?;
        info.extractor = Some("Rumble".to_owned());
        info.extractor_key = Some("Rumble".to_owned());
        Ok(info)
    }
}

impl InfoExtractor for RumbleChannelIE {
    fn ie_key(&self) -> &'static str {
        "RumbleChannel"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "RumbleChannel")?;
        parse_rumble_channel(raw, &id, url)
    }
}
