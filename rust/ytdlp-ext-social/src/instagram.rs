//! Instagram extractors (`InstagramIe`, `InstagramUserIe`, `InstagramStoryIe`)
//! matching `yt_dlp/extractor/instagram.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Thumbnail,
};

use crate::common::{
    extract_context_json, extract_og_info, timestamp_to_upload_date, unescape_html, value_as_f64,
    value_as_i64, value_as_str, value_as_u32, value_as_u64,
};

static INSTAGRAM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?instagram\.com(?:/[^/?#]+)?/(?:p|tv|reels?)/(?P<id>[^/?#&]+)")
        .expect("valid Instagram URL regex")
});

static INSTAGRAM_USER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?instagram\.com/(?P<id>[^/?#]{2,})/?(?:$|[?#])")
        .expect("valid InstagramUser URL regex")
});

static INSTAGRAM_STORY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?instagram\.com/stories/(?P<user>[^/?#]+)(?:/(?P<id>\d+))?")
        .expect("valid InstagramStory URL regex")
});

static SHARED_DATA_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)sharedData\s*=\s*(\{.+?\})\s*;\s*[<\n]").expect("valid sharedData regex")
});

const RESERVED_USER_PATHS: &[&str] = &[
    "p",
    "tv",
    "reel",
    "reels",
    "stories",
    "explore",
    "accounts",
    "direct",
    "share",
    "about",
    "legal",
    "developer",
];

/// Instagram post / reel / TV extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct InstagramIe;

impl InstagramIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        if url.contains("/share/") || url.contains("/reels/audio/") {
            return None;
        }
        INSTAGRAM_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for InstagramIe {
    fn ie_key(&self) -> &'static str {
        "Instagram"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let shortcode =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;

        if let Ok(json) = extract_context_json(ctx) {
            return parse_instagram_media_json(&json, &shortcode, url, self.ie_key());
        }

        if let Some(html) = ctx.webpage.as_deref() {
            if let Some(caps) = SHARED_DATA_RE.captures(html)
                && let Ok(json) = serde_json::from_str::<Value>(&caps[1])
                && let Ok(info) = parse_instagram_media_json(&json, &shortcode, url, self.ie_key())
            {
                return Ok(info);
            }
            if let Some(info) =
                extract_og_info(html, &shortcode, url, self.ie_key(), "Instagram Video")
            {
                return Ok(info);
            }
        }

        Err(ExtractorError::extractor(
            "Unable to extract Instagram post without API JSON or webpage metadata",
            true,
        ))
    }
}

/// Instagram user profile extractor (`instagram:user`).
#[derive(Debug, Default, Clone, Copy)]
pub struct InstagramUserIe;

impl InstagramUserIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        let caps = INSTAGRAM_USER_RE.captures(url)?;
        let id = caps.name("id")?.as_str();
        if RESERVED_USER_PATHS
            .iter()
            .any(|p| p.eq_ignore_ascii_case(id))
        {
            return None;
        }
        Some(id.to_owned())
    }
}

impl InfoExtractor for InstagramUserIe {
    fn ie_key(&self) -> &'static str {
        "InstagramUser"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let username =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;

        let json = if let Ok(j) = extract_context_json(ctx) {
            j
        } else if let Some(html) = ctx.webpage.as_deref()
            && let Some(caps) = SHARED_DATA_RE.captures(html)
            && let Ok(j) = serde_json::from_str::<Value>(&caps[1])
        {
            j
        } else {
            return Err(ExtractorError::extractor(
                "No webpage sharedData or JSON provided for InstagramUser",
                true,
            ));
        };

        let user = json
            .pointer("/entry_data/ProfilePage/0/graphql/user")
            .or_else(|| json.pointer("/data/user"))
            .unwrap_or(&json);
        let full_name = value_as_str(user.get("full_name")).unwrap_or_else(|| username.clone());
        let user_id = value_as_str(user.get("id"));

        let mut extra = IndexMap::new();
        extra.insert("_type".to_owned(), Value::String("playlist".to_owned()));
        if let Some(count) = value_as_u64(user.pointer("/edge_owner_to_timeline_media/count")) {
            extra.insert("playlist_count".to_owned(), Value::from(count));
        }

        Ok(InfoDict {
            id: username.clone(),
            title: full_name,
            webpage_url: Some(url.to_owned()),
            extractor: Some(self.ie_key().to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            uploader_id: user_id,
            channel: Some(username.clone()),
            uploader_url: Some(format!("https://www.instagram.com/{username}/")),
            extra,
            ..Default::default()
        })
    }
}

/// Instagram story / highlights extractor (`instagram:story`).
#[derive(Debug, Default, Clone, Copy)]
pub struct InstagramStoryIe;

impl InstagramStoryIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<(String, Option<String>)> {
        let caps = INSTAGRAM_STORY_RE.captures(url)?;
        let user = caps.name("user")?.as_str().to_owned();
        let id = caps.name("id").map(|m| m.as_str().to_owned());
        if user == "highlights" && id.is_none() {
            return None;
        }
        Some((user, id))
    }
}

impl InfoExtractor for InstagramStoryIe {
    fn ie_key(&self) -> &'static str {
        "InstagramStory"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (username, story_id) =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;

        let reels = json.get("reels").unwrap_or(&json);
        let reel_key = if username == "highlights" {
            story_id
                .as_deref()
                .map(|id| format!("highlight:{id}"))
                .unwrap_or_default()
        } else {
            reels
                .as_object()
                .and_then(|obj| obj.keys().next().cloned())
                .unwrap_or_default()
        };

        let reel = reels.get(&reel_key).unwrap_or(reels);
        let items = reel
            .get("items")
            .and_then(Value::as_array)
            .ok_or_else(|| ExtractorError::extractor("No story items found", true))?;

        let target_item = if let Some(sid) = story_id.as_deref() {
            items
                .iter()
                .find(|item| {
                    value_as_str(item.get("pk"))
                        .or_else(|| value_as_str(item.get("id")))
                        .as_deref()
                        == Some(sid)
                })
                .or_else(|| items.first())
        } else {
            items.first()
        }
        .ok_or_else(|| ExtractorError::extractor("Empty story items list", true))?;

        let display_id = story_id.unwrap_or(username);
        parse_instagram_media_json(target_item, &display_id, url, self.ie_key())
    }
}

/// Parse Instagram media JSON (`items[0]`, `data.xig_polaris_media.if_not_gated_logged_out`,
/// `data.xdt_api__v1__media__shortcode__web_info.items[0]`, or GraphQL `shortcode_media`).
pub fn parse_instagram_media_json(
    root: &Value,
    fallback_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let media = root
        .pointer("/items/0")
        .or_else(|| root.pointer("/data/xdt_api__v1__media__shortcode__web_info/items/0"))
        .or_else(|| root.pointer("/data/xig_polaris_media/if_not_gated_logged_out"))
        .or_else(|| root.pointer("/data/shortcode_media"))
        .or_else(|| root.pointer("/entry_data/PostPage/0/graphql/shortcode_media"))
        .unwrap_or(root);

    let video_id = value_as_str(media.get("code").or_else(|| media.get("shortcode")))
        .unwrap_or_else(|| fallback_id.to_owned());

    let mut formats = Vec::new();
    if let Some(versions) = media.get("video_versions").and_then(Value::as_array) {
        for (idx, v) in versions.iter().enumerate() {
            if let Some(vurl) = value_as_str(v.get("url")) {
                formats.push(Format {
                    format_id: value_as_str(v.get("id")).unwrap_or_else(|| format!("mp4-{idx}")),
                    url: unescape_html(&vurl),
                    ext: "mp4".to_owned(),
                    width: value_as_u32(v.get("width")),
                    height: value_as_u32(v.get("height")),
                    protocol: Some("https".to_owned()),
                    ..Default::default()
                });
            }
        }
    }

    if let Some(vurl) = value_as_str(media.get("video_url"))
        && !formats.iter().any(|f| f.url == vurl)
    {
        formats.push(Format {
            format_id: "mp4".to_owned(),
            url: unescape_html(&vurl),
            ext: "mp4".to_owned(),
            width: value_as_u32(media.pointer("/dimensions/width")),
            height: value_as_u32(media.pointer("/dimensions/height")),
            protocol: Some("https".to_owned()),
            ..Default::default()
        });
    }

    if formats.is_empty() {
        return Err(ExtractorError::extractor(
            "No video formats found in Instagram media JSON",
            true,
        ));
    }

    let mut thumbnails = Vec::new();
    if let Some(candidates) = media
        .pointer("/image_versions2/candidates")
        .and_then(Value::as_array)
    {
        for c in candidates {
            if let Some(turl) = value_as_str(c.get("url")) {
                thumbnails.push(Thumbnail {
                    url: unescape_html(&turl),
                    width: value_as_u32(c.get("width")),
                    height: value_as_u32(c.get("height")),
                    ..Default::default()
                });
            }
        }
    } else if let Some(thumb) = value_as_str(
        media
            .get("display_url")
            .or_else(|| media.get("thumbnail_src")),
    ) {
        thumbnails.push(Thumbnail {
            url: unescape_html(&thumb),
            ..Default::default()
        });
    }

    let user = media
        .get("user")
        .or_else(|| media.get("owner"))
        .unwrap_or(media);
    let channel = value_as_str(user.get("username"));
    let uploader = value_as_str(user.get("full_name")).or_else(|| channel.clone());
    let uploader_id = value_as_str(user.get("pk").or_else(|| user.get("id")));
    let title = match &channel {
        Some(ch) => format!("Video by {ch}"),
        None => format!("Video {video_id}"),
    };

    let description = value_as_str(
        media
            .pointer("/caption/text")
            .or_else(|| media.pointer("/edge_media_to_caption/edges/0/node/text")),
    );
    let timestamp = value_as_i64(
        media
            .get("taken_at")
            .or_else(|| media.get("taken_at_timestamp")),
    );
    let duration = value_as_f64(media.get("video_duration"), 1.0);
    let like_count = value_as_u64(
        media
            .get("like_count")
            .or_else(|| media.pointer("/edge_media_preview_like/count")),
    );
    let view_count = value_as_u64(
        media
            .get("play_count")
            .or_else(|| media.get("view_count"))
            .or_else(|| media.get("video_view_count")),
    );

    let mut extra = IndexMap::new();
    if let Some(cc) = value_as_u64(
        media
            .get("comment_count")
            .or_else(|| media.pointer("/edge_media_to_parent_comment/count")),
    ) {
        extra.insert("comment_count".to_owned(), Value::from(cc));
    }

    Ok(InfoDict {
        id: video_id,
        title,
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        description,
        uploader,
        uploader_id,
        channel,
        duration,
        view_count,
        like_count,
        timestamp,
        upload_date: timestamp.and_then(timestamp_to_upload_date),
        ext: Some("mp4".to_owned()),
        formats,
        thumbnails,
        extra,
        ..Default::default()
    })
}
