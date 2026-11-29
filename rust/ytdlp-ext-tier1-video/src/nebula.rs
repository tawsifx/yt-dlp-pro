//! Nebula extractors (`NebulaIE`, `NebulaClassIE`, `NebulaSubscriptionsIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    build_playlist_info, dig, dig_f64, dig_id, dig_str, dig_url, parse_json_value,
    require_json_from_ctx, set_iso8601_timestamp, simple_thumbnail,
};

static NEBULA_VIDEO_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.|beta\.)?(?:watchnebula\.com|nebula\.app|nebula\.tv)/videos/(?P<id>[\w-]+)",
    )
    .expect("valid NebulaIE regex")
});

static NEBULA_CLASS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.|beta\.)?(?:watchnebula\.com|nebula\.app|nebula\.tv)/(?P<id>[\w-]+)/(?P<ep>[\w-]+)/?(?:$|[?#])",
    )
    .expect("valid NebulaClassIE regex")
});

static NEBULA_SUBS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.|beta\.)?(?:watchnebula\.com|nebula\.app|nebula\.tv)/(?P<id>myshows|library/latest-videos)/?(?:$|[?#])",
    )
    .expect("valid NebulaSubscriptionsIE regex")
});

/// Nebula video extractor (`nebula:video`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NebulaIE;

/// Nebula class lesson / podcast episode extractor (`nebula:media`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NebulaClassIE;

/// Nebula subscriptions feed extractor (`nebula:subscriptions`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NebulaSubscriptionsIE;

impl NebulaIE {
    pub fn extract_id(url: &str) -> Option<String> {
        NEBULA_VIDEO_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl NebulaClassIE {
    pub fn extract_id(url: &str) -> Option<(String, String)> {
        let caps = NEBULA_CLASS_RE.captures(url)?;
        let id = caps.name("id")?.as_str();
        let ep = caps.name("ep")?.as_str();
        if matches!(id, "myshows" | "library" | "videos") {
            return None;
        }
        Some((id.to_owned(), ep.to_owned()))
    }
}

impl NebulaSubscriptionsIE {
    pub fn extract_id(url: &str) -> Option<String> {
        NEBULA_SUBS_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

/// Parse Nebula `content.api.nebula.app/content/videos/<slug>` (or lesson) JSON into an `InfoDict`.
pub fn parse_nebula_video(
    raw_json: &str,
    slug: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let data = parse_json_value(raw_json, "Nebula video JSON")?;

    let raw_id =
        dig_id(&data, &["id"]).ok_or_else(|| ExtractorError::MissingField("id".to_owned()))?;
    let id = raw_id
        .split_once(':')
        .map(|(_, rest)| rest.to_owned())
        .unwrap_or(raw_id);

    let title = dig_str(&data, &["title"])
        .map(str::to_owned)
        .ok_or_else(|| ExtractorError::MissingField("title".to_owned()))?;

    let channel_slug = dig_str(&data, &["channel_slug"])
        .or_else(|| dig_str(&data, &["class_slug"]))
        .map(str::to_owned);
    let channel_title = dig_str(&data, &["channel_title"]).map(str::to_owned);
    let channel_url = channel_slug
        .as_ref()
        .map(|s| format!("https://nebula.tv/{s}"));

    let mut thumbnails = Vec::new();
    if let Some(t_url) = dig_url(&data, &["images", "thumbnail", "src"])
        .or_else(|| dig_url(&data, &["assets", "regular"]))
    {
        thumbnails.push(simple_thumbnail(t_url));
    }

    let mut formats = Vec::new();
    if let Some(m3u8_url) =
        dig_url(&data, &["manifest_url"]).or_else(|| dig_url(&data, &["stream_url"]))
    {
        formats.push(Format {
            format_id: "hls".to_owned(),
            url: m3u8_url,
            ext: "mp4".to_owned(),
            protocol: Some("m3u8_native".to_owned()),
            ..Format::default()
        });
    } else if let Some(ep_url) = dig_url(&data, &["episode_url"]) {
        formats.push(Format {
            format_id: "audio".to_owned(),
            url: ep_url,
            ext: "mp3".to_owned(),
            vcodec: Some("none".to_owned()),
            ..Format::default()
        });
    }

    let mut info = InfoDict {
        id,
        title,
        webpage_url: Some(
            url.map(str::to_owned)
                .unwrap_or_else(|| format!("https://nebula.tv/videos/{slug}")),
        ),
        extractor: Some("nebula:video".to_owned()),
        extractor_key: Some("Nebula".to_owned()),
        description: dig_str(&data, &["description"]).map(str::to_owned),
        duration: dig_f64(&data, &["duration"]),
        channel: channel_title.clone(),
        channel_id: channel_slug.clone(),
        channel_url: channel_url.clone(),
        uploader: channel_title,
        uploader_id: channel_slug,
        uploader_url: channel_url,
        ext: Some("mp4".to_owned()),
        formats,
        thumbnails,
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut info, dig_str(&data, &["published_at"]));
    if let Some(disp) = dig_str(&data, &["slug"]) {
        info.extra
            .insert("display_id".to_owned(), Value::String(disp.to_owned()));
    }
    Ok(info)
}

/// Parse Nebula `video_episodes/` subscriptions JSON (`results[]`) into a playlist `InfoDict`.
pub fn parse_nebula_subscriptions(
    raw_json: &str,
    list_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Nebula subscriptions JSON")?;
    let results = dig(&root, &["results"])
        .and_then(Value::as_array)
        .ok_or_else(|| ExtractorError::MissingField("results".to_owned()))?;

    let mut entries = Vec::new();
    for item in results {
        let slug = dig_str(item, &["slug"]).unwrap_or("");
        if let Ok(mut entry) = parse_nebula_video(
            &item.to_string(),
            slug,
            (!slug.is_empty())
                .then(|| format!("https://nebula.tv/videos/{slug}"))
                .as_deref(),
        ) {
            entry.url = entry.webpage_url.clone();
            entries.push(entry);
        }
    }

    let webpage_url = url
        .map(str::to_owned)
        .unwrap_or_else(|| format!("https://nebula.tv/{list_id}"));
    let mut info = build_playlist_info(
        list_id.to_owned(),
        "Nebula Subscriptions".to_owned(),
        "NebulaSubscriptions",
        &webpage_url,
        entries,
    );
    info.extractor = Some("nebula:subscriptions".to_owned());
    Ok(info)
}

impl InfoExtractor for NebulaIE {
    fn ie_key(&self) -> &'static str {
        "nebula:video"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let slug =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "NebulaIE")?;
        parse_nebula_video(raw, &slug, Some(url))
    }
}

impl InfoExtractor for NebulaClassIE {
    fn ie_key(&self) -> &'static str {
        "nebula:media"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (slug, ep) =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "NebulaClassIE")?;
        let mut info = parse_nebula_video(raw, &slug, Some(url))?;
        info.extractor = Some("nebula:media".to_owned());
        info.extractor_key = Some("NebulaClass".to_owned());
        info.extra
            .insert("display_id".to_owned(), Value::String(ep));
        Ok(info)
    }
}

impl InfoExtractor for NebulaSubscriptionsIE {
    fn ie_key(&self) -> &'static str {
        "nebula:subscriptions"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let list_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "NebulaSubscriptionsIE")?;
        parse_nebula_subscriptions(raw, &list_id, Some(url))
    }
}
