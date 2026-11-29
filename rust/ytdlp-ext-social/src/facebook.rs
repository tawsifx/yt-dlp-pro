//! Facebook extractors (`FacebookIe`, `FacebookPluginsVideoIe`, `FacebookReelIe`)
//! matching `yt_dlp/extractor/facebook.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::common::{
    determine_ext, extract_context_json, extract_og_info, html_search_meta,
    timestamp_to_upload_date, unescape_html, url_decode, value_as_f64, value_as_i64, value_as_str,
    value_as_u64,
};

static FACEBOOK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)^(?:
            https?://(?:[\w-]+\.)?(?:facebook\.com|facebookwkhpilnemxj7asaniu7vnjjbiltxjqhye3mhbshg7kx5tfyd\.onion)/
            (?:[^\#]*?\#!/)?
            (?:
                (?:permalink\.php|video/video\.php|photo\.php|video\.php|video/embed|story\.php|watch(?:/live)?/?)\?(?:.*?)(?:v|video_id|story_fbid)=|
                [^/]+/videos/(?:[^/]+/)?|
                [^/]+/posts/|
                events/(?:[^/]+/)?|
                groups/[^/]+/(?:permalink|posts)/(?:[\da-f]+/)?|
                watchparty/
            )|
            facebook:
        )(?P<id>pfbid[A-Za-z0-9]+|\d+)",
    )
    .expect("valid Facebook URL regex")
});

static FACEBOOK_PLUGINS_VIDEO_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:[\w-]+\.)?facebook\.com/plugins/video\.php\?.*?\bhref=(?P<id>https.+)",
    )
    .expect("valid FacebookPluginsVideo URL regex")
});

static FACEBOOK_REEL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:[\w-]+\.)?facebook\.com/reel/(?P<id>\d+)")
        .expect("valid FacebookReel URL regex")
});

static DATA_SJS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)data-sjs>(\{.*?ScheduledServerJS.*?\})</script>")
        .expect("valid data-sjs regex")
});

/// Main Facebook video extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct FacebookIe;

impl FacebookIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        FACEBOOK_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for FacebookIe {
    fn ie_key(&self) -> &'static str {
        "Facebook"
    }

    fn suitable(&self, url: &str) -> bool {
        FACEBOOK_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        extract_facebook_common(&video_id, url, ctx, self.ie_key())
    }
}

/// Facebook embedded video plugin (`plugins/video.php?href=...`) extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct FacebookPluginsVideoIe;

impl FacebookPluginsVideoIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_target_url(url: &str) -> Option<String> {
        let raw = FACEBOOK_PLUGINS_VIDEO_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str())?;
        let trimmed = raw.split('&').next().unwrap_or(raw);
        Some(url_decode(trimmed))
    }
}

impl InfoExtractor for FacebookPluginsVideoIe {
    fn ie_key(&self) -> &'static str {
        "FacebookPluginsVideo"
    }

    fn suitable(&self, url: &str) -> bool {
        FACEBOOK_PLUGINS_VIDEO_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let target = Self::extract_target_url(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let video_id = FacebookIe::extract_id(&target).unwrap_or_else(|| target.clone());
        let mut info = extract_facebook_common(&video_id, &target, ctx, self.ie_key())?;
        info.extra
            .insert("target_url".to_owned(), Value::String(target));
        Ok(info)
    }
}

/// Facebook Reel (`facebook.com/reel/<id>`) extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct FacebookReelIe;

impl FacebookReelIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        FACEBOOK_REEL_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for FacebookReelIe {
    fn ie_key(&self) -> &'static str {
        "FacebookReel"
    }

    fn suitable(&self, url: &str) -> bool {
        FACEBOOK_REEL_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        extract_facebook_common(&video_id, url, ctx, self.ie_key())
    }
}

fn extract_facebook_common(
    video_id: &str,
    url: &str,
    ctx: &ExtractionContext,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    if let Ok(json) = extract_context_json(ctx) {
        return parse_facebook_json(&json, video_id, url, ie_key);
    }

    if let Some(html) = ctx.webpage.as_deref() {
        for caps in DATA_SJS_RE.captures_iter(html) {
            if let Ok(json) = serde_json::from_str::<Value>(&caps[1])
                && let Ok(mut info) = parse_facebook_json(&json, video_id, url, ie_key)
            {
                if info.uploader.is_none()
                    && let Some(og_title) = html_search_meta(html, &["og:title"])
                {
                    info.uploader = Some(og_title);
                }
                return Ok(info);
            }
        }
        if let Some(og) = extract_og_info(
            html,
            video_id,
            url,
            ie_key,
            &format!("Facebook video #{video_id}"),
        ) {
            return Ok(og);
        }
    }

    Err(ExtractorError::extractor(
        "Unable to extract Facebook video without GraphQL JSON or webpage metadata",
        true,
    ))
}

/// Parse Facebook GraphQL / `ScheduledServerJS` JSON containing a `Video` node.
pub fn parse_facebook_json(
    root: &Value,
    fallback_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let video = find_video_node(root).ok_or_else(|| {
        ExtractorError::extractor("No Facebook Video node found in JSON payload", true)
    })?;

    let v_id = value_as_str(video.get("id")).unwrap_or_else(|| fallback_id.to_owned());
    let mut formats = Vec::new();

    // Legacy / direct progressive fields
    for (key, fmt_id, quality) in [
        ("playable_url_quality_hd", "hd", -1.0_f64),
        ("playable_url", "sd", -2.0_f64),
        ("browser_native_hd_url", "hd", -1.0_f64),
        ("browser_native_sd_url", "sd", -2.0_f64),
        ("playable_url_dash", "dash", 0.0_f64),
    ] {
        if let Some(u) = value_as_str(video.get(key)) {
            let ext = determine_ext(&u, "mp4");
            let protocol = if ext == "mpd" {
                "http_dash_segments"
            } else {
                "https"
            };
            if !formats.iter().any(|f: &Format| f.url == u) {
                formats.push(Format {
                    format_id: fmt_id.to_owned(),
                    url: unescape_html(&u),
                    ext,
                    quality: Some(quality),
                    protocol: Some(protocol.to_owned()),
                    ..Default::default()
                });
            }
        }
    }

    // Newer videoDeliveryResponseFragment format structure
    if let Some(delivery) =
        video.pointer("/videoDeliveryResponseFragment/videoDeliveryResponseResult")
    {
        if let Some(prog_urls) = delivery.get("progressive_urls").and_then(Value::as_array) {
            for prog in prog_urls {
                if let Some(u) = value_as_str(prog.get("progressive_url")) {
                    let quality_label = value_as_str(prog.pointer("/metadata/quality"))
                        .map(|s| s.to_ascii_lowercase())
                        .unwrap_or_else(|| "sd".to_owned());
                    let quality = if quality_label == "hd" { -1.0 } else { -2.0 };
                    formats.push(Format {
                        format_id: quality_label,
                        url: unescape_html(&u),
                        ext: "mp4".to_owned(),
                        quality: Some(quality),
                        protocol: Some("https".to_owned()),
                        ..Default::default()
                    });
                }
            }
        }
        if let Some(hls_urls) = delivery.get("hls_playlist_urls").and_then(Value::as_array) {
            for (idx, hls) in hls_urls.iter().enumerate() {
                if let Some(u) = value_as_str(hls.get("hls_playlist_url")) {
                    formats.push(Format {
                        format_id: format!("hls-{idx}"),
                        url: unescape_html(&u),
                        ext: "mp4".to_owned(),
                        protocol: Some("m3u8_native".to_owned()),
                        ..Default::default()
                    });
                }
            }
        }
        if let Some(mpd_urls) = delivery.get("dash_manifest_urls").and_then(Value::as_array) {
            for (idx, mpd) in mpd_urls.iter().enumerate() {
                if let Some(u) = value_as_str(mpd.get("manifest_url")) {
                    formats.push(Format {
                        format_id: format!("dash-{idx}"),
                        url: unescape_html(&u),
                        ext: "mp4".to_owned(),
                        protocol: Some("http_dash_segments".to_owned()),
                        ..Default::default()
                    });
                }
            }
        }
    }

    if formats.is_empty() {
        return Err(ExtractorError::extractor(
            "No playable formats found in Facebook Video node",
            true,
        ));
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    let mut automatic_captions: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    let is_broadcast = video
        .get("is_video_broadcast")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if let Some(locales) = video
        .get("video_available_captions_locales")
        .and_then(Value::as_array)
    {
        for cap in locales {
            if let Some(cap_url) = value_as_str(cap.get("captions_url")) {
                let locale = value_as_str(cap.get("locale")).unwrap_or_else(|| "en_US".to_owned());
                let lang =
                    value_as_str(cap.get("localized_language")).unwrap_or_else(|| "und".to_owned());
                let name = value_as_str(cap.get("localized_country"))
                    .map(|c| format!("{lang} ({c})"))
                    .unwrap_or(lang);
                let sub = Subtitle {
                    url: Some(cap_url),
                    ext: "srt".to_owned(),
                    name: Some(name),
                    ..Default::default()
                };
                if cap.get("localized_creation_method").is_some() || is_broadcast {
                    automatic_captions.entry(locale).or_default().push(sub);
                } else {
                    subtitles.entry(locale).or_default().push(sub);
                }
            }
        }
    }

    let mut thumbnails = Vec::new();
    if let Some(thumb_url) = value_as_str(
        video
            .pointer("/thumbnailImage/uri")
            .or_else(|| video.pointer("/preferred_thumbnail/image/uri")),
    ) {
        thumbnails.push(Thumbnail {
            url: thumb_url,
            ..Default::default()
        });
    }

    let description = value_as_str(video.pointer("/savable_description/text"));
    let title = value_as_str(video.get("name"))
        .or_else(|| description.clone())
        .unwrap_or_else(|| format!("Facebook video #{v_id}"));
    let uploader = value_as_str(video.pointer("/owner/name"));
    let uploader_id = value_as_str(video.pointer("/owner/id"));
    let timestamp = value_as_i64(
        video
            .get("publish_time")
            .or_else(|| video.get("creation_time")),
    );
    let duration = value_as_f64(video.get("playable_duration_in_ms"), 1000.0)
        .or_else(|| value_as_f64(video.get("length_in_second"), 1.0));
    let view_count = value_as_u64(
        video
            .get("play_count")
            .or_else(|| video.get("video_view_count")),
    );

    Ok(InfoDict {
        id: v_id,
        title,
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        description: if value_as_str(video.get("name")).is_some() {
            description
        } else {
            None
        },
        uploader,
        uploader_id,
        duration,
        view_count,
        timestamp,
        upload_date: timestamp.and_then(timestamp_to_upload_date),
        ext: Some("mp4".to_owned()),
        formats,
        subtitles,
        automatic_captions,
        thumbnails,
        ..Default::default()
    })
}

/// Recursively locate a Facebook `Video` object or playable video dictionary in JSON.
fn find_video_node(val: &Value) -> Option<&Value> {
    match val {
        Value::Object(map) => {
            if map.get("__typename").and_then(Value::as_str) == Some("Video")
                || map.contains_key("playable_url")
                || map.contains_key("browser_native_sd_url")
                || map.contains_key("browser_native_hd_url")
                || map.contains_key("videoDeliveryResponseFragment")
            {
                return Some(val);
            }
            for child in map.values() {
                if let Some(found) = find_video_node(child) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => arr.iter().find_map(find_video_node),
        _ => None,
    }
}
