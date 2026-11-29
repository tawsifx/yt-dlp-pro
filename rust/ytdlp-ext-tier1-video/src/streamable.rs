//! Streamable extractor (`StreamableIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    clean_url, dig, dig_f64, dig_i64, dig_str, dig_u32, dig_u64, parse_json_value,
    require_json_from_ctx, set_unix_timestamp, simple_thumbnail,
};

static STREAMABLE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://streamable\.com/(?:[es]/)?(?P<id>\w+)")
        .expect("valid StreamableIE regex")
});

/// Streamable video extractor (`streamable`).
#[derive(Debug, Default, Clone, Copy)]
pub struct StreamableIE;

impl StreamableIE {
    pub fn extract_id(url: &str) -> Option<String> {
        STREAMABLE_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

/// Parse Streamable `ajax.streamable.com/videos/<id>` JSON into an `InfoDict`.
pub fn parse_streamable_video(
    raw_json: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let data = parse_json_value(raw_json, "Streamable video JSON")?;

    if let Some(status) = dig_i64(&data, &["status"])
        && status != 2
    {
        return Err(ExtractorError::extractor(
            "This video is currently unavailable. It may still be uploading or processing.",
            true,
        ));
    }

    let title = dig_str(&data, &["reddit_title"])
        .or_else(|| dig_str(&data, &["title"]))
        .map(str::to_owned)
        .ok_or_else(|| ExtractorError::MissingField("title".to_owned()))?;

    let mut thumbnails = Vec::new();
    if let Some(t_url) = dig_str(&data, &["thumbnail_url"]).and_then(clean_url) {
        thumbnails.push(simple_thumbnail(t_url));
    }

    let mut formats = Vec::new();
    if let Some(files) = dig(&data, &["files"]).and_then(Value::as_object) {
        for (key, f_val) in files {
            let Some(f_url) = dig_str(f_val, &["url"]).and_then(clean_url) else {
                continue;
            };
            formats.push(Format {
                format_id: key.clone(),
                url: f_url,
                ext: "mp4".to_owned(),
                width: dig_u32(f_val, &["width"]),
                height: dig_u32(f_val, &["height"]),
                filesize: dig_u64(f_val, &["size"]),
                fps: dig_f64(f_val, &["framerate"]),
                vbr: dig_f64(f_val, &["bitrate"]).map(|b| b / 1000.0),
                vcodec: dig_str(f_val, &["input_metadata", "video_codec_name"]).map(str::to_owned),
                acodec: dig_str(f_val, &["input_metadata", "audio_codec_name"]).map(str::to_owned),
                ..Format::default()
            });
        }
    }

    let mut info = InfoDict {
        id: video_id.to_owned(),
        title,
        webpage_url: Some(
            url.map(str::to_owned)
                .unwrap_or_else(|| format!("https://streamable.com/{video_id}")),
        ),
        extractor: Some("streamable".to_owned()),
        extractor_key: Some("Streamable".to_owned()),
        description: dig_str(&data, &["description"]).map(str::to_owned),
        uploader: dig_str(&data, &["owner", "user_name"]).map(str::to_owned),
        duration: dig_f64(&data, &["duration"]),
        view_count: dig_u64(&data, &["plays"]),
        ext: Some("mp4".to_owned()),
        formats,
        thumbnails,
        ..InfoDict::default()
    };
    set_unix_timestamp(&mut info, dig_f64(&data, &["date_added"]).map(|t| t as i64));
    Ok(info)
}

impl InfoExtractor for StreamableIE {
    fn ie_key(&self) -> &'static str {
        "streamable"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "StreamableIE")?;
        parse_streamable_video(raw, &video_id, Some(url))
    }
}
