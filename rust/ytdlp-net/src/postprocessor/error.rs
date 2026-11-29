use thiserror::Error;

/// Classification for xattr write failures matching `yt_dlp/postprocessor/xattrpp.py`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XAttrErrorKind {
    NoSpace,
    ValueTooLong,
    Unsupported,
    Other,
}

/// Errors returned by postprocessors.
#[derive(Debug, Error)]
pub enum PostProcessError {
    #[error("ffmpeg not found. Please install or provide the path using --ffmpeg-location")]
    FFmpegNotFound,

    #[error("ffprobe not found. Please install or provide the path using --ffmpeg-location")]
    FFprobeNotFound,

    #[error("FFmpeg failed (exit {code:?}): {message}")]
    FFmpegFailed { code: Option<i32>, message: String },

    #[error("Metadata error: {0}")]
    MetadataError(String),

    #[error("Extended attributes unavailable: {0}")]
    XAttrUnavailable(String),

    #[error("Extended attribute '{key}' failed ({kind:?}): {message}")]
    XAttrError {
        key: String,
        kind: XAttrErrorKind,
        message: String,
    },

    #[error("Invalid input: {0}")]
    InvalidInput(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
