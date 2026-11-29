//! Tumblr extractor (`TumblrIe`) matching `yt_dlp/extractor/tumblr.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Thumbnail,
};

use crate::common::{
    determine_ext, extract_html_title, html_search_meta, timestamp_to_upload_date, unescape_html,
    value_as_f64, value_as_i64, value_as_str, value_as_u32, value_as_u64,
};

static TUMBLR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?P<blog_name_1>[^/?#&]+)\.tumblr\.com/(?:post|video|(?P<blog_name_2>[a-zA-Z\d-]+))/(?P<id>\d+)(?:$|[/?#])",
    )
    .expect("valid Tumblr URL regex")
});

static CRT_OPTIONS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"data-crt-options=(?:'([^']*)'|"([^"]*)")"#).expect("valid data-crt-options regex")
});

static SOURCE_SRC_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"<source[^>]+src=(?:"([^"]+)"|'([^']+)')"#).expect("valid source src regex")
});

static HEIGHT_IN_URL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"_(\d+)\.\w+$").expect("valid height in url regex"));

/// Tumblr post/video extractor (`Tumblr`).
#[derive(Debug, Default, Clone, Copy)]
pub struct TumblrIe;

impl TumblrIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_blog_and_id(url: &str) -> Option<(String, String)> {
        let caps = TUMBLR_RE.captures(url)?;
        let blog = caps
            .name("blog_name_2")
            .or_else(|| caps.name("blog_name_1"))?
            .as_str()
            .to_owned();
        let id = caps.name("id")?.as_str().to_owned();
        Some((blog, id))
    }
}

impl InfoExtractor for TumblrIe {
    fn ie_key(&self) -> &'static str {
        "Tumblr"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_blog_and_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (blog, post_id) = Self::extract_blog_and_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        if let Some(json_raw) = ctx.player_response_json.as_deref()
            && let Ok(json) = serde_json::from_str::<Value>(json_raw)
        {
            return parse_tumblr_api_json(&json, &blog, &post_id, url, self.ie_key());
        }
        let raw = ctx.webpage.as_deref().ok_or_else(|| {
            ExtractorError::extractor("No webpage or JSON provided for Tumblr", true)
        })?;
        if let Ok(json) = serde_json::from_str::<Value>(raw) {
            return parse_tumblr_api_json(&json, &blog, &post_id, url, self.ie_key());
        }
        parse_tumblr_html(raw, &blog, &post_id, url, self.ie_key())
    }
}

/// Parse Tumblr API v2 permalink JSON response into an `InfoDict`.
pub fn parse_tumblr_api_json(
    root: &Value,
    blog: &str,
    post_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let post = root
        .pointer("/response/timeline/elements/0")
        .unwrap_or(root);

    let title = value_as_str(post.get("summary")).unwrap_or_else(|| blog.to_owned());
    let uploader_id = value_as_str(post.get("reblogged_root_name"))
        .or_else(|| value_as_str(post.get("blog_name")));
    let uploader_url = uploader_id
        .as_deref()
        .map(|u| format!("https://{u}.tumblr.com/"));

    let timestamp = value_as_i64(post.pointer("/trail/0/post/timestamp"))
        .or_else(|| value_as_i64(post.get("timestamp")));
    let upload_date = timestamp.and_then(timestamp_to_upload_date);
    let like_count = value_as_u64(post.get("like_count"));

    let mut tags = Vec::new();
    if let Some(arr) = post.get("tags").and_then(Value::as_array) {
        for t in arr {
            if let Some(s) = value_as_str(Some(t)) {
                tags.push(s);
            }
        }
    }

    let content_blocks = post
        .pointer("/trail/0/content")
        .or_else(|| post.get("content"))
        .and_then(Value::as_array);

    let mut desc_parts = Vec::new();
    let mut formats = Vec::new();
    let mut thumbnails = Vec::new();

    if let Some(blocks) = content_blocks {
        for block in blocks {
            match value_as_str(block.get("type")).as_deref() {
                Some("text") => {
                    if let Some(t) = value_as_str(block.get("text")) {
                        desc_parts.push(t);
                    }
                }
                Some("video") | Some("audio") => {
                    let media = block.get("media").unwrap_or(block);
                    if let Some(media_url) =
                        value_as_str(media.get("url")).or_else(|| value_as_str(block.get("url")))
                    {
                        let ext = determine_ext(&media_url, "mp4");
                        formats.push(Format {
                            format_id: "tumblr".to_owned(),
                            url: media_url,
                            ext,
                            width: value_as_u32(media.get("width")),
                            height: value_as_u32(media.get("height")),
                            protocol: Some("https".to_owned()),
                            ..Default::default()
                        });
                    }
                    if let Some(poster) = value_as_str(block.pointer("/poster/0/url")) {
                        thumbnails.push(Thumbnail {
                            url: poster,
                            ..Default::default()
                        });
                    }
                }
                _ => {}
            }
        }
    }

    if formats.is_empty() {
        return Err(ExtractorError::extractor(
            "No video could be found in this Tumblr post",
            true,
        ));
    }

    let description = if desc_parts.is_empty() {
        None
    } else {
        Some(desc_parts.join("\n\n"))
    };

    let mut extra = IndexMap::new();
    if let Some(reblogs) = value_as_u64(post.get("reblog_count")) {
        extra.insert("repost_count".to_owned(), Value::from(reblogs));
    }
    if let Some(nsfw) = post.get("is_nsfw").and_then(Value::as_bool) {
        extra.insert(
            "age_limit".to_owned(),
            Value::from(if nsfw { 18 } else { 0 }),
        );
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
        uploader_id,
        uploader_url,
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

/// Parse Tumblr HTML (post page or video iframe HTML) into an `InfoDict`.
pub fn parse_tumblr_html(
    html: &str,
    blog: &str,
    post_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let mut formats = Vec::new();
    let mut duration = None;

    if let Some(caps) = CRT_OPTIONS_RE.captures(html)
        && let Some(raw_opts) = caps.get(1).or_else(|| caps.get(2))
        && let Ok(opts) = serde_json::from_str::<Value>(&unescape_html(raw_opts.as_str()))
    {
        duration = value_as_f64(opts.get("duration"), 1.0);
        if let Some(sd_caps) = SOURCE_SRC_RE.captures(html)
            && let Some(sd_match) = sd_caps.get(1).or_else(|| sd_caps.get(2))
        {
            let sd_url = unescape_html(sd_match.as_str());
            let height = HEIGHT_IN_URL_RE
                .captures(&sd_url)
                .and_then(|c| c[1].parse::<u32>().ok());
            formats.push(Format {
                format_id: "sd".to_owned(),
                url: sd_url.clone(),
                ext: determine_ext(&sd_url, "mp4"),
                height,
                quality: Some(0.0),
                protocol: Some("https".to_owned()),
                ..Default::default()
            });
        }
        if let Some(hd_url) = value_as_str(opts.get("hdUrl")) {
            let height = HEIGHT_IN_URL_RE
                .captures(&hd_url)
                .and_then(|c| c[1].parse::<u32>().ok());
            formats.push(Format {
                format_id: "hd".to_owned(),
                url: hd_url.clone(),
                ext: determine_ext(&hd_url, "mp4"),
                height,
                quality: Some(1.0),
                protocol: Some("https".to_owned()),
                ..Default::default()
            });
        }
    }

    if formats.is_empty()
        && let Some(og_video) =
            html_search_meta(html, &["og:video:secure_url", "og:video:url", "og:video"])
    {
        let width = html_search_meta(html, &["og:video:width"]).and_then(|s| s.parse().ok());
        let height = html_search_meta(html, &["og:video:height"]).and_then(|s| s.parse().ok());
        formats.push(Format {
            format_id: "og".to_owned(),
            url: og_video.clone(),
            ext: determine_ext(&og_video, "mp4"),
            width,
            height,
            protocol: Some("https".to_owned()),
            ..Default::default()
        });
    }

    if formats.is_empty() {
        return Err(ExtractorError::extractor(
            "No video could be found in this Tumblr post",
            true,
        ));
    }

    let title = extract_html_title(html)
        .map(|t| t.strip_suffix(" | Tumblr").unwrap_or(&t).to_owned())
        .unwrap_or_else(|| blog.to_owned());
    let description = html_search_meta(html, &["og:description", "description"]);

    let mut thumbnails = Vec::new();
    if let Some(thumb) = html_search_meta(html, &["og:image", "twitter:image"]) {
        thumbnails.push(Thumbnail {
            url: thumb,
            ..Default::default()
        });
    }

    let primary_url = formats.last().map(|f| f.url.clone());
    let primary_ext = formats.last().map(|f| f.ext.clone());

    Ok(InfoDict {
        id: post_id.to_owned(),
        title,
        url: primary_url,
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        description,
        duration,
        ext: primary_ext,
        formats,
        thumbnails,
        ..Default::default()
    })
}
