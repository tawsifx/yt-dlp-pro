//! Vidyard extractor (`VidyardIe`) matching `yt_dlp/extractor/vidyard.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    Chapter, ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle,
    Thumbnail,
};

use crate::common::{
    determine_ext, extract_context_json, make_playlist_info, mimetype_to_ext, unescape_html,
    value_as_f64, value_as_str,
};

static VIDYARD_WATCH_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://[\w-]+(?:\.hubs)?\.vidyard\.com/watch/(?P<id>[\w-]+)")
        .expect("valid Vidyard watch URL regex")
});

static VIDYARD_SHARE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:embed|share)\.vidyard\.com/share/(?P<id>[\w-]+)")
        .expect("valid Vidyard share URL regex")
});

static VIDYARD_PLAY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://play\.vidyard\.com/(?:player/)?(?P<id>[\w-]+)")
        .expect("valid Vidyard play URL regex")
});

static RESOLUTION_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:(\d+)x)?(\d+)p?").expect("valid resolution regex"));

/// Vidyard video extractor (`Vidyard`).
#[derive(Debug, Default, Clone, Copy)]
pub struct VidyardIe;

impl VidyardIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        VIDYARD_WATCH_RE
            .captures(url)
            .or_else(|| VIDYARD_SHARE_RE.captures(url))
            .or_else(|| VIDYARD_PLAY_RE.captures(url))
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for VidyardIe {
    fn ie_key(&self) -> &'static str {
        "Vidyard"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;
        parse_vidyard_json(&json, &video_id, url, self.ie_key())
    }
}

fn parse_chapter_entry(
    chapter: &Value,
    fallback_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let id = value_as_str(chapter.get("facadeUuid")).unwrap_or_else(|| fallback_id.to_owned());
    let title = value_as_str(chapter.get("name")).unwrap_or_else(|| format!("Vidyard {id}"));
    let description = value_as_str(chapter.get("description")).map(|d| unescape_html(&d));
    let duration = value_as_f64(chapter.get("milliseconds"), 1000.0)
        .or_else(|| value_as_f64(chapter.get("seconds"), 1.0));

    let mut formats = Vec::new();
    if let Some(sources) = chapter.get("sources").and_then(Value::as_object) {
        for (source_type, list_val) in sources {
            let Some(list) = list_val.as_array() else {
                continue;
            };
            for src in list {
                let Some(src_url) = value_as_str(src.get("url")) else {
                    continue;
                };
                let profile = value_as_str(src.get("profile"));
                let is_hls = source_type == "hls" || determine_ext(&src_url, "") == "m3u8";
                let ext = if is_hls {
                    "mp4".to_owned()
                } else {
                    mimetype_to_ext(value_as_str(src.get("mimeType")).as_deref())
                        .unwrap_or_else(|| determine_ext(&src_url, "mp4"))
                };
                let (width, height) = profile
                    .as_deref()
                    .and_then(|p| RESOLUTION_RE.captures(p))
                    .map(|c| {
                        (
                            c.get(1).and_then(|m| m.as_str().parse::<u32>().ok()),
                            c.get(2).and_then(|m| m.as_str().parse::<u32>().ok()),
                        )
                    })
                    .unwrap_or((None, None));
                let format_id = match profile {
                    Some(ref p) => {
                        format!("{}-{source_type}-{p}", if is_hls { "hls" } else { "http" })
                    }
                    None => format!("{}-{source_type}", if is_hls { "hls" } else { "http" }),
                };
                formats.push(Format {
                    format_id,
                    url: src_url,
                    ext,
                    width,
                    height,
                    protocol: Some(if is_hls { "m3u8_native" } else { "https" }.to_owned()),
                    ..Default::default()
                });
            }
        }
    }

    if formats.is_empty() {
        return Err(ExtractorError::extractor(
            "No formats found in Vidyard player JSON",
            true,
        ));
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(captions) = chapter.get("captions").and_then(Value::as_array) {
        for cap in captions {
            if let Some(vtt_url) = value_as_str(cap.get("vttUrl")) {
                let lang = value_as_str(cap.get("language")).unwrap_or_else(|| "und".to_owned());
                subtitles.entry(lang).or_default().push(Subtitle {
                    url: Some(vtt_url),
                    ext: "vtt".to_owned(),
                    name: value_as_str(cap.get("name")),
                    ..Default::default()
                });
            }
        }
    }

    let mut thumbnails = Vec::new();
    if let Some(thumbs) = chapter.get("thumbnailUrls").and_then(Value::as_object) {
        for key in ["small", "normal"] {
            if let Some(url) = value_as_str(thumbs.get(key)) {
                thumbnails.push(Thumbnail {
                    url,
                    id: Some(key.to_owned()),
                    ..Default::default()
                });
            }
        }
    }

    let tags = chapter
        .get("tags")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|t| value_as_str(t.get("name")))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let mut chapters_vec = Vec::new();
    if let Some(sections) = chapter.get("videoSections").and_then(Value::as_array) {
        for sec in sections {
            if let Some(start) = value_as_f64(sec.get("milliseconds"), 1000.0) {
                chapters_vec.push(Chapter {
                    start_time: start,
                    end_time: duration.unwrap_or(start),
                    title: value_as_str(sec.get("title")),
                });
            }
        }
    }

    let mut extra = IndexMap::new();
    if let Some(display_id) = value_as_str(chapter.get("videoId")) {
        extra.insert("display_id".to_owned(), Value::String(display_id));
    }

    let mut http_headers = IndexMap::new();
    http_headers.insert("Referer".to_owned(), "https://play.vidyard.com/".to_owned());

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
        duration,
        ext: primary_ext,
        formats,
        subtitles,
        thumbnails,
        chapters: chapters_vec,
        tags,
        http_headers,
        extra,
        ..Default::default()
    })
}

/// Parse Vidyard `/player/{id}.json` payload into an `InfoDict` (single video or playlist).
pub fn parse_vidyard_json(
    root: &Value,
    video_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let payload = root.get("payload").unwrap_or(root);
    let chapters = payload
        .get("chapters")
        .and_then(Value::as_array)
        .ok_or_else(|| ExtractorError::MissingField("chapters".to_owned()))?;

    if chapters.len() == 1 {
        return parse_chapter_entry(&chapters[0], video_id, webpage_url, ie_key);
    }

    let playlist_id =
        value_as_str(payload.get("playerUuid")).unwrap_or_else(|| video_id.to_owned());
    let title =
        value_as_str(payload.get("name")).unwrap_or_else(|| format!("Vidyard {playlist_id}"));
    let mut entries = Vec::new();
    for ch in chapters {
        if let Ok(info) = parse_chapter_entry(ch, video_id, webpage_url, ie_key) {
            entries.push(json!({
                "id": info.id,
                "title": info.title,
                "url": info.url,
                "duration": info.duration,
            }));
        }
    }

    Ok(make_playlist_info(
        playlist_id,
        title,
        Some(webpage_url.to_owned()),
        ie_key,
        entries,
    ))
}
