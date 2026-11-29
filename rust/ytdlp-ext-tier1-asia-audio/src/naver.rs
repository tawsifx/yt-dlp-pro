//! Naver extractors (`NaverIE`, `NaverLiveIE`, `NaverNowIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    clean_html, dig, dig_f64, dig_id, dig_str, dig_u32, dig_u64, dig_url, make_subtitle,
    parse_json_value, require_json_from_ctx, set_iso8601_timestamp, simple_thumbnail,
};

static NAVER_VOD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:m\.)?tv(?:cast)?\.naver\.com/(?:v|embed)/(?P<id>\d+)")
        .expect("valid NaverIE regex")
});

static NAVER_LIVE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:m\.)?tv(?:cast)?\.naver\.com/l/(?P<id>\d+)")
        .expect("valid NaverLiveIE regex")
});

static NAVER_NOW_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://now\.naver\.com/(?:s/|show/)(?P<id>[A-Za-z0-9_-]+)")
        .expect("valid NaverNowIE regex")
});

/// Naver TV VOD extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct NaverIE;

/// Naver TV Live extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct NaverLiveIE;

/// Naver NOW show/stream extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct NaverNowIE;

impl NaverIE {
    pub fn extract_id(url: &str) -> Option<String> {
        NAVER_VOD_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl NaverLiveIE {
    pub fn extract_id(url: &str) -> Option<String> {
        NAVER_LIVE_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl NaverNowIE {
    pub fn extract_id(url: &str) -> Option<String> {
        NAVER_NOW_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

fn append_rmcnmv_formats(streams: &[Value], stream_type: &str, formats: &mut Vec<Format>) {
    for s in streams {
        let Some(src) = dig_url(s, &["source"]) else {
            continue;
        };
        let enc = dig(s, &["encodingOption"]);
        let opt_name = enc
            .and_then(|e| dig_str(e, &["name"]).or_else(|| dig_str(e, &["id"])))
            .unwrap_or("default");
        let prefix = dig_str(s, &["type"]).unwrap_or(stream_type);
        formats.push(Format {
            format_id: format!("{prefix}_{opt_name}"),
            url: src,
            ext: "mp4".to_owned(),
            width: enc.and_then(|e| dig_u32(e, &["width"])),
            height: enc.and_then(|e| dig_u32(e, &["height"])),
            vbr: dig_f64(s, &["bitrate", "video"]),
            abr: dig_f64(s, &["bitrate", "audio"]),
            filesize: dig_u64(s, &["size"]),
            protocol: (stream_type == "HLS").then(|| "m3u8_native".to_owned()),
            ..Format::default()
        });
    }
}

/// Parse a Naver `play.rmcnmv.naver.com/vod/play/v2.0/...` (or combined `clip` + `vod`) JSON response into an `InfoDict`.
pub fn parse_naver_vod(
    raw_json: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Naver VOD")?;
    let meta = dig(&root, &["meta"]);
    let clip = dig(&root, &["result", "clip"]).or_else(|| dig(&root, &["clip"]));

    let title = clip
        .and_then(|c| dig_str(c, &["title"]))
        .or_else(|| meta.and_then(|m| dig_str(m, &["subject"])))
        .and_then(clean_html)
        .unwrap_or_else(|| video_id.to_owned());

    let mut formats = Vec::new();
    if let Some(list) = dig(&root, &["videos", "list"]).and_then(Value::as_array) {
        append_rmcnmv_formats(list, "H264", &mut formats);
    }
    if let Some(stream_sets) = dig(&root, &["streams"]).and_then(Value::as_array) {
        for set in stream_sets {
            let stype = dig_str(set, &["type"]).unwrap_or("HLS");
            if let Some(videos) = dig(set, &["videos"]).and_then(Value::as_array) {
                append_rmcnmv_formats(videos, stype, &mut formats);
            } else if stype == "HLS"
                && let Some(src) = dig_url(set, &["source"])
            {
                formats.push(Format {
                    format_id: "HLS".to_owned(),
                    url: src,
                    ext: "mp4".to_owned(),
                    protocol: Some("m3u8_native".to_owned()),
                    ..Format::default()
                });
            }
        }
    }

    let mut thumbnails = Vec::new();
    if let Some(thumb) = clip
        .and_then(|c| dig_url(c, &["thumbnailImageUrl"]))
        .or_else(|| meta.and_then(|m| dig_url(m, &["cover", "source"])))
    {
        thumbnails.push(simple_thumbnail(thumb));
    }

    let mut info = InfoDict {
        id: video_id.to_owned(),
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("Naver".to_owned()),
        extractor_key: Some("Naver".to_owned()),
        description: clip
            .and_then(|c| dig_str(c, &["description"]))
            .and_then(clean_html),
        uploader: clip
            .and_then(|c| dig_str(c, &["channelName"]))
            .or_else(|| meta.and_then(|m| dig_str(m, &["user", "name"])))
            .map(str::to_owned),
        uploader_id: clip
            .and_then(|c| dig_str(c, &["channelId"]))
            .or_else(|| meta.and_then(|m| dig_str(m, &["user", "id"])))
            .map(str::to_owned),
        uploader_url: clip
            .and_then(|c| dig_url(c, &["channelUrl"]))
            .or_else(|| meta.and_then(|m| dig_url(m, &["user", "url"]))),
        duration: clip.and_then(|c| dig_f64(c, &["playTime"])),
        view_count: clip
            .and_then(|c| dig_u64(c, &["playCount"]))
            .or_else(|| meta.and_then(|m| dig_u64(m, &["count"]))),
        like_count: clip.and_then(|c| dig_u64(c, &["likeItCount"])),
        ext: Some("mp4".to_owned()),
        thumbnails,
        formats,
        ..InfoDict::default()
    };

    if let Some(caps) = dig(&root, &["captions", "list"]).and_then(Value::as_array) {
        for cap in caps {
            if let Some(sub_url) = dig_url(cap, &["source"]) {
                let lang = dig_str(cap, &["locale"])
                    .or_else(|| dig_str(cap, &["language"]))
                    .unwrap_or("und");
                let ext = if sub_url.contains(".ttml") {
                    "ttml"
                } else {
                    "vtt"
                };
                let sub = make_subtitle(sub_url, ext, dig_str(cap, &["label"]).map(str::to_owned));
                if dig_str(cap, &["type"]) == Some("auto") {
                    info.automatic_captions
                        .entry(lang.to_owned())
                        .or_default()
                        .push(sub);
                } else {
                    info.subtitles.entry(lang.to_owned()).or_default().push(sub);
                }
            }
        }
    }

    set_iso8601_timestamp(
        &mut info,
        clip.and_then(|c| dig_str(c, &["firstExposureDatetime"])),
    );
    Ok(info)
}

/// Parse a Naver Live `play-info` JSON response into an `InfoDict`.
pub fn parse_naver_live(
    raw_json: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "NaverLive")?;
    let result = dig(&root, &["result"]).unwrap_or(&root);
    let live =
        dig(result, &["live"]).ok_or_else(|| ExtractorError::MissingField("live".to_owned()))?;

    let status = dig_str(live, &["liveStatus"]).unwrap_or("");
    if status == "CLOSED" {
        return Err(ExtractorError::extractor("Stream is offline.", true));
    }
    if !status.is_empty() && status != "OPENED" {
        return Err(ExtractorError::extractor(
            format!("Unknown status {status:?}"),
            true,
        ));
    }

    let mut formats = Vec::new();
    if let Some(pb_raw) = dig_str(result, &["playbackBody"]) {
        let pb = parse_json_value(pb_raw, "NaverLive playbackBody")?;
        if let Some(path) = dig_url(&pb, &["media", "0", "path"]).or_else(|| {
            dig(&pb, &["media"])
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(|m| dig_url(m, &["path"]))
        }) {
            formats.push(Format {
                format_id: "hls".to_owned(),
                url: path,
                ext: "mp4".to_owned(),
                protocol: Some("m3u8_native".to_owned()),
                ..Format::default()
            });
        }
    }

    let mut thumbnails = Vec::new();
    if let Some(thumb) = dig_url(live, &["thumbnailImageUrl"]) {
        thumbnails.push(simple_thumbnail(thumb));
    }

    Ok(InfoDict {
        id: video_id.to_owned(),
        title: dig_str(live, &["title"])
            .and_then(clean_html)
            .unwrap_or_else(|| video_id.to_owned()),
        webpage_url: url.map(str::to_owned),
        extractor: Some("NaverLive".to_owned()),
        extractor_key: Some("NaverLive".to_owned()),
        description: dig_str(live, &["description"]).and_then(clean_html),
        channel: dig_str(live, &["channelName"]).map(str::to_owned),
        channel_id: dig_id(live, &["channelId"]),
        like_count: dig_u64(live, &["likeCount"]).or_else(|| dig_u64(live, &["likeItCount"])),
        is_live: Some(true),
        live_status: Some("is_live".to_owned()),
        ext: Some("mp4".to_owned()),
        thumbnails,
        formats,
        ..InfoDict::default()
    })
}

/// Parse a Naver NOW JSON payload into an `InfoDict`.
pub fn parse_naver_now(
    raw_json: &str,
    show_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "NaverNow")?;
    let show = dig(&root, &["result", "show"]).unwrap_or(&root);
    let title = dig_str(show, &["title"])
        .or_else(|| dig_str(show, &["showTitle"]))
        .and_then(clean_html)
        .unwrap_or_else(|| show_id.to_owned());

    let mut formats = Vec::new();
    if let Some(hls) = dig_url(show, &["hlsUrl"])
        .or_else(|| dig_url(show, &["streamUrl"]))
        .or_else(|| dig_url(&root, &["streamUrl"]))
    {
        formats.push(Format {
            format_id: "hls".to_owned(),
            url: hls,
            ext: "mp4".to_owned(),
            protocol: Some("m3u8_native".to_owned()),
            ..Format::default()
        });
    }

    let mut thumbnails = Vec::new();
    if let Some(thumb) = dig_url(show, &["thumbnailUrl"]).or_else(|| dig_url(show, &["imageUrl"])) {
        thumbnails.push(simple_thumbnail(thumb));
    }

    Ok(InfoDict {
        id: show_id.to_owned(),
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("NaverNow".to_owned()),
        extractor_key: Some("NaverNow".to_owned()),
        description: dig_str(show, &["description"]).and_then(clean_html),
        channel: dig_str(show, &["channelName"]).map(str::to_owned),
        is_live: Some(true),
        live_status: Some("is_live".to_owned()),
        ext: Some("mp4".to_owned()),
        thumbnails,
        formats,
        ..InfoDict::default()
    })
}

impl InfoExtractor for NaverIE {
    fn ie_key(&self) -> &'static str {
        "Naver"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "NaverIE")?;
        parse_naver_vod(raw, &id, Some(url))
    }
}

impl InfoExtractor for NaverLiveIE {
    fn ie_key(&self) -> &'static str {
        "NaverLive"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "NaverLiveIE")?;
        parse_naver_live(raw, &id, Some(url))
    }
}

impl InfoExtractor for NaverNowIE {
    fn ie_key(&self) -> &'static str {
        "NaverNow"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "NaverNowIE")?;
        parse_naver_now(raw, &id, Some(url))
    }
}
