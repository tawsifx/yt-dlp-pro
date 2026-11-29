//! Dailymotion extractors (`DailymotionIE`, `DailymotionPlaylistIE`, `DailymotionUserIE`).

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::common::{
    build_playlist_info, clean_html, clean_url, dig, dig_bool, dig_f64, dig_i64, dig_str, dig_u64,
    dig_url, make_subtitle, parse_json_value, require_json_from_ctx, set_unix_timestamp,
};

static DM_VIDEO_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)
        ^(?:https?:)?//
        (?:
            dai\.ly/|
            (?:
                (?:(?:www|touch|geo)\.)?dailymotion\.[a-z]{2,3}|
                (?:www\.)?lequipe\.fr
            )/
            (?:
                (?P<swf_direct>swf)/|
                (?:(?:crawler|embed|swf)/)?video/|
                player(?:/[\da-z]+)?\.html\?(?:video|(?P<is_playlist>playlist))=
            )
        )
        (?P<id>[^/?_\#&]+)",
    )
    .expect("valid DailymotionIE regex")
});

static DM_PLAYLIST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:https?://)?(?:www\.)?dailymotion\.[a-z]{2,3}/playlist/(?P<id>x[0-9a-z]+)")
        .expect("valid DailymotionPlaylistIE regex")
});

static DM_USER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^https?://(?:www\.)?dailymotion\.[a-z]{2,3}/(?:(?:old/)?user/)?(?P<id>[^/?#]+)",
    )
    .expect("valid DailymotionUserIE regex")
});

static DM_H264_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"/H264-(\d+)x(\d+)(?:-(60)/)?").expect("valid Dailymotion H264 regex")
});

/// Dailymotion video extractor (`dailymotion`).
#[derive(Debug, Default, Clone, Copy)]
pub struct DailymotionIE;

/// Dailymotion playlist extractor (`dailymotion:playlist`).
#[derive(Debug, Default, Clone, Copy)]
pub struct DailymotionPlaylistIE;

/// Dailymotion user extractor (`dailymotion:user`).
#[derive(Debug, Default, Clone, Copy)]
pub struct DailymotionUserIE;

impl DailymotionIE {
    pub fn extract_id(url: &str) -> Option<String> {
        let caps = DM_VIDEO_RE.captures(url)?;
        if caps.name("is_playlist").is_some() {
            return None;
        }
        let id = caps.name("id")?.as_str();
        if caps.name("swf_direct").is_some() && id == "video" {
            return None;
        }
        Some(id.to_owned())
    }
}

impl DailymotionPlaylistIE {
    pub fn extract_id(url: &str) -> Option<String> {
        DM_PLAYLIST_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl DailymotionUserIE {
    pub fn extract_id(url: &str) -> Option<String> {
        if DailymotionIE::extract_id(url).is_some()
            || DailymotionPlaylistIE::extract_id(url).is_some()
        {
            return None;
        }
        DM_USER_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
            .filter(|id| {
                !matches!(
                    id.to_ascii_lowercase().as_str(),
                    "embed" | "swf" | "video" | "playlist" | "search" | "crawler"
                )
            })
    }
}

/// Parse a Dailymotion `/player/metadata/video/<id>` JSON payload into an `InfoDict`.
pub fn parse_dailymotion_metadata(
    raw_json: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let meta = parse_json_value(raw_json, "Dailymotion metadata")?;

    if let Some(err) = dig(&meta, &["error"])
        && !err.is_null()
    {
        let msg = dig_str(err, &["title"])
            .or_else(|| dig_str(err, &["raw_message"]))
            .unwrap_or("Dailymotion error");
        return Err(ExtractorError::extractor(
            format!("dailymotion said: {msg}"),
            true,
        ));
    }

    let id = dig_str(&meta, &["id"]).unwrap_or(video_id).to_owned();
    let title = dig_str(&meta, &["title"])
        .ok_or_else(|| ExtractorError::MissingField("title".to_owned()))?
        .to_owned();

    let mut formats = Vec::new();
    if let Some(qualities) = dig(&meta, &["qualities"]).and_then(Value::as_object) {
        for (quality, media_list) in qualities {
            let Some(arr) = media_list.as_array() else {
                continue;
            };
            for m in arr {
                let Some(media_url) = dig_url(m, &["url"]) else {
                    continue;
                };
                let media_type = dig_str(m, &["type"]).unwrap_or("");
                if media_type == "application/vnd.lumberjack.manifest" {
                    continue;
                }
                let clean_media_url = media_url.split('#').next().unwrap_or(&media_url).to_owned();
                if media_type == "application/x-mpegURL" {
                    formats.push(Format {
                        format_id: format!("hls-{quality}"),
                        url: clean_media_url,
                        ext: "mp4".to_owned(),
                        protocol: Some("m3u8_native".to_owned()),
                        ..Format::default()
                    });
                } else {
                    let mut fmt = Format {
                        format_id: format!("http-{quality}"),
                        url: clean_media_url.clone(),
                        ext: "mp4".to_owned(),
                        protocol: Some("https".to_owned()),
                        ..Format::default()
                    };
                    if let Some(caps) = DM_H264_RE.captures(&clean_media_url) {
                        fmt.width = caps.get(1).and_then(|m| m.as_str().parse::<u32>().ok());
                        fmt.height = caps.get(2).and_then(|m| m.as_str().parse::<u32>().ok());
                        fmt.fps = caps.get(3).and_then(|m| m.as_str().parse::<f64>().ok());
                    }
                    formats.push(fmt);
                }
            }
        }
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(sub_data) = dig(&meta, &["subtitles", "data"]).and_then(Value::as_object) {
        for (lang, sub_val) in sub_data {
            if let Some(urls) = dig(sub_val, &["urls"]).and_then(Value::as_array) {
                let label = dig_str(sub_val, &["label"]).map(str::to_owned);
                for u in urls {
                    if let Some(s_url) = u.as_str().and_then(clean_url) {
                        subtitles
                            .entry(lang.clone())
                            .or_default()
                            .push(make_subtitle(s_url, "srt", label.clone()));
                    }
                }
            }
        }
    }

    let mut thumbnails = Vec::new();
    for key in ["posters", "thumbnails"] {
        if let Some(obj) = dig(&meta, &[key]).and_then(Value::as_object) {
            for (h_key, val) in obj {
                if let Some(t_url) = val.as_str().and_then(clean_url) {
                    thumbnails.push(Thumbnail {
                        id: Some(h_key.clone()),
                        url: t_url,
                        height: h_key.parse::<u32>().ok(),
                        ..Thumbnail::default()
                    });
                }
            }
        }
    }

    let tags = dig(&meta, &["tags"])
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let is_live = dig_bool(&meta, &["isOnAir"]).or_else(|| dig_bool(&meta, &["stream_type"]));
    let mut info = InfoDict {
        id,
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("Dailymotion".to_owned()),
        extractor_key: Some("Dailymotion".to_owned()),
        description: dig_str(&meta, &["description"]).and_then(clean_html),
        duration: dig_f64(&meta, &["duration"]).filter(|d| *d > 0.0),
        uploader: dig_str(&meta, &["owner", "screenname"]).map(str::to_owned),
        uploader_id: dig_str(&meta, &["owner", "id"])
            .or_else(|| dig_str(&meta, &["screenname"]))
            .map(str::to_owned),
        view_count: dig_u64(&meta, &["views_total"]),
        like_count: dig_u64(&meta, &["likes_total"]),
        is_live,
        ext: Some("mp4".to_owned()),
        formats,
        subtitles,
        thumbnails,
        tags,
        ..InfoDict::default()
    };
    set_unix_timestamp(&mut info, dig_i64(&meta, &["created_time"]));
    if let Some(explicit) = dig_bool(&meta, &["explicit"]) {
        info.extra.insert(
            "age_limit".to_owned(),
            Value::Number((if explicit { 18 } else { 0 }).into()),
        );
    }
    Ok(info)
}

/// Parse a Dailymotion GraphQL playlist/user videos response into a playlist `InfoDict`.
pub fn parse_dailymotion_playlist(
    raw_json: &str,
    playlist_id: &str,
    extractor_key: &str,
    url: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, extractor_key)?;
    let container = dig(&root, &["data", "playlist"])
        .or_else(|| dig(&root, &["data", "user"]))
        .unwrap_or(&root);
    let title = dig_str(container, &["name"])
        .or_else(|| dig_str(container, &["screenname"]))
        .unwrap_or(playlist_id)
        .to_owned();

    let edges = dig(container, &["videos", "edges"])
        .and_then(Value::as_array)
        .or_else(|| dig(&root, &["list"]).and_then(Value::as_array));

    let mut entries = Vec::new();
    if let Some(arr) = edges {
        for edge in arr {
            let node = dig(edge, &["node"]).unwrap_or(edge);
            if let Some(xid) = dig_str(node, &["xid"]).or_else(|| dig_str(node, &["id"])) {
                entries.push(InfoDict {
                    id: xid.to_owned(),
                    title: dig_str(node, &["title"]).unwrap_or(xid).to_owned(),
                    url: Some(format!("https://www.dailymotion.com/video/{xid}")),
                    extractor_key: Some("Dailymotion".to_owned()),
                    duration: dig_f64(node, &["duration"]),
                    ..InfoDict::default()
                });
            }
        }
    }

    Ok(build_playlist_info(
        playlist_id.to_owned(),
        title,
        extractor_key,
        url,
        entries,
    ))
}

impl InfoExtractor for DailymotionIE {
    fn ie_key(&self) -> &'static str {
        "Dailymotion"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "Dailymotion")?;
        parse_dailymotion_metadata(raw, &id, Some(url))
    }
}

impl InfoExtractor for DailymotionPlaylistIE {
    fn ie_key(&self) -> &'static str {
        "DailymotionPlaylist"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "DailymotionPlaylist")?;
        parse_dailymotion_playlist(raw, &id, "DailymotionPlaylist", url)
    }
}

impl InfoExtractor for DailymotionUserIE {
    fn ie_key(&self) -> &'static str {
        "DailymotionUser"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "DailymotionUser")?;
        parse_dailymotion_playlist(raw, &id, "DailymotionUser", url)
    }
}
