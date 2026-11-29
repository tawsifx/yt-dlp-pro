//! Core metadata model and `InfoExtractor` trait for `ytdlp-extractors`.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors returned by extractors, format selectors, POT, and JSC providers.
#[derive(Debug, Error)]
pub enum ExtractorError {
    #[error("Unsupported URL: {0}")]
    UnsupportedUrl(String),

    #[error("Invalid URL: {0}")]
    InvalidUrl(String),

    #[error("Missing required field: {0}")]
    MissingField(String),

    #[error("Invalid format specification: {0}")]
    InvalidFormatSpec(String),

    #[error("Invalid format sort specification: {0}")]
    InvalidFormatSort(String),

    #[error("Failed to parse {context}: {message}")]
    Parse { context: String, message: String },

    #[error("JS challenge error: {0}")]
    JsChallenge(String),

    #[error("PO Token error: {0}")]
    PoToken(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("{message}")]
    Extractor { message: String, expected: bool },
}

impl ExtractorError {
    /// Create a general extractor error.
    pub fn extractor(message: impl Into<String>, expected: bool) -> Self {
        Self::Extractor {
            message: message.into(),
            expected,
        }
    }

    /// Create a parse error with context.
    pub fn parse(context: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Parse {
            context: context.into(),
            message: message.into(),
        }
    }
}

/// Thumbnail metadata entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Thumbnail {
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preference: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
}

/// Subtitle / caption track entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Subtitle {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub ext: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
}

/// Video chapter marker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Chapter {
    pub start_time: f64,
    pub end_time: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

/// Single downloadable media stream (audio, video, muxed, or manifest).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Format {
    pub format_id: String,
    pub url: String,
    pub ext: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format_note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vcodec: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub acodec: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tbr: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vbr: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abr: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asr: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_channels: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filesize: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filesize_approx: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dynamic_range: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language_preference: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preference: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_preference: Option<i32>,
    #[serde(default)]
    pub has_drm: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub http_headers: IndexMap<String, String>,
    #[serde(default, skip_serializing)]
    pub cipher_s: Option<String>,
    #[serde(default, skip_serializing)]
    pub cipher_sp: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requested_formats: Vec<Format>,
}

impl Format {
    /// Returns `true` if the format has a video stream (`vcodec != "none"`).
    pub fn has_video(&self) -> bool {
        self.vcodec.as_deref() != Some("none")
    }

    /// Returns `true` if the format has an audio stream (`acodec != "none"`).
    pub fn has_audio(&self) -> bool {
        self.acodec.as_deref() != Some("none")
    }

    /// Returns `true` if this format represents merged sub-formats.
    pub fn is_merged(&self) -> bool {
        !self.requested_formats.is_empty()
    }

    /// Effective video extension (`ext` when `has_video()`, else `"none"`).
    pub fn video_ext(&self) -> &str {
        if self.has_video() { &self.ext } else { "none" }
    }

    /// Effective audio extension (`ext` when `has_audio()` and not `has_video()`, else `"none"`).
    pub fn audio_ext(&self) -> &str {
        if self.has_audio() && !self.has_video() {
            &self.ext
        } else {
            "none"
        }
    }

    /// Effective resolution string (e.g. `"1920x1080"` or `"audio only"`).
    pub fn resolution(&self) -> Option<String> {
        match (self.width, self.height) {
            (Some(w), Some(h)) => Some(format!("{w}x{h}")),
            (None, Some(h)) => Some(format!("{h}p")),
            _ if !self.has_video() && self.has_audio() => Some("audio only".to_owned()),
            _ => None,
        }
    }

    /// First non-none bitrate among `tbr`, `vbr`, `abr`.
    pub fn effective_br(&self) -> Option<f64> {
        self.tbr.or(self.vbr).or(self.abr)
    }

    /// First non-none size among `filesize`, `filesize_approx`.
    pub fn effective_size(&self) -> Option<u64> {
        self.filesize.or(self.filesize_approx)
    }
}

/// Extracted video/playlist metadata dictionary matching `yt-dlp`'s `InfoDict`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct InfoDict {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webpage_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extractor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extractor_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uploader: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uploader_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uploader_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub like_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upload_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_live: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ext: Option<String>,
    #[serde(default)]
    pub direct: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub formats: Vec<Format>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub subtitles: IndexMap<String, Vec<Subtitle>>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub automatic_captions: IndexMap<String, Vec<Subtitle>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chapters: Vec<Chapter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub thumbnails: Vec<Thumbnail>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub categories: Vec<String>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub http_headers: IndexMap<String, String>,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub extra: IndexMap<String, serde_json::Value>,
}

/// Input context supplied to `InfoExtractor::extract` (e.g. pre-fetched webpage or headers).
#[derive(Debug, Clone, Default)]
pub struct ExtractionContext {
    pub webpage: Option<String>,
    pub content_type: Option<String>,
    pub response_headers: IndexMap<String, String>,
    pub player_response_json: Option<String>,
}

impl ExtractionContext {
    /// Create a context carrying HTML or manifest body text.
    pub fn with_webpage(webpage: impl Into<String>) -> Self {
        Self {
            webpage: Some(webpage.into()),
            ..Self::default()
        }
    }

    /// Create a context carrying a `Content-Type` header.
    pub fn with_content_type(content_type: impl Into<String>) -> Self {
        Self {
            content_type: Some(content_type.into()),
            ..Self::default()
        }
    }

    /// Create a context carrying raw `ytInitialPlayerResponse` JSON.
    pub fn with_player_response(json: impl Into<String>) -> Self {
        Self {
            player_response_json: Some(json.into()),
            ..Self::default()
        }
    }
}

/// Base trait for all site-specific and generic metadata extractors.
pub trait InfoExtractor: Send + Sync {
    /// Canonical extractor key (e.g. `"Youtube"`, `"Generic"`).
    fn ie_key(&self) -> &'static str;

    /// Returns `true` if this extractor can handle `url`.
    fn suitable(&self, url: &str) -> bool;

    /// Extract metadata from `url` using the supplied `ExtractionContext`.
    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError>;
}
