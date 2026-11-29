//! Pinterest extractors (`PinterestIe`, `PinterestCollectionIe`)
//! matching `yt_dlp/extractor/pinterest.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Thumbnail,
};

use crate::common::{
    determine_ext, extract_context_json, make_playlist_info, parse_iso8601_timestamp,
    timestamp_to_upload_date, value_as_f64, value_as_str, value_as_u32, value_as_u64,
};

const PINTEREST_DOMAIN: &str = r"https?://(?:[^/]+\.)?pinterest\.(?:com|fr|de|ch|jp|cl|ca|it|co\.uk|nz|ru|com\.au|at|pt|co\.kr|es|com\.mx|dk|ph|th|com\.uy|co|nl|info|kr|ie|vn|com\.vn|ec|mx|in|pe|co\.at|hu|co\.in|co\.nz|id|com\.ec|com\.py|tw|be|uk|com\.bo|com\.pe)";

static PINTEREST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"{PINTEREST_DOMAIN}/pin/(?:[\w-]+--)?(?P<id>\d+)"))
        .expect("valid Pinterest URL regex")
});

static PINTEREST_COLLECTION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"{PINTEREST_DOMAIN}/(?P<username>[^/]+)/(?P<id>[^/?#&]+)"
    ))
    .expect("valid PinterestCollection URL regex")
});

/// Pinterest single pin video extractor (`Pinterest`).
#[derive(Debug, Default, Clone, Copy)]
pub struct PinterestIe;

impl PinterestIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        PINTEREST_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for PinterestIe {
    fn ie_key(&self) -> &'static str {
        "Pinterest"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let pin_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;
        parse_pinterest_pin_json(&json, &pin_id, url, self.ie_key())
    }
}

/// Pinterest board/collection extractor (`PinterestCollection`).
#[derive(Debug, Default, Clone, Copy)]
pub struct PinterestCollectionIe;

impl PinterestCollectionIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_user_and_slug(url: &str) -> Option<(String, String)> {
        if PinterestIe::new().suitable(url) {
            return None;
        }
        let caps = PINTEREST_COLLECTION_RE.captures(url)?;
        Some((
            caps.name("username")?.as_str().to_owned(),
            caps.name("id")?.as_str().to_owned(),
        ))
    }
}

impl InfoExtractor for PinterestCollectionIe {
    fn ie_key(&self) -> &'static str {
        "PinterestCollection"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_user_and_slug(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (_username, slug) = Self::extract_user_and_slug(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;
        parse_pinterest_board_json(&json, &slug, url, self.ie_key())
    }
}

/// Parse Pinterest `PinResource` JSON response into an `InfoDict`.
pub fn parse_pinterest_pin_json(
    root: &Value,
    pin_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let data = root
        .pointer("/resource_response/data")
        .or_else(|| root.get("data"))
        .unwrap_or(root);

    let id = value_as_str(data.get("id")).unwrap_or_else(|| pin_id.to_owned());
    let title = value_as_str(data.get("title"))
        .or_else(|| value_as_str(data.get("grid_title")))
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("Pinterest pin {id}"));
    let description =
        value_as_str(data.get("seo_description")).or_else(|| value_as_str(data.get("description")));
    let timestamp = value_as_str(data.get("created_at")).and_then(|s| parse_iso8601_timestamp(&s));
    let upload_date = timestamp.and_then(timestamp_to_upload_date);

    let mut thumbnails = Vec::new();
    if let Some(images) = data.get("images").and_then(Value::as_object) {
        for (key, thumb) in images {
            if let Some(thumb_url) = value_as_str(thumb.get("url")) {
                thumbnails.push(Thumbnail {
                    url: thumb_url,
                    id: Some(key.clone()),
                    width: value_as_u32(thumb.get("width")),
                    height: value_as_u32(thumb.get("height")),
                    ..Default::default()
                });
            }
        }
    }

    let video_list = data
        .pointer("/videos/video_list")
        .or_else(|| data.pointer("/story_pin_data/pages/0/blocks/0/video/video_list"))
        .and_then(Value::as_object);

    let mut formats = Vec::new();
    let mut duration = None;
    if let Some(list) = video_list {
        for (format_id, fmt_obj) in list {
            let Some(fmt_url) = value_as_str(fmt_obj.get("url")) else {
                continue;
            };
            if duration.is_none() {
                duration = value_as_f64(fmt_obj.get("duration"), 1000.0);
            }
            let ext = determine_ext(&fmt_url, "mp4");
            let is_hls = format_id.to_ascii_lowercase().contains("hls") || ext == "m3u8";
            formats.push(Format {
                format_id: format_id.clone(),
                url: fmt_url,
                ext: if is_hls { "mp4".to_owned() } else { ext },
                width: value_as_u32(fmt_obj.get("width")),
                height: value_as_u32(fmt_obj.get("height")),
                protocol: Some(if is_hls { "m3u8_native" } else { "https" }.to_owned()),
                ..Default::default()
            });
        }
    }

    let mut extra = IndexMap::new();
    if formats.is_empty() {
        let domain = value_as_str(data.get("domain")).unwrap_or_default();
        if !domain.eq_ignore_ascii_case("uploaded by user")
            && let Some(embed_src) = value_as_str(data.pointer("/embed/src"))
        {
            extra.insert("embed_url".to_owned(), Value::String(embed_src));
        } else {
            return Err(ExtractorError::extractor(
                "No video formats found in Pinterest pin",
                true,
            ));
        }
    }

    if let Some(repin) = value_as_u64(data.get("repin_count")) {
        extra.insert("repost_count".to_owned(), Value::from(repin));
    }
    if let Some(comments) = value_as_u64(data.get("comment_count")) {
        extra.insert("comment_count".to_owned(), Value::from(comments));
    }

    let categories = data
        .pointer("/pin_join/visual_annotation")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| value_as_str(Some(v)))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let tags = data
        .get("hashtags")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| value_as_str(Some(v)))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let primary_url = formats.first().map(|f| f.url.clone());
    let primary_ext = formats.first().map(|f| f.ext.clone());

    Ok(InfoDict {
        id,
        title,
        url: primary_url,
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        description,
        uploader: value_as_str(data.pointer("/closeup_attribution/full_name")),
        uploader_id: value_as_str(data.pointer("/closeup_attribution/id")),
        duration,
        upload_date,
        timestamp,
        ext: primary_ext,
        formats,
        thumbnails,
        tags,
        categories,
        extra,
        ..Default::default()
    })
}

/// Parse Pinterest `BoardFeedResource` / `BoardResource` JSON into a playlist `InfoDict`.
pub fn parse_pinterest_board_json(
    root: &Value,
    slug: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let board_id = value_as_str(root.pointer("/board/id"))
        .or_else(|| value_as_str(root.pointer("/resource_response/data/id")))
        .unwrap_or_else(|| slug.to_owned());
    let title = value_as_str(root.pointer("/board/name"))
        .or_else(|| value_as_str(root.pointer("/resource_response/data/name")))
        .unwrap_or_else(|| slug.to_owned());

    let feed = root
        .pointer("/resource_response/data")
        .and_then(Value::as_array)
        .or_else(|| root.get("data").and_then(Value::as_array));

    let mut entries = Vec::new();
    if let Some(items) = feed {
        for item in items {
            if value_as_str(item.get("type")).as_deref() == Some("pin")
                && let Some(pin_id) = value_as_str(item.get("id"))
            {
                entries.push(json!({
                    "_type": "url",
                    "id": pin_id,
                    "url": format!("https://www.pinterest.com/pin/{pin_id}/"),
                    "ie_key": "Pinterest",
                }));
            }
        }
    }

    Ok(make_playlist_info(
        board_id,
        title,
        Some(webpage_url.to_owned()),
        ie_key,
        entries,
    ))
}
