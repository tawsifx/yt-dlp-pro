//! Imgur extractors (`ImgurIe`, `ImgurGalleryIe`, `ImgurAlbumIe`)
//! matching `yt_dlp/extractor/imgur.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Thumbnail,
};

use crate::common::{
    determine_ext, extract_context_json, html_search_meta, make_playlist_info, mimetype_to_ext,
    parse_iso8601_timestamp, proto_relative_url, timestamp_to_upload_date, value_as_f64,
    value_as_str, value_as_u32, value_as_u64,
};

static IMGUR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:i\.)?imgur\.com/(?:[^/?#]+-)?(?P<id>[a-zA-Z0-9]+)(?:\.\w+)?(?:[?#]|$)",
    )
    .expect("valid Imgur URL regex")
});

static IMGUR_GALLERY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:i\.)?imgur\.com/(?:gallery|(?:t(?:opic)?|r)/[^/?#]+)/(?:[^/?#]+-)?(?P<id>[a-zA-Z0-9]+)",
    )
    .expect("valid ImgurGallery URL regex")
});

static IMGUR_ALBUM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:i\.)?imgur\.com/a/(?:[^/?#]+-)?(?P<id>[a-zA-Z0-9]+)")
        .expect("valid ImgurAlbum URL regex")
});

static VIDEO_ELEMENTS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)<div\s+class="video-elements">(.*?)</div>"#)
        .expect("valid video-elements regex")
});

static SOURCE_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"<source\s+src="([^"]+)"\s+type="([^"]+)""#).expect("valid source tag regex")
});

/// Imgur single video/GIFV extractor (`Imgur`).
#[derive(Debug, Default, Clone, Copy)]
pub struct ImgurIe;

impl ImgurIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        if ImgurGalleryIe::new().suitable(url) || ImgurAlbumIe::new().suitable(url) {
            return None;
        }
        // Also exclude bare prefixes like /a/, /gallery/, /t/, /topic/, /r/.
        let after_host = url.split("imgur.com/").nth(1)?;
        for prefix in ["a/", "gallery/", "t/", "topic/", "r/"] {
            if after_host.starts_with(prefix) {
                return None;
            }
        }
        IMGUR_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for ImgurIe {
    fn ie_key(&self) -> &'static str {
        "Imgur"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        if let Ok(json) = extract_context_json(ctx) {
            return parse_imgur_media_json(&json, &video_id, url, self.ie_key());
        }
        if let Some(html) = ctx.webpage.as_deref() {
            return parse_imgur_gifv_html(html, &video_id, url, self.ie_key());
        }
        Err(ExtractorError::extractor(
            "No JSON or webpage provided for Imgur",
            true,
        ))
    }
}

/// Imgur gallery extractor (`ImgurGallery`).
#[derive(Debug, Default, Clone, Copy)]
pub struct ImgurGalleryIe;

impl ImgurGalleryIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        IMGUR_GALLERY_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for ImgurGalleryIe {
    fn ie_key(&self) -> &'static str {
        "ImgurGallery"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let gallery_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;
        parse_imgur_gallery_json(&json, &gallery_id, url, self.ie_key(), true)
    }
}

/// Imgur album extractor (`ImgurAlbum`).
#[derive(Debug, Default, Clone, Copy)]
pub struct ImgurAlbumIe;

impl ImgurAlbumIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        IMGUR_ALBUM_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for ImgurAlbumIe {
    fn ie_key(&self) -> &'static str {
        "ImgurAlbum"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let album_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;
        parse_imgur_gallery_json(&json, &album_id, url, self.ie_key(), false)
    }
}

/// Parse Imgur API `/3/media/{id}` JSON into an `InfoDict`.
pub fn parse_imgur_media_json(
    root: &Value,
    video_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let data = root.get("data").unwrap_or(root);
    let media = data.pointer("/media/0").unwrap_or(data);
    let media_type = value_as_str(media.get("type")).unwrap_or_default();
    let is_animated = media
        .pointer("/metadata/is_animated")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    if media_type != "video" && !is_animated {
        return Err(ExtractorError::extractor(
            format!("{video_id} is not a video or animated image"),
            true,
        ));
    }

    let media_url = value_as_str(media.get("url"))
        .ok_or_else(|| ExtractorError::extractor("Missing media URL in Imgur JSON", true))?;
    let ext = value_as_str(media.get("ext"))
        .or_else(|| mimetype_to_ext(value_as_str(media.get("mime_type")).as_deref()))
        .unwrap_or_else(|| determine_ext(&media_url, "mp4"));
    let has_sound = media
        .pointer("/metadata/has_sound")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let format = Format {
        format_id: ext.clone(),
        url: media_url.clone(),
        ext: ext.clone(),
        width: value_as_u32(media.get("width")),
        height: value_as_u32(media.get("height")),
        filesize: value_as_u64(media.get("size")),
        acodec: if media_type == "image" || !has_sound {
            Some("none".to_owned())
        } else {
            None
        },
        preference: if media_type == "image" {
            Some(-10)
        } else {
            None
        },
        protocol: Some("https".to_owned()),
        ..Default::default()
    };

    let title = value_as_str(media.pointer("/metadata/title"))
        .or_else(|| value_as_str(data.get("title")))
        .unwrap_or_else(|| format!("Imgur {video_id}"));
    let description = value_as_str(media.pointer("/metadata/description"))
        .or_else(|| value_as_str(data.get("description")));
    let duration = value_as_f64(media.pointer("/metadata/duration"), 1.0);
    let timestamp = value_as_str(media.pointer("/metadata/updated_at"))
        .or_else(|| value_as_str(media.pointer("/metadata/created_at")))
        .or_else(|| value_as_str(data.get("updated_at")))
        .or_else(|| value_as_str(data.get("created_at")))
        .and_then(|s| parse_iso8601_timestamp(&s));
    let upload_date = timestamp.and_then(timestamp_to_upload_date);

    let uploader = value_as_str(data.pointer("/account/username"));
    let uploader_id = value_as_str(data.get("account_id"));
    let uploader_url = value_as_str(data.pointer("/account/avatar_url"));
    let like_count = value_as_u64(data.get("upvote_count"));

    let mut extra = IndexMap::new();
    if let Some(downs) = value_as_u64(data.get("downvote_count")) {
        extra.insert("dislike_count".to_owned(), Value::from(downs));
    }
    if let Some(comments) = value_as_u64(data.get("comment_count")) {
        extra.insert("comment_count".to_owned(), Value::from(comments));
    }
    if data
        .get("is_mature")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        extra.insert("age_limit".to_owned(), Value::from(18));
    }

    let mut http_headers = IndexMap::new();
    http_headers.insert("Accept".to_owned(), "*/*".to_owned());

    Ok(InfoDict {
        id: video_id.to_owned(),
        title,
        url: Some(media_url),
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        description,
        uploader,
        uploader_id,
        uploader_url,
        duration,
        like_count,
        upload_date,
        timestamp,
        ext: Some(ext),
        formats: vec![format],
        http_headers,
        extra,
        ..Default::default()
    })
}

/// Parse Imgur `.gifv` webpage HTML into an `InfoDict`.
pub fn parse_imgur_gifv_html(
    html: &str,
    video_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let mut formats = Vec::new();
    let width = html_search_meta(html, &["og:video:width", "twitter:width"])
        .and_then(|s| s.parse::<u32>().ok());
    let height = html_search_meta(html, &["og:video:height", "twitter:height"])
        .and_then(|s| s.parse::<u32>().ok());

    if let Some(ve) = VIDEO_ELEMENTS_RE.captures(html) {
        for caps in SOURCE_TAG_RE.captures_iter(&ve[1]) {
            let src = proto_relative_url(&caps[1]);
            let mime = &caps[2];
            let ext = mimetype_to_ext(Some(mime)).unwrap_or_else(|| determine_ext(&src, "mp4"));
            let format_id = mime.split('/').nth(1).unwrap_or(&ext).to_owned();
            formats.push(Format {
                format_id,
                url: src,
                ext,
                width,
                height,
                protocol: Some("https".to_owned()),
                ..Default::default()
            });
        }
    }

    if formats.is_empty()
        && let Some(stream) = html_search_meta(html, &["twitter:player:stream", "og:video"])
    {
        let url = proto_relative_url(&stream);
        let ext = determine_ext(&url, "mp4");
        formats.push(Format {
            format_id: "twitter".to_owned(),
            url,
            ext,
            width,
            height,
            protocol: Some("https".to_owned()),
            ..Default::default()
        });
    }

    if formats.is_empty() {
        return Err(ExtractorError::extractor(
            format!("No sources found for video {video_id}"),
            true,
        ));
    }

    let title = html_search_meta(html, &["og:title", "twitter:title"])
        .unwrap_or_else(|| format!("Imgur {video_id}"));
    let description = html_search_meta(html, &["og:description", "twitter:description"]);
    let mut thumbnails = Vec::new();
    if let Some(thumb) = html_search_meta(html, &["thumbnailUrl", "twitter:image", "og:image"]) {
        thumbnails.push(Thumbnail {
            url: proto_relative_url(&thumb),
            ..Default::default()
        });
    }

    let primary_url = formats.first().map(|f| f.url.clone());
    let primary_ext = formats.first().map(|f| f.ext.clone());

    Ok(InfoDict {
        id: video_id.to_owned(),
        title,
        url: primary_url,
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        description,
        ext: primary_ext,
        formats,
        thumbnails,
        ..Default::default()
    })
}

/// Parse Imgur gallery/album JSON into a playlist (or single-video) `InfoDict`.
pub fn parse_imgur_gallery_json(
    root: &Value,
    gallery_id: &str,
    webpage_url: &str,
    ie_key: &str,
    is_gallery: bool,
) -> Result<InfoDict, ExtractorError> {
    let data = root.get("data").unwrap_or(root);
    let title = value_as_str(data.get("title"))
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("Imgur {gallery_id}"));
    let description = value_as_str(data.get("description"));

    let mut entries = Vec::new();
    if let Some(media_arr) = data.get("media").and_then(Value::as_array) {
        for item in media_arr {
            let is_video = value_as_str(item.get("type")).as_deref() == Some("video");
            let is_anim = item
                .pointer("/metadata/is_animated")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if (is_video || is_anim)
                && let Some(id) = value_as_str(item.get("id"))
            {
                entries.push(json!({
                    "_type": "url",
                    "id": id,
                    "url": format!("https://imgur.com/{id}"),
                    "ie_key": "Imgur",
                }));
            }
        }
    }

    if is_gallery
        && entries.len() == 1
        && let Some(media_arr) = data.get("media").and_then(Value::as_array)
    {
        for item in media_arr {
            let is_video = value_as_str(item.get("type")).as_deref() == Some("video");
            let is_anim = item
                .pointer("/metadata/is_animated")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if is_video || is_anim {
                let mut info = parse_imgur_media_json(
                    item,
                    &value_as_str(item.get("id")).unwrap_or_else(|| gallery_id.to_owned()),
                    webpage_url,
                    ie_key,
                )?;
                info.title = title;
                if description.is_some() {
                    info.description = description;
                }
                return Ok(info);
            }
        }
    }

    let mut playlist = make_playlist_info(
        gallery_id,
        title,
        Some(webpage_url.to_owned()),
        ie_key,
        entries,
    );
    playlist.description = description;
    Ok(playlist)
}
