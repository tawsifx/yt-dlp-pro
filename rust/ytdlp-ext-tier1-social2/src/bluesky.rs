//! Bluesky extractor (`BlueskyIe`) matching `yt_dlp/extractor/bluesky.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::common::{
    extract_context_json, mimetype_to_ext, parse_iso8601_timestamp, timestamp_to_upload_date,
    truncate_string, value_as_str, value_as_u32, value_as_u64,
};

static BLUESKY_HTTP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.)?(?:bsky\.app|main\.bsky\.dev)/profile/(?P<handle>[\w.:%-]+)/post/(?P<id>\w+)",
    )
    .expect("valid Bluesky HTTP URL regex")
});

static BLUESKY_AT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^at://(?P<handle>[\w.:%-]+)/app\.bsky\.feed\.post/(?P<id>\w+)")
        .expect("valid Bluesky AT URI regex")
});

/// Bluesky post video extractor (`Bluesky`).
#[derive(Debug, Default, Clone, Copy)]
pub struct BlueskyIe;

impl BlueskyIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_handle_and_id(url: &str) -> Option<(String, String)> {
        let caps = BLUESKY_HTTP_RE
            .captures(url)
            .or_else(|| BLUESKY_AT_RE.captures(url))?;
        Some((
            caps.name("handle")?.as_str().to_owned(),
            caps.name("id")?.as_str().to_owned(),
        ))
    }
}

impl InfoExtractor for BlueskyIe {
    fn ie_key(&self) -> &'static str {
        "Bluesky"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_handle_and_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (_handle, post_id) = Self::extract_handle_and_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;
        parse_bluesky_post_json(&json, &post_id, url, self.ie_key())
    }
}

/// Parse Bluesky `app.bsky.feed.getPostThread` JSON response into an `InfoDict`.
pub fn parse_bluesky_post_json(
    root: &Value,
    post_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let post = root.pointer("/thread/post").unwrap_or(root);

    // Support direct video embed, recordWithMedia embed, or quoted record embed.
    let (embed, record) = if post.pointer("/embed/playlist").is_some() {
        (post.get("embed"), post.get("record"))
    } else if post.pointer("/embed/media/playlist").is_some() {
        (
            post.pointer("/embed/media"),
            post.pointer("/record/embed/media"),
        )
    } else if let Some(nested) = post
        .pointer("/embed/record/record")
        .or_else(|| post.pointer("/embed/record"))
        && nested.pointer("/embeds/0/playlist").is_some()
    {
        return parse_bluesky_post_json(nested, post_id, webpage_url, ie_key);
    } else {
        (
            post.get("embed").or_else(|| post.pointer("/embeds/0")),
            post.get("record").or_else(|| post.get("value")),
        )
    };

    let playlist_url = embed.and_then(|e| value_as_str(e.get("playlist")));
    let mut formats = Vec::new();
    if let Some(hls_url) = playlist_url {
        formats.push(Format {
            format_id: "hls".to_owned(),
            url: hls_url,
            ext: "mp4".to_owned(),
            protocol: Some("m3u8_native".to_owned()),
            ..Default::default()
        });
    }

    let video_cid = embed
        .and_then(|e| value_as_str(e.get("cid")))
        .or_else(|| record.and_then(|r| value_as_str(r.pointer("/video/ref/$link"))));
    let did = value_as_str(post.pointer("/author/did"));
    let pds_endpoint =
        value_as_str(root.get("pds_endpoint")).unwrap_or_else(|| "https://bsky.social".to_owned());

    if let (Some(did_str), Some(cid)) = (&did, &video_cid) {
        let blob_url = format!(
            "{}/xrpc/com.atproto.sync.getBlob?did={did_str}&cid={cid}",
            pds_endpoint.trim_end_matches('/')
        );
        let ext = record
            .and_then(|r| value_as_str(r.pointer("/video/mimeType")))
            .as_deref()
            .and_then(|m| mimetype_to_ext(Some(m)))
            .unwrap_or_else(|| "mp4".to_owned());
        formats.push(Format {
            format_id: "blob".to_owned(),
            url: blob_url,
            ext,
            quality: Some(1.0),
            width: embed.and_then(|e| value_as_u32(e.pointer("/aspectRatio/width"))),
            height: embed.and_then(|e| value_as_u32(e.pointer("/aspectRatio/height"))),
            filesize: record.and_then(|r| value_as_u64(r.pointer("/video/size"))),
            protocol: Some("https".to_owned()),
            ..Default::default()
        });
    }

    if formats.is_empty() {
        return Err(ExtractorError::extractor(
            "No video could be found in this post",
            true,
        ));
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let (Some(did_str), Some(captions)) = (
        &did,
        record
            .and_then(|r| r.get("captions"))
            .and_then(Value::as_array),
    ) {
        for cap in captions {
            if let Some(cid) = value_as_str(cap.pointer("/file/ref/$link")) {
                let lang = value_as_str(cap.get("lang")).unwrap_or_else(|| "und".to_owned());
                let ext = value_as_str(cap.pointer("/file/mimeType"))
                    .as_deref()
                    .and_then(|m| mimetype_to_ext(Some(m)))
                    .unwrap_or_else(|| "vtt".to_owned());
                let url = format!(
                    "{}/xrpc/com.atproto.sync.getBlob?did={did_str}&cid={cid}",
                    pds_endpoint.trim_end_matches('/')
                );
                subtitles.entry(lang).or_default().push(Subtitle {
                    url: Some(url),
                    ext,
                    ..Default::default()
                });
            }
        }
    }

    let description = record.and_then(|r| value_as_str(r.get("text")));
    let title = description
        .as_deref()
        .map(|t| truncate_string(&t.replace('\n', " "), 72))
        .unwrap_or_else(|| format!("Bluesky post {post_id}"));

    let mut thumbnails = Vec::new();
    if let Some(thumb) = embed.and_then(|e| value_as_str(e.get("thumbnail"))) {
        thumbnails.push(Thumbnail {
            url: thumb,
            ..Default::default()
        });
    }

    let uploader = value_as_str(post.pointer("/author/displayName"));
    let uploader_id = value_as_str(post.pointer("/author/handle"));
    let uploader_url = uploader_id
        .as_deref()
        .map(|h| format!("https://bsky.app/profile/{h}"));
    let channel_url = did
        .as_deref()
        .map(|d| format!("https://bsky.app/profile/{d}"));

    let timestamp = value_as_str(post.get("indexedAt")).and_then(|s| parse_iso8601_timestamp(&s));
    let upload_date = timestamp.and_then(timestamp_to_upload_date);
    let like_count = value_as_u64(post.get("likeCount"));

    let mut tags = Vec::new();
    let mut age_limit = None;
    if let Some(labels) = post.get("labels").and_then(Value::as_array) {
        for lbl in labels {
            if let Some(val) = value_as_str(lbl.get("val")) {
                if matches!(val.as_str(), "sexual" | "porn" | "graphic-media") {
                    age_limit = Some(18);
                }
                if !tags.contains(&val) {
                    tags.push(val);
                }
            }
        }
    }

    let mut extra = IndexMap::new();
    if let Some(reposts) = value_as_u64(post.get("repostCount")) {
        extra.insert("repost_count".to_owned(), Value::from(reposts));
    }
    if let Some(replies) = value_as_u64(post.get("replyCount")) {
        extra.insert("comment_count".to_owned(), Value::from(replies));
    }
    if let Some(age) = age_limit {
        extra.insert("age_limit".to_owned(), Value::from(age));
    }
    if let Some(alt) = embed.and_then(|e| value_as_str(e.get("alt"))) {
        extra.insert("alt_title".to_owned(), Value::String(alt));
    }

    let id = value_as_str(post.get("uri"))
        .and_then(|u| u.rsplit('/').next().map(str::to_owned))
        .unwrap_or_else(|| post_id.to_owned());

    let primary_url = formats.last().map(|f| f.url.clone());
    let primary_ext = formats.last().map(|f| f.ext.clone());

    Ok(InfoDict {
        id,
        title,
        url: primary_url,
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        description,
        uploader,
        uploader_id,
        uploader_url,
        channel_id: did,
        channel_url,
        like_count,
        upload_date,
        timestamp,
        ext: primary_ext,
        formats,
        subtitles,
        thumbnails,
        tags,
        extra,
        ..Default::default()
    })
}
