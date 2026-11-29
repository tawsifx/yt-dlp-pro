//! Patreon extractors (`PatreonIe`, `PatreonCampaignIe`)
//! matching `yt_dlp/extractor/patreon.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Thumbnail,
};

use crate::common::{
    clean_html, determine_ext, extract_context_json, make_playlist_info, mimetype_to_ext,
    parse_iso8601_timestamp, timestamp_to_upload_date, value_as_str, value_as_u64,
};

static PATREON_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.)?patreon\.com/(?:creation\?hid=|(?:[^/?#]+/)?posts/(?:[\w-]+-)?)(?P<id>\d+)",
    )
    .expect("valid Patreon URL regex")
});

static PATREON_CAMPAIGN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.)?patreon\.com/(?:(?:m|api/campaigns)/(?P<campaign_id>\d+)|(?:cw?/)?(?P<vanity>[\w-]+))(?:/posts)?/?(?:$|[?#])",
    )
    .expect("valid PatreonCampaign URL regex")
});

/// Patreon single post extractor (`patreon`).
#[derive(Debug, Default, Clone, Copy)]
pub struct PatreonIe;

impl PatreonIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        PATREON_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for PatreonIe {
    fn ie_key(&self) -> &'static str {
        "Patreon"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let post_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;
        parse_patreon_post_json(&json, &post_id, url, self.ie_key())
    }
}

/// Patreon campaign/creator posts extractor (`patreon:campaign`).
#[derive(Debug, Default, Clone, Copy)]
pub struct PatreonCampaignIe;

impl PatreonCampaignIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_target(url: &str) -> Option<(Option<String>, Option<String>)> {
        let caps = PATREON_CAMPAIGN_RE.captures(url)?;
        let campaign_id = caps.name("campaign_id").map(|m| m.as_str().to_owned());
        let vanity = caps.name("vanity").map(|m| m.as_str().to_owned());
        if let Some(ref v) = vanity {
            let lower = v.to_ascii_lowercase();
            if lower == "creation" || lower == "posts" || lower == "rss" {
                return None;
            }
        }
        if campaign_id.is_none() && vanity.is_none() {
            return None;
        }
        Some((campaign_id, vanity))
    }
}

impl InfoExtractor for PatreonCampaignIe {
    fn ie_key(&self) -> &'static str {
        "PatreonCampaign"
    }

    fn suitable(&self, url: &str) -> bool {
        !PatreonIe::new().suitable(url) && Self::extract_target(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (campaign_id, vanity) = Self::extract_target(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let fallback_id = campaign_id
            .or(vanity)
            .unwrap_or_else(|| "campaign".to_owned());
        let json = extract_context_json(ctx)?;
        parse_patreon_campaign_json(&json, &fallback_id, url, self.ie_key())
    }
}

/// Parse Patreon `/api/posts/{id}` JSON:API response into an `InfoDict`.
pub fn parse_patreon_post_json(
    root: &Value,
    post_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let data = root.get("data").unwrap_or(root);
    let attributes = data.get("attributes").unwrap_or(data);

    let title = value_as_str(attributes.get("title"))
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|| format!("Patreon post {post_id}"));

    let description = value_as_str(attributes.get("content"))
        .or_else(|| value_as_str(attributes.get("content_teaser_text")))
        .or_else(|| value_as_str(attributes.get("cleaned_teaser_text")))
        .and_then(|raw| clean_html(&raw));

    let mut thumbnails = Vec::new();
    if let Some(thumb) = value_as_str(attributes.pointer("/image/large_url"))
        .or_else(|| value_as_str(attributes.pointer("/image/url")))
    {
        thumbnails.push(Thumbnail {
            url: thumb,
            ..Default::default()
        });
    }

    let timestamp =
        value_as_str(attributes.get("published_at")).and_then(|s| parse_iso8601_timestamp(&s));
    let upload_date = timestamp.and_then(timestamp_to_upload_date);
    let like_count = value_as_u64(attributes.get("like_count"));
    let comment_count = value_as_u64(attributes.get("comment_count"));

    let mut uploader = None;
    let mut uploader_id = None;
    let mut uploader_url = None;
    let mut channel = None;
    let mut channel_id = None;
    let mut channel_url = None;
    let mut tags = Vec::new();
    let mut formats = Vec::new();
    let mut extra = IndexMap::new();

    if let Some(included) = root.get("included").and_then(Value::as_array) {
        let mut media_idx = 0usize;
        for item in included {
            let item_type = value_as_str(item.get("type")).unwrap_or_default();
            match item_type.as_str() {
                "media" => {
                    let media_attrs = item.get("attributes").unwrap_or(item);
                    let download_url = value_as_str(media_attrs.get("download_url"));
                    let ext = value_as_str(media_attrs.get("mimetype"))
                        .as_deref()
                        .and_then(|m| mimetype_to_ext(Some(m)))
                        .or_else(|| download_url.as_deref().map(|u| determine_ext(u, "mp4")));
                    let filesize = value_as_u64(media_attrs.get("size_bytes"));
                    if let (Some(url), Some(ext)) = (download_url, ext)
                        && filesize.is_some()
                    {
                        media_idx += 1;
                        formats.push(Format {
                            format_id: format!("media-{media_idx}"),
                            url,
                            ext,
                            filesize,
                            format: value_as_str(media_attrs.get("file_name")),
                            protocol: Some("https".to_owned()),
                            ..Default::default()
                        });
                    }
                }
                "user" => {
                    uploader = value_as_str(item.pointer("/attributes/full_name"));
                    uploader_id = value_as_str(item.get("id"));
                    uploader_url = value_as_str(item.pointer("/attributes/url"));
                }
                "post_tag" => {
                    if let Some(tag) = value_as_str(item.pointer("/attributes/value")) {
                        tags.push(tag);
                    }
                }
                "campaign" => {
                    channel = value_as_str(item.pointer("/attributes/name"))
                        .or_else(|| value_as_str(item.pointer("/attributes/title")));
                    channel_id = value_as_str(item.get("id"));
                    channel_url = value_as_str(item.pointer("/attributes/url"));
                    if let Some(patrons) = value_as_u64(item.pointer("/attributes/patron_count")) {
                        extra.insert("channel_follower_count".to_owned(), Value::from(patrons));
                    }
                }
                _ => {}
            }
        }
    }

    if let Some(post_file) = attributes.get("post_file").and_then(Value::as_object)
        && let Some(file_url) = value_as_str(post_file.get("url"))
    {
        let name_ext = value_as_str(post_file.get("name"))
            .map(|n| determine_ext(&n, ""))
            .filter(|e| !e.is_empty());
        let url_ext = determine_ext(&file_url, "mp4");
        let ext = name_ext.unwrap_or(url_ext);
        let protocol = if ext == "m3u8" {
            Some("m3u8_native".to_owned())
        } else {
            Some("https".to_owned())
        };
        formats.push(Format {
            format_id: "post_file".to_owned(),
            url: file_url,
            ext,
            protocol,
            ..Default::default()
        });
    }

    if let Some(embed_url) = value_as_str(attributes.pointer("/embed/url")) {
        extra.insert("embed_url".to_owned(), Value::String(embed_url));
    }

    if formats.is_empty() && !extra.contains_key("embed_url") {
        let can_view = attributes
            .get("current_user_can_view")
            .and_then(Value::as_bool);
        if can_view == Some(false) {
            return Err(ExtractorError::extractor(
                "You do not have access to this post",
                true,
            ));
        }
        return Err(ExtractorError::extractor(
            "No supported media found in this post",
            true,
        ));
    }

    if let Some(cc) = comment_count {
        extra.insert("comment_count".to_owned(), Value::from(cc));
    }

    let primary_url = formats.first().map(|f| f.url.clone());
    let primary_ext = formats.first().map(|f| f.ext.clone());

    Ok(InfoDict {
        id: post_id.to_owned(),
        title,
        url: primary_url,
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        description,
        uploader,
        uploader_id,
        uploader_url,
        channel,
        channel_id,
        channel_url,
        like_count,
        upload_date,
        timestamp,
        ext: primary_ext,
        formats,
        thumbnails,
        tags,
        extra,
        ..Default::default()
    })
}

/// Parse Patreon campaign `/api/posts?filter[campaign_id]=...` response into a playlist `InfoDict`.
pub fn parse_patreon_campaign_json(
    root: &Value,
    campaign_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let mut entries = Vec::new();
    if let Some(posts) = root.get("data").and_then(Value::as_array) {
        for post in posts {
            let post_id = value_as_str(post.get("id"));
            let patreon_url = value_as_str(post.pointer("/attributes/patreon_url"))
                .or_else(|| value_as_str(post.pointer("/attributes/url")));
            if let Some(path) = patreon_url {
                let full_url = if path.starts_with("http") {
                    path
                } else {
                    format!("https://www.patreon.com/{}", path.trim_start_matches('/'))
                };
                entries.push(json!({
                    "_type": "url",
                    "id": post_id,
                    "url": full_url,
                    "ie_key": "Patreon",
                }));
            }
        }
    }

    let title = value_as_str(root.pointer("/campaign/attributes/name"))
        .or_else(|| value_as_str(root.pointer("/meta/campaign_name")))
        .unwrap_or_else(|| format!("Patreon campaign {campaign_id}"));

    Ok(make_playlist_info(
        campaign_id,
        title,
        Some(webpage_url.to_owned()),
        ie_key,
        entries,
    ))
}
