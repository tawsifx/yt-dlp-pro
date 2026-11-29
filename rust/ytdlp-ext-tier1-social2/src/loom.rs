//! Loom extractors (`LoomIe`, `LoomFolderIe`) matching `yt_dlp/extractor/loom.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    Chapter, ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle,
};

use crate::common::{
    determine_ext, extract_context_json, make_playlist_info, parse_iso8601_timestamp,
    timestamp_to_upload_date, value_as_f64, value_as_str, value_as_u32,
};

static LOOM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?loom\.com/(?:share|embed)/(?P<id>[\da-f]{32})")
        .expect("valid Loom URL regex")
});

static LOOM_FOLDER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?loom\.com/share/folder/(?P<id>[\da-f]{32})")
        .expect("valid LoomFolder URL regex")
});

static CHAPTER_LINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^\s*(?:(\d+):)?(\d{1,2}):(\d{2})\s+(.+)$").expect("valid chapter line regex")
});

/// Loom video extractor (`Loom`).
#[derive(Debug, Default, Clone, Copy)]
pub struct LoomIe;

impl LoomIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        if LOOM_FOLDER_RE.is_match(url) {
            return None;
        }
        LOOM_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for LoomIe {
    fn ie_key(&self) -> &'static str {
        "Loom"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;
        parse_loom_json(&json, &video_id, url, self.ie_key())
    }
}

/// Loom folder/playlist extractor (`LoomFolder`).
#[derive(Debug, Default, Clone, Copy)]
pub struct LoomFolderIe;

impl LoomFolderIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        LOOM_FOLDER_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for LoomFolderIe {
    fn ie_key(&self) -> &'static str {
        "LoomFolder"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let folder_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;
        parse_loom_folder_json(&json, &folder_id, url, self.ie_key())
    }
}

/// Parse Loom GraphQL + source URL JSON payload into an `InfoDict`.
pub fn parse_loom_json(
    root: &Value,
    video_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let metadata = root.pointer("/data/getVideo").unwrap_or(root);
    if value_as_str(metadata.get("__typename")).as_deref()
        == Some("VideoPasswordMissingOrIncorrect")
    {
        return Err(ExtractorError::extractor(
            "This video is password-protected",
            true,
        ));
    }

    let title =
        value_as_str(metadata.get("name")).unwrap_or_else(|| format!("Loom video {video_id}"));
    let description = value_as_str(metadata.get("description"));
    let uploader = value_as_str(metadata.pointer("/owner/display_name"));
    let timestamp =
        value_as_str(metadata.get("createdAt")).and_then(|s| parse_iso8601_timestamp(&s));
    let upload_date = timestamp.and_then(timestamp_to_upload_date);
    let duration = value_as_f64(metadata.pointer("/video_properties/duration"), 1.0);
    let width = value_as_u32(metadata.pointer("/video_properties/width"));
    let height = value_as_u32(metadata.pointer("/video_properties/height"));
    let mic_enabled = metadata
        .pointer("/video_properties/microphone_enabled")
        .and_then(Value::as_bool);
    let acodec = if mic_enabled == Some(false) {
        Some("none".to_owned())
    } else {
        None
    };

    let mut formats = Vec::new();
    let url_candidates = [
        ("raw", value_as_str(root.get("raw_url")), 1.0_f64),
        (
            "transcoded",
            value_as_str(root.get("transcoded_url")),
            -1.0_f64,
        ),
        (
            "cdn",
            value_as_str(root.pointer("/data/getVideo/nullableRawCdnUrl/url"))
                .or_else(|| value_as_str(metadata.pointer("/nullableRawCdnUrl/url"))),
            0.0_f64,
        ),
    ];

    for (label, maybe_url, quality) in url_candidates {
        if let Some(fmt_url) = maybe_url {
            let ext = determine_ext(&fmt_url, "mp4");
            let (fmt_id, protocol, final_ext) = match ext.as_str() {
                "m3u8" => (
                    format!("hls-{label}"),
                    "m3u8_native".to_owned(),
                    "mp4".to_owned(),
                ),
                "mpd" => (
                    format!("dash-{label}"),
                    "http_dash_segments".to_owned(),
                    "mp4".to_owned(),
                ),
                _ => (format!("http-{label}"), "https".to_owned(), ext),
            };
            formats.push(Format {
                format_id: fmt_id,
                url: fmt_url,
                ext: final_ext,
                width,
                height,
                acodec: acodec.clone(),
                quality: Some(quality),
                protocol: Some(protocol),
                ..Default::default()
            });
        }
    }

    if formats.is_empty() {
        return Err(ExtractorError::extractor(
            "No video formats found in Loom JSON",
            true,
        ));
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(sub_url) = value_as_str(root.pointer("/data/fetchVideoTranscript/source_url"))
        .or_else(|| value_as_str(root.pointer("/data/fetchVideoTranscript/captions_source_url")))
    {
        let ext = determine_ext(&sub_url, "vtt");
        subtitles.insert(
            "en".to_owned(),
            vec![Subtitle {
                url: Some(sub_url),
                ext,
                ..Default::default()
            }],
        );
    }

    let mut chapters = Vec::new();
    if let Some(content) = value_as_str(root.pointer("/data/fetchVideoChapters/content")) {
        let mut raw_chapters: Vec<(f64, String)> = Vec::new();
        for caps in CHAPTER_LINE_RE.captures_iter(&content) {
            let hours: f64 = caps
                .get(1)
                .and_then(|m| m.as_str().parse().ok())
                .unwrap_or(0.0);
            let mins: f64 = caps[2].parse().unwrap_or(0.0);
            let secs: f64 = caps[3].parse().unwrap_or(0.0);
            let start = hours * 3600.0 + mins * 60.0 + secs;
            raw_chapters.push((start, caps[4].trim().to_owned()));
        }
        for (i, (start, ch_title)) in raw_chapters.iter().enumerate() {
            let end = raw_chapters
                .get(i + 1)
                .map(|(next_s, _)| *next_s)
                .or(duration)
                .unwrap_or(*start);
            chapters.push(Chapter {
                start_time: *start,
                end_time: end,
                title: Some(ch_title.clone()),
            });
        }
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
        duration,
        upload_date,
        timestamp,
        ext: primary_ext,
        formats,
        subtitles,
        chapters,
        ..Default::default()
    })
}

/// Parse Loom folder JSON into a playlist `InfoDict`.
pub fn parse_loom_folder_json(
    root: &Value,
    folder_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let data = root
        .pointer("/data/getFolder")
        .or_else(|| root.get("data"))
        .unwrap_or(root);
    let title = value_as_str(data.pointer("/folder/name"))
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|| format!("Loom folder {folder_id}"));

    let mut entries = Vec::new();
    if let Some(videos) = data.get("videos").and_then(Value::as_array) {
        for vid in videos {
            if let Some(id) = value_as_str(vid.get("id")) {
                entries.push(json!({
                    "_type": "url",
                    "id": id,
                    "title": value_as_str(vid.get("name")),
                    "url": format!("https://www.loom.com/share/{id}"),
                    "ie_key": "Loom",
                }));
            }
        }
    }

    Ok(make_playlist_info(
        folder_id,
        title,
        Some(webpage_url.to_owned()),
        ie_key,
        entries,
    ))
}
