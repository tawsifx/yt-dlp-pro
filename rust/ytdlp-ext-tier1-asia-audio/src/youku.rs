//! Youku extractors (`YoukuIE`, `YoukuShowIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    build_playlist_info, clean_html, dig, dig_f64, dig_id, dig_str, dig_u32, dig_u64, dig_url,
    parse_json_value, require_json_from_ctx, simple_thumbnail,
};

static YOUKU_VIDEO_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:https?://(?:(?:v|play(?:er)?)\.(?:youku|tudou)\.com/(?:v_show/id_|player\.php/sid/)|video\.tudou\.com/v/)|youku:)(?P<id>[A-Za-z0-9=]+)(?:\.html|/v\.swf)?",
    )
    .expect("valid YoukuIE regex")
});

static YOUKU_SHOW_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://list\.youku\.com/show/id_(?P<id>[0-9a-z]+)\.html")
        .expect("valid YoukuShowIE regex")
});

/// Youku / Tudou video extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct YoukuIE;

/// Youku show/series playlist extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct YoukuShowIE;

impl YoukuIE {
    pub fn extract_id(url: &str) -> Option<String> {
        YOUKU_VIDEO_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl YoukuShowIE {
    pub fn extract_id(url: &str) -> Option<String> {
        YOUKU_SHOW_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

fn youku_format_name(stream_type: Option<&str>) -> String {
    match stream_type {
        Some("3gp") => "h6",
        Some("3gphd") => "h5",
        Some("flv" | "flvhd" | "mp4hd2" | "mp4hd3") => "h4",
        Some("mp4" | "mp4hd") => "h3",
        Some("hd2") => "h2",
        Some("hd3") => "h1",
        Some(other) => other,
        None => "default",
    }
    .to_owned()
}

/// Parse a Youku `ups.youku.com/ups/get.json` response into an `InfoDict`.
pub fn parse_youku_ups(
    raw_json: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Youku ups")?;
    let data = dig(&root, &["data"]).unwrap_or(&root);

    if let Some(err) = dig(data, &["error"]).filter(|v| !v.is_null()) {
        let note = dig_str(err, &["note"]).unwrap_or("");
        if note.contains("因版权原因无法观看此视频") {
            return Err(ExtractorError::extractor(
                "Youku said: Sorry, this video is available in China only",
                true,
            ));
        }
        if note.contains("该视频被设为私密") {
            return Err(ExtractorError::extractor(
                "Youku said: Sorry, this video is private",
                true,
            ));
        }
        let code = dig_id(err, &["code"]).unwrap_or_else(|| "unknown".to_owned());
        return Err(ExtractorError::extractor(
            format!("Youku server reported error {code}: {note}"),
            true,
        ));
    }

    let video_data = dig(data, &["video"])
        .ok_or_else(|| ExtractorError::MissingField("data.video".to_owned()))?;
    let title = dig_str(video_data, &["title"])
        .and_then(clean_html)
        .unwrap_or_else(|| video_id.to_owned());

    let mut formats = Vec::new();
    if let Some(streams) = dig(data, &["stream"]).and_then(Value::as_array) {
        for s in streams {
            if dig_str(s, &["channel_type"]) == Some("tail") {
                continue;
            }
            if let Some(m3u8_url) = dig_url(s, &["m3u8_url"]) {
                formats.push(Format {
                    format_id: youku_format_name(dig_str(s, &["stream_type"])),
                    url: m3u8_url,
                    ext: "mp4".to_owned(),
                    protocol: Some("m3u8_native".to_owned()),
                    filesize: dig_u64(s, &["size"]),
                    width: dig_u32(s, &["width"]),
                    height: dig_u32(s, &["height"]),
                    ..Format::default()
                });
            }
        }
    }

    let mut thumbnails = Vec::new();
    if let Some(logo) = dig_url(video_data, &["logo"]) {
        thumbnails.push(simple_thumbnail(logo));
    }

    let tags = dig(video_data, &["tags"])
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    Ok(InfoDict {
        id: video_id.to_owned(),
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("Youku".to_owned()),
        extractor_key: Some("Youku".to_owned()),
        duration: dig_f64(video_data, &["seconds"]),
        uploader: dig_str(video_data, &["username"]).map(str::to_owned),
        uploader_id: dig_id(video_data, &["userid"]),
        uploader_url: dig_url(data, &["uploader", "homepage"]),
        ext: Some("mp4".to_owned()),
        thumbnails,
        tags,
        formats,
        ..InfoDict::default()
    })
}

/// Parse a Youku show JSON (or `{ "title", "description", "episodes": [...] }`) into a playlist `InfoDict`.
pub fn parse_youku_show(
    raw_json: &str,
    show_id: &str,
    url: &str,
) -> Result<InfoDict, ExtractorError> {
    let data = parse_json_value(raw_json, "YoukuShow")?;
    let title = dig_str(&data, &["title"])
        .and_then(clean_html)
        .unwrap_or_else(|| show_id.to_owned());

    let episodes = dig(&data, &["episodes"])
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let entries = episodes
        .iter()
        .filter_map(|ep| {
            let ep_url = dig_url(ep, &["url"])?;
            let id = YoukuIE::extract_id(&ep_url)
                .or_else(|| dig_id(ep, &["id"]))
                .unwrap_or_else(|| ep_url.clone());
            Some(InfoDict {
                id,
                title: dig_str(ep, &["title"]).unwrap_or("").to_owned(),
                url: Some(ep_url.clone()),
                webpage_url: Some(ep_url),
                extractor: Some("Youku".to_owned()),
                extractor_key: Some("Youku".to_owned()),
                ..InfoDict::default()
            })
        })
        .collect();

    let mut info = build_playlist_info(show_id.to_owned(), title, "YoukuShow", url, entries);
    info.description = dig_str(&data, &["description"]).and_then(clean_html);
    Ok(info)
}

impl InfoExtractor for YoukuIE {
    fn ie_key(&self) -> &'static str {
        "Youku"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "YoukuIE")?;
        parse_youku_ups(raw, &id, Some(url))
    }
}

impl InfoExtractor for YoukuShowIE {
    fn ie_key(&self) -> &'static str {
        "YoukuShow"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "YoukuShowIE")?;
        parse_youku_show(raw, &id, url)
    }
}
