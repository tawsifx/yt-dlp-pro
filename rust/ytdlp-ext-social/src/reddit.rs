//! Reddit extractor (`RedditIe`) matching `yt_dlp/extractor/reddit.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::common::{
    extract_context_json, timestamp_to_upload_date, truncate_string, unescape_html,
    update_url_query, value_as_f64, value_as_i64, value_as_str, value_as_u32, value_as_u64,
};

static REDDIT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:\w+\.)?reddit(?:media)?\.com/(?P<slug>(?:(?:r|user)/[^/]+/)?comments/(?P<id>[^/?#&]+))",
    )
    .expect("valid Reddit URL regex")
});

static VREDDIT_ID_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"https?://v\.redd\.it/(?P<id>[^/?#&]+)").expect("valid v.redd.it regex")
});

/// Reddit post/video extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct RedditIe;

impl RedditIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_slug_and_id(url: &str) -> Option<(String, String)> {
        let caps = REDDIT_RE.captures(url)?;
        Some((
            caps.name("slug")?.as_str().to_owned(),
            caps.name("id")?.as_str().to_owned(),
        ))
    }
}

impl InfoExtractor for RedditIe {
    fn ie_key(&self) -> &'static str {
        "Reddit"
    }

    fn suitable(&self, url: &str) -> bool {
        REDDIT_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (_slug, post_id) = Self::extract_slug_and_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;
        parse_reddit_json(&json, &post_id, url, self.ie_key())
    }
}

/// Parse Reddit `/.json` listing response (`[0].data.children[0].data` or post object).
pub fn parse_reddit_json(
    root: &Value,
    post_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    if value_as_u64(root.get("error")) == Some(403) {
        let reason = value_as_str(root.get("reason")).unwrap_or_else(|| "forbidden".to_owned());
        return Err(ExtractorError::extractor(
            format!("HTTP Error 403 Forbidden; reason given: {reason}"),
            true,
        ));
    }

    let data = root
        .pointer("/0/data/children/0/data")
        .or_else(|| root.pointer("/data/children/0/data"))
        .unwrap_or(root);

    let full_title =
        value_as_str(data.get("title")).unwrap_or_else(|| format!("Reddit post {post_id}"));
    let title = truncate_string(&full_title, 72);
    let description = value_as_str(data.get("selftext")).filter(|s| !s.is_empty());
    let timestamp = value_as_i64(data.get("created_utc"));
    let upload_date = timestamp.and_then(timestamp_to_upload_date);
    let uploader = value_as_str(data.get("author"));
    let channel_id = value_as_str(data.get("subreddit"));
    let like_count = value_as_u64(data.get("ups"));

    let mut thumbnails = Vec::new();
    if let Some(images) = data.pointer("/preview/images").and_then(Value::as_array) {
        for image in images {
            push_reddit_thumbnail(image.get("source"), &mut thumbnails);
            if let Some(resolutions) = image.get("resolutions").and_then(Value::as_array) {
                for res in resolutions {
                    push_reddit_thumbnail(Some(res), &mut thumbnails);
                }
            }
        }
    }

    let mut extra = IndexMap::new();
    extra.insert("alt_title".to_owned(), Value::String(full_title));
    extra.insert("display_id".to_owned(), Value::String(post_id.to_owned()));
    if let Some(downs) = value_as_u64(data.get("downs")) {
        extra.insert("dislike_count".to_owned(), Value::from(downs));
    }
    if let Some(comments) = value_as_u64(data.get("num_comments")) {
        extra.insert("comment_count".to_owned(), Value::from(comments));
    }
    if let Some(over_18) = data.get("over_18").and_then(Value::as_bool) {
        extra.insert(
            "age_limit".to_owned(),
            Value::from(if over_18 { 18 } else { 0 }),
        );
    }

    // Locate reddit_video either on the post or on crosspost_parent_list.
    let reddit_video = find_reddit_video(data);
    if let Some(rv) = reddit_video {
        let fallback_url = value_as_str(rv.get("fallback_url")).map(|u| unescape_html(&u));
        let video_id = fallback_url
            .as_deref()
            .and_then(|u| VREDDIT_ID_RE.captures(u))
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
            .unwrap_or_else(|| post_id.to_owned());

        let mut formats = Vec::new();
        if let Some(fb) = fallback_url {
            formats.push(Format {
                format_id: "fallback".to_owned(),
                url: fb,
                ext: "mp4".to_owned(),
                height: value_as_u32(rv.get("height")),
                width: value_as_u32(rv.get("width")),
                tbr: value_as_f64(rv.get("bitrate_kbps"), 1.0),
                acodec: Some("none".to_owned()),
                vcodec: Some("h264".to_owned()),
                format_note: Some("DASH video, mp4_dash".to_owned()),
                protocol: Some("https".to_owned()),
                ..Default::default()
            });
        }
        let hls_raw = value_as_str(rv.get("hls_url"))
            .map(|u| unescape_html(&u))
            .unwrap_or_else(|| format!("https://v.redd.it/{video_id}/HLSPlaylist.m3u8"));
        let hls_url = update_url_query(&hls_raw, "f", "hd,subsAll");
        formats.push(Format {
            format_id: "hls".to_owned(),
            url: hls_url,
            ext: "mp4".to_owned(),
            protocol: Some("m3u8_native".to_owned()),
            ..Default::default()
        });

        let dash_url = value_as_str(rv.get("dash_url"))
            .map(|u| unescape_html(&u))
            .unwrap_or_else(|| format!("https://v.redd.it/{video_id}/DASHPlaylist.mpd"));
        formats.push(Format {
            format_id: "dash".to_owned(),
            url: dash_url,
            ext: "mp4".to_owned(),
            protocol: Some("http_dash_segments".to_owned()),
            ..Default::default()
        });

        let mut subtitles = IndexMap::new();
        subtitles.insert(
            "en".to_owned(),
            vec![Subtitle {
                url: Some(format!("https://v.redd.it/{video_id}/wh_ben_en.vtt")),
                ext: "vtt".to_owned(),
                ..Default::default()
            }],
        );

        return Ok(InfoDict {
            id: video_id,
            title,
            webpage_url: Some(webpage_url.to_owned()),
            extractor: Some(ie_key.to_owned()),
            extractor_key: Some(ie_key.to_owned()),
            description,
            uploader,
            channel_id,
            duration: value_as_f64(rv.get("duration"), 1.0),
            like_count,
            timestamp,
            upload_date,
            ext: Some("mp4".to_owned()),
            formats,
            subtitles,
            thumbnails,
            extra,
            ..Default::default()
        });
    }

    // Check embedded media_metadata RedditVideo items.
    if let Some(media_meta) = data.get("media_metadata").and_then(Value::as_object) {
        let mut formats = Vec::new();
        let mut embedded_id = None;
        for (key, media) in media_meta {
            if value_as_str(media.get("e")).as_deref() == Some("RedditVideo") {
                embedded_id.get_or_insert_with(|| {
                    value_as_str(media.get("id")).unwrap_or_else(|| key.clone())
                });
                if let Some(hls) = value_as_str(media.get("hlsUrl")) {
                    formats.push(Format {
                        format_id: format!("hls-{key}"),
                        url: unescape_html(&hls),
                        ext: "mp4".to_owned(),
                        protocol: Some("m3u8_native".to_owned()),
                        ..Default::default()
                    });
                }
                if let Some(dash) = value_as_str(media.get("dashUrl")) {
                    formats.push(Format {
                        format_id: format!("dash-{key}"),
                        url: unescape_html(&dash),
                        ext: "mp4".to_owned(),
                        protocol: Some("http_dash_segments".to_owned()),
                        ..Default::default()
                    });
                }
            }
        }
        if !formats.is_empty() {
            return Ok(InfoDict {
                id: embedded_id.unwrap_or_else(|| post_id.to_owned()),
                title,
                webpage_url: Some(webpage_url.to_owned()),
                extractor: Some(ie_key.to_owned()),
                extractor_key: Some(ie_key.to_owned()),
                description,
                uploader,
                channel_id,
                like_count,
                timestamp,
                upload_date,
                ext: Some("mp4".to_owned()),
                formats,
                thumbnails,
                extra,
                ..Default::default()
            });
        }
    }

    Err(ExtractorError::extractor(
        "No Reddit-hosted video found in post JSON",
        true,
    ))
}

fn find_reddit_video(data: &Value) -> Option<&Value> {
    if let Some(rv) = data
        .pointer("/secure_media/reddit_video")
        .or_else(|| data.pointer("/media/reddit_video"))
    {
        return Some(rv);
    }
    if let Some(crossposts) = data.get("crosspost_parent_list").and_then(Value::as_array) {
        for cp in crossposts {
            if let Some(rv) = cp
                .pointer("/secure_media/reddit_video")
                .or_else(|| cp.pointer("/media/reddit_video"))
            {
                return Some(rv);
            }
        }
    }
    None
}

fn push_reddit_thumbnail(src: Option<&Value>, out: &mut Vec<Thumbnail>) {
    let Some(obj) = src.and_then(Value::as_object) else {
        return;
    };
    let Some(raw_url) = value_as_str(obj.get("url")) else {
        return;
    };
    out.push(Thumbnail {
        url: unescape_html(&raw_url),
        width: value_as_u32(obj.get("width")),
        height: value_as_u32(obj.get("height")),
        ..Default::default()
    });
}
