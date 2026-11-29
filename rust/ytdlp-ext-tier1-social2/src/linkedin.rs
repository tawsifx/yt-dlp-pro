//! LinkedIn extractors (`LinkedInIe`, `LinkedInLearningIe`, `LinkedInLearningCourseIe`, `LinkedInEventsIe`)
//! matching `yt_dlp/extractor/linkedin.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::common::{
    determine_ext, extract_attributes, extract_context_json, extract_html_title, html_search_meta,
    make_playlist_info, mimetype_to_ext, timestamp_to_upload_date, value_as_f64, value_as_i64,
    value_as_str, value_as_u32,
};

static LINKEDIN_POST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?linkedin\.com/posts/[^/?#]+-(?P<id>\d+)-\w{4}/?(?:[?#]|$)")
        .expect("valid LinkedIn post URL regex")
});

static LINKEDIN_ACTIVITY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?linkedin\.com/feed/update/urn:li:activity:(?P<id>\d+)")
        .expect("valid LinkedIn activity URL regex")
});

static LINKEDIN_LEARNING_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?linkedin\.com/learning/(?P<course_slug>[^/]+)/(?P<id>[^/?#]+)")
        .expect("valid LinkedInLearning URL regex")
});

static LINKEDIN_COURSE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?linkedin\.com/learning/(?P<id>[^/?#]+)")
        .expect("valid LinkedInLearningCourse URL regex")
});

static LINKEDIN_EVENTS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?linkedin\.com/events/(?P<id>[\w-]+)")
        .expect("valid LinkedInEvents URL regex")
});

static VIDEO_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<video\b[^>]+>").expect("valid video tag regex"));

static REACTIONS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"\bdata-num-reactions="(\d+)""#).expect("valid reactions regex"));

static JSON_LD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<script\b[^>]*type=["']application/ld\+json["'][^>]*>(.*?)</script>"#)
        .expect("valid json-ld regex")
});

/// LinkedIn feed post video extractor (`LinkedIn`).
#[derive(Debug, Default, Clone, Copy)]
pub struct LinkedInIe;

impl LinkedInIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        LINKEDIN_POST_RE
            .captures(url)
            .or_else(|| LINKEDIN_ACTIVITY_RE.captures(url))
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for LinkedInIe {
    fn ie_key(&self) -> &'static str {
        "LinkedIn"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let html = ctx
            .webpage
            .as_deref()
            .ok_or_else(|| ExtractorError::extractor("No webpage provided for LinkedIn", true))?;
        parse_linkedin_post_html(html, &video_id, url, self.ie_key())
    }
}

/// LinkedIn Learning single video extractor (`LinkedInLearning`).
#[derive(Debug, Default, Clone, Copy)]
pub struct LinkedInLearningIe;

impl LinkedInLearningIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_course_and_video(url: &str) -> Option<(String, String)> {
        let caps = LINKEDIN_LEARNING_RE.captures(url)?;
        Some((
            caps.name("course_slug")?.as_str().to_owned(),
            caps.name("id")?.as_str().to_owned(),
        ))
    }
}

impl InfoExtractor for LinkedInLearningIe {
    fn ie_key(&self) -> &'static str {
        "LinkedInLearning"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_course_and_video(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (_course_slug, video_slug) = Self::extract_course_and_video(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;
        parse_linkedin_learning_json(&json, &video_slug, url, self.ie_key())
    }
}

/// LinkedIn Learning course playlist extractor (`LinkedInLearningCourse`).
#[derive(Debug, Default, Clone, Copy)]
pub struct LinkedInLearningCourseIe;

impl LinkedInLearningCourseIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        if LinkedInLearningIe::new().suitable(url) {
            return None;
        }
        LINKEDIN_COURSE_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for LinkedInLearningCourseIe {
    fn ie_key(&self) -> &'static str {
        "LinkedInLearningCourse"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let course_slug =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;
        parse_linkedin_course_json(&json, &course_slug, url, self.ie_key())
    }
}

/// LinkedIn Events video extractor (`LinkedInEvents`).
#[derive(Debug, Default, Clone, Copy)]
pub struct LinkedInEventsIe;

impl LinkedInEventsIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        LINKEDIN_EVENTS_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for LinkedInEventsIe {
    fn ie_key(&self) -> &'static str {
        "LinkedInEvents"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let event_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;
        parse_linkedin_event_json(&json, &event_id, url, self.ie_key())
    }
}

/// Parse LinkedIn feed post HTML into an `InfoDict`.
pub fn parse_linkedin_post_html(
    html: &str,
    video_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let video_tag = VIDEO_TAG_RE.find(html).map(|m| m.as_str()).ok_or_else(|| {
        ExtractorError::extractor("No <video> element found in LinkedIn post", true)
    })?;
    let attrs = extract_attributes(video_tag);
    let sources_raw = attrs
        .get("data-sources")
        .ok_or_else(|| ExtractorError::MissingField("data-sources".to_owned()))?;
    let sources: Vec<Value> = serde_json::from_str(sources_raw)
        .map_err(|e| ExtractorError::parse("LinkedIn data-sources", e.to_string()))?;

    let mut formats = Vec::new();
    for (idx, src_obj) in sources.iter().enumerate() {
        if let Some(src_url) = value_as_str(src_obj.get("src")) {
            let ext = mimetype_to_ext(value_as_str(src_obj.get("type")).as_deref())
                .unwrap_or_else(|| determine_ext(&src_url, "mp4"));
            let tbr = value_as_f64(src_obj.get("data-bitrate"), 1000.0);
            formats.push(Format {
                format_id: format!("http-{idx}"),
                url: src_url,
                ext,
                tbr,
                protocol: Some("https".to_owned()),
                ..Default::default()
            });
        }
    }

    if formats.is_empty() {
        return Err(ExtractorError::extractor(
            "No video sources found in LinkedIn post",
            true,
        ));
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(captions_url) = attrs.get("data-captions-url").filter(|u| !u.is_empty()) {
        subtitles.insert(
            "en".to_owned(),
            vec![Subtitle {
                url: Some(captions_url.clone()),
                ext: "vtt".to_owned(),
                ..Default::default()
            }],
        );
    }

    let title = html_search_meta(html, &["og:title"])
        .or_else(|| extract_html_title(html))
        .unwrap_or_else(|| format!("LinkedIn post {video_id}"));
    let description = html_search_meta(html, &["og:description", "description"]);
    let like_count = REACTIONS_RE
        .captures(html)
        .and_then(|c| c[1].parse::<u64>().ok());

    let mut uploader = None;
    for caps in JSON_LD_RE.captures_iter(html) {
        if let Ok(ld) = serde_json::from_str::<Value>(caps[1].trim())
            && value_as_str(ld.get("@type")).as_deref() == Some("SocialMediaPosting")
        {
            uploader = value_as_str(ld.pointer("/author/name"));
            if uploader.is_some() {
                break;
            }
        }
    }

    let mut thumbnails = Vec::new();
    if let Some(thumb) = html_search_meta(html, &["og:image"]) {
        thumbnails.push(Thumbnail {
            url: thumb,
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
        uploader,
        like_count,
        ext: primary_ext,
        formats,
        subtitles,
        thumbnails,
        ..Default::default()
    })
}

/// Parse LinkedIn Learning `selectedVideo` JSON into an `InfoDict`.
pub fn parse_linkedin_learning_json(
    root: &Value,
    video_slug: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let video = root.get("selectedVideo").unwrap_or(root);
    let id = value_as_str(video.get("urn"))
        .and_then(|u| u.rsplit(':').next().map(str::to_owned))
        .or_else(|| value_as_str(video.get("id")))
        .unwrap_or_else(|| video_slug.to_owned());
    let title = value_as_str(video.get("title"))
        .unwrap_or_else(|| format!("LinkedIn Learning {video_slug}"));

    let mut formats = Vec::new();
    if let Some(prog_url) = value_as_str(video.pointer("/url/progressiveUrl")) {
        let height = value_as_u32(video.get("height"));
        let width = value_as_u32(video.get("width"));
        let fmt_id = match height {
            Some(h) => format!("progressive-{h}p"),
            None => "progressive".to_owned(),
        };
        formats.push(Format {
            format_id: fmt_id,
            url: prog_url,
            ext: "mp4".to_owned(),
            width,
            height,
            source_preference: Some(1),
            protocol: Some("https".to_owned()),
            ..Default::default()
        });
    }
    if let Some(hls_url) = value_as_str(video.pointer("/url/streamingUrl")) {
        formats.push(Format {
            format_id: "hls".to_owned(),
            url: hls_url,
            ext: "mp4".to_owned(),
            protocol: Some("m3u8_native".to_owned()),
            ..Default::default()
        });
    }

    if formats.is_empty() {
        return Err(ExtractorError::extractor(
            "No video URLs found in LinkedIn Learning JSON",
            true,
        ));
    }

    let duration = value_as_f64(video.get("durationInSeconds"), 1.0);
    let timestamp = value_as_i64(video.get("publishedOn")).map(|ms| ms / 1000);
    let upload_date = timestamp.and_then(timestamp_to_upload_date);

    let primary_url = formats.first().map(|f| f.url.clone());
    Ok(InfoDict {
        id,
        title,
        url: primary_url,
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        duration,
        upload_date,
        timestamp,
        ext: Some("mp4".to_owned()),
        formats,
        ..Default::default()
    })
}

/// Parse LinkedIn Learning course JSON into a playlist `InfoDict`.
pub fn parse_linkedin_course_json(
    root: &Value,
    course_slug: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let title = value_as_str(root.get("title")).unwrap_or_else(|| course_slug.to_owned());
    let description = value_as_str(root.get("description"));
    let mut entries = Vec::new();

    if let Some(chapters) = root.get("chapters").and_then(Value::as_array) {
        for (chapter_idx, chapter) in chapters.iter().enumerate() {
            let chapter_title = value_as_str(chapter.get("title"));
            if let Some(videos) = chapter.get("videos").and_then(Value::as_array) {
                for video in videos {
                    if let Some(video_slug) = value_as_str(video.get("slug")) {
                        entries.push(json!({
                            "_type": "url_transparent",
                            "id": value_as_str(video.get("urn")).unwrap_or_else(|| video_slug.clone()),
                            "title": value_as_str(video.get("title")),
                            "url": format!("https://www.linkedin.com/learning/{course_slug}/{video_slug}"),
                            "chapter": chapter_title,
                            "chapter_number": chapter_idx + 1,
                            "ie_key": "LinkedInLearning",
                        }));
                    }
                }
            }
        }
    }

    let mut playlist = make_playlist_info(
        course_slug,
        title,
        Some(webpage_url.to_owned()),
        ie_key,
        entries,
    );
    playlist.description = description;
    Ok(playlist)
}

/// Parse LinkedIn Events Voyager JSON into an `InfoDict`.
pub fn parse_linkedin_event_json(
    root: &Value,
    event_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let included = root.get("included").and_then(Value::as_array);
    let event = included
        .and_then(|arr| {
            arr.iter().find(|v| {
                value_as_str(v.get("$type")).as_deref()
                    == Some("com.linkedin.voyager.dash.events.ProfessionalEvent")
            })
        })
        .unwrap_or(root);

    let title = value_as_str(event.get("name"))
        .or_else(|| value_as_str(event.get("title")))
        .unwrap_or_else(|| format!("LinkedIn Event {event_id}"));
    let description = value_as_str(event.pointer("/description/text"))
        .or_else(|| value_as_str(event.get("description")));
    let live_status = match value_as_str(event.get("lifecycleState")).as_deref() {
        Some("PAST") => Some("was_live".to_owned()),
        Some("ONGOING") => Some("is_live".to_owned()),
        Some("FUTURE") => Some("is_upcoming".to_owned()),
        _ => None,
    };

    if live_status.as_deref() == Some("is_upcoming") {
        return Err(ExtractorError::extractor(
            "This live event has not yet started",
            true,
        ));
    }

    let stream_url = value_as_str(
        root.pointer("/videoPlayMetadata/progressiveStreams/0/streamingLocations/0/url"),
    )
    .or_else(|| {
        value_as_str(root.pointer("/videoPlayMetadata/adaptiveStreams/0/masterPlaylists/0/url"))
    })
    .or_else(|| value_as_str(root.get("stream_url")))
    .ok_or_else(|| ExtractorError::extractor("No stream URL found in LinkedIn event", true))?;

    let ext = determine_ext(&stream_url, "mp4");
    let protocol = if ext == "m3u8" {
        Some("m3u8_native".to_owned())
    } else {
        Some("https".to_owned())
    };
    let format = Format {
        format_id: if ext == "m3u8" { "hls" } else { "http" }.to_owned(),
        url: stream_url.clone(),
        ext: if ext == "m3u8" {
            "mp4".to_owned()
        } else {
            ext.clone()
        },
        protocol,
        ..Default::default()
    };

    Ok(InfoDict {
        id: event_id.to_owned(),
        title,
        url: Some(stream_url),
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        description,
        live_status,
        ext: Some(format.ext.clone()),
        formats: vec![format],
        ..Default::default()
    })
}
