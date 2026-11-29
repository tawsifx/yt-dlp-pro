//! Kick extractors (`KickIE`, `KickVODIE`, `KickClipIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    clean_html, dig, dig_bool, dig_f64, dig_id, dig_str, dig_u64, dig_url, parse_json_value,
    require_json_from_ctx, set_iso8601_timestamp, simple_thumbnail, url_ext,
};

static KICK_VOD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.)?kick\.com/[\w-]+/videos/(?P<id>[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12})",
    )
    .expect("valid KickVODIE regex")
});

static KICK_CLIP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.)?kick\.com/[\w-]+(?:/clips/|/?\?(?:[^#]+&)?clip=)(?P<id>clip_[\w-]+)",
    )
    .expect("valid KickClipIE regex")
});

static KICK_VIDEOS_LIST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?kick\.com/[\w-]+/(?:videos|clips)/?(?:[?#]|$)")
        .expect("valid Kick videos/clips list regex")
});

static KICK_LIVE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?kick\.com/(?P<id>[\w-]+)(?:[/?#]|$)")
        .expect("valid KickIE regex")
});

/// Kick live stream extractor (`kick:live`).
#[derive(Debug, Default, Clone, Copy)]
pub struct KickIE;

/// Kick VOD extractor (`kick:vod`).
#[derive(Debug, Default, Clone, Copy)]
pub struct KickVODIE;

/// Kick clip extractor (`kick:clip`).
#[derive(Debug, Default, Clone, Copy)]
pub struct KickClipIE;

impl KickVODIE {
    pub fn extract_id(url: &str) -> Option<String> {
        KICK_VOD_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl KickClipIE {
    pub fn extract_id(url: &str) -> Option<String> {
        KICK_CLIP_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl KickIE {
    pub fn extract_id(url: &str) -> Option<String> {
        if KickVODIE::extract_id(url).is_some()
            || KickClipIE::extract_id(url).is_some()
            || KICK_VIDEOS_LIST_RE.is_match(url)
        {
            return None;
        }
        KICK_LIVE_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_ascii_lowercase())
            .filter(|id| !matches!(id.as_str(), "video" | "categories" | "search" | "auth"))
    }
}

/// Parse a Kick `v2/channels/<slug>` JSON response into a live `InfoDict`.
pub fn parse_kick_live(
    raw_json: &str,
    channel_slug: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let data = parse_json_value(raw_json, "Kick live channel")?;
    let livestream = dig(&data, &["livestream"])
        .filter(|v| !v.is_null())
        .ok_or_else(|| {
            ExtractorError::extractor(format!("{channel_slug} is not currently live"), true)
        })?;

    let m3u8_url = dig_url(&data, &["playback_url"])
        .ok_or_else(|| ExtractorError::MissingField("playback_url".to_owned()))?;

    let stream_id = dig_id(livestream, &["id"])
        .ok_or_else(|| ExtractorError::MissingField("livestream.id".to_owned()))?;
    let username = dig_str(&data, &["user", "username"]).map(str::to_owned);
    let title = dig_str(livestream, &["session_title"])
        .and_then(clean_html)
        .or_else(|| username.clone())
        .unwrap_or_else(|| channel_slug.to_owned());

    let mut thumbnails = Vec::new();
    if let Some(t_url) = dig_url(livestream, &["thumbnail", "url"]) {
        thumbnails.push(simple_thumbnail(t_url));
    }

    let categories = dig(livestream, &["categories"])
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|c| dig_str(c, &["name"]).and_then(clean_html))
                .collect()
        })
        .unwrap_or_default();

    let tags = dig(livestream, &["tags"])
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .filter_map(clean_html)
                .collect()
        })
        .unwrap_or_default();

    let mut info = InfoDict {
        id: stream_id,
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("Kick".to_owned()),
        extractor_key: Some("Kick".to_owned()),
        description: dig_str(&data, &["user", "bio"]).and_then(clean_html),
        channel: username.clone(),
        channel_id: dig_id(&data, &["id"]),
        uploader: username,
        uploader_id: Some(channel_slug.to_owned()),
        is_live: Some(true),
        live_status: Some("is_live".to_owned()),
        ext: Some("mp4".to_owned()),
        thumbnails,
        categories,
        tags,
        formats: vec![Format {
            format_id: "hls".to_owned(),
            url: m3u8_url,
            ext: "mp4".to_owned(),
            protocol: Some("m3u8_native".to_owned()),
            ..Format::default()
        }],
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut info, dig_str(livestream, &["created_at"]));
    if let Some(viewers) = dig_u64(livestream, &["viewer_count"]) {
        info.extra.insert(
            "concurrent_view_count".to_owned(),
            Value::Number(viewers.into()),
        );
    }
    if let Some(verified) = dig_bool(&data, &["verified"]) {
        info.extra
            .insert("channel_is_verified".to_owned(), Value::Bool(verified));
    }
    Ok(info)
}

/// Parse a Kick VOD playback + metadata JSON object into an `InfoDict`.
pub fn parse_kick_vod(
    raw_json: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Kick VOD")?;
    let m3u8_url = dig_url(&root, &["playback_url", "vod"])
        .or_else(|| dig_url(&root, &["playback_url"]))
        .ok_or_else(|| ExtractorError::MissingField("playback_url.vod".to_owned()))?;

    let video_data = dig(&root, &["video"]).unwrap_or(&root);
    let title = dig_str(video_data, &["title"])
        .and_then(clean_html)
        .unwrap_or_else(|| video_id.to_owned());

    let mut categories = Vec::new();
    if let Some(cat) = dig_str(video_data, &["category", "name"]).and_then(clean_html) {
        categories.push(cat);
    }

    let mut info = InfoDict {
        id: video_id.to_owned(),
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("KickVOD".to_owned()),
        extractor_key: Some("KickVOD".to_owned()),
        channel: dig_str(video_data, &["channel", "username"]).and_then(clean_html),
        channel_id: dig_str(&root, &["video_session", "creator_id"])
            .map(str::to_owned)
            .or_else(|| dig_id(video_data, &["channel", "id"])),
        uploader: dig_str(video_data, &["channel", "username"]).map(str::to_owned),
        uploader_id: dig_str(video_data, &["channel", "slug"]).map(str::to_owned),
        duration: dig_f64(video_data, &["duration"]),
        view_count: dig_u64(video_data, &["viewer_count"]),
        is_live: dig_bool(video_data, &["is_live"]),
        ext: Some("mp4".to_owned()),
        categories,
        formats: vec![Format {
            format_id: "hls".to_owned(),
            url: m3u8_url,
            ext: "mp4".to_owned(),
            protocol: Some("m3u8_native".to_owned()),
            ..Format::default()
        }],
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut info, dig_str(video_data, &["start_time"]));
    Ok(info)
}

/// Parse a Kick `v2/clips/<clip_id>` JSON response into an `InfoDict`.
pub fn parse_kick_clip(
    raw_json: &str,
    clip_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Kick clip")?;
    if let Some(err_msg) = dig_str(&root, &["message"]).and_then(clean_html)
        && dig(&root, &["clip"]).is_none()
    {
        return Err(ExtractorError::extractor(err_msg, true));
    }

    let clip = dig(&root, &["clip"]).unwrap_or(&root);
    let clip_url = dig_url(clip, &["playback_url"])
        .or_else(|| dig_url(clip, &["clip_url"]))
        .or_else(|| dig_url(clip, &["video_url"]))
        .ok_or_else(|| ExtractorError::MissingField("clip.playback_url".to_owned()))?;

    let is_m3u8 = url_ext(&clip_url).as_deref() == Some("m3u8");
    let format = Format {
        format_id: if is_m3u8 { "hls" } else { "http" }.to_owned(),
        url: clip_url,
        ext: "mp4".to_owned(),
        protocol: Some(if is_m3u8 { "m3u8_native" } else { "https" }.to_owned()),
        ..Format::default()
    };

    let mut thumbnails = Vec::new();
    if let Some(t_url) = dig_url(clip, &["thumbnail_url"]) {
        thumbnails.push(simple_thumbnail(t_url));
    }

    let mut categories = Vec::new();
    if let Some(cat) = dig_str(clip, &["category", "name"]).and_then(clean_html) {
        categories.push(cat);
    }

    let username = dig_str(clip, &["channel", "username"]).map(str::to_owned);
    let mut info = InfoDict {
        id: clip_id.to_owned(),
        title: dig_str(clip, &["title"])
            .and_then(clean_html)
            .unwrap_or_else(|| clip_id.to_owned()),
        webpage_url: url.map(str::to_owned),
        extractor: Some("KickClip".to_owned()),
        extractor_key: Some("KickClip".to_owned()),
        channel: username.clone(),
        channel_id: dig_id(clip, &["channel", "id"]),
        uploader: username,
        uploader_id: dig_str(clip, &["channel", "slug"]).map(str::to_owned),
        duration: dig_f64(clip, &["duration"]),
        like_count: dig_u64(clip, &["likes_count"]).or_else(|| dig_u64(clip, &["likes"])),
        view_count: dig_u64(clip, &["views_count"])
            .or_else(|| dig_u64(clip, &["view_count"]))
            .or_else(|| dig_u64(clip, &["views"])),
        ext: Some("mp4".to_owned()),
        thumbnails,
        categories,
        formats: vec![format],
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut info, dig_str(clip, &["created_at"]));
    Ok(info)
}

impl InfoExtractor for KickIE {
    fn ie_key(&self) -> &'static str {
        "Kick"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let slug =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "Kick")?;
        parse_kick_live(raw, &slug, Some(url))
    }
}

impl InfoExtractor for KickVODIE {
    fn ie_key(&self) -> &'static str {
        "KickVOD"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "KickVOD")?;
        parse_kick_vod(raw, &id, Some(url))
    }
}

impl InfoExtractor for KickClipIE {
    fn ie_key(&self) -> &'static str {
        "KickClip"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "KickClip")?;
        parse_kick_clip(raw, &id, Some(url))
    }
}
