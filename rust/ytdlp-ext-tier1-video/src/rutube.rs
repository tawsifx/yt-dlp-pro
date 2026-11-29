//! Rutube extractors (`RutubeIE`, `RutubeChannelIE`, `RutubeEmbedIE`, `RutubePlaylistIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    build_playlist_info, dig, dig_bool, dig_f64, dig_id, dig_str, dig_u64, dig_url, make_subtitle,
    parse_json_value, require_json_from_ctx, set_iso8601_timestamp, simple_thumbnail, url_ext,
};

static RUTUBE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://rutube\.ru/(?:(?:live/)?video(?:/private)?|(?:play/)?embed)/(?P<id>[\da-z]{32})",
    )
    .expect("valid RutubeIE regex")
});

static RUTUBE_EMBED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://rutube\.ru/(?:video|play)/embed/(?P<id>[0-9]+)(?:[?#/]|$)")
        .expect("valid RutubeEmbedIE regex")
});

static RUTUBE_PLAYLIST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://rutube\.ru/plst/(?P<id>\d+)").expect("valid RutubePlaylistIE regex")
});

static RUTUBE_CHANNEL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://rutube\.ru/(?:channel/(?P<id>\d+)|u/(?P<slug>\w+))(?:/(?P<section>videos|shorts|playlists))?",
    )
    .expect("valid RutubeChannelIE regex")
});

/// Rutube video extractor (`rutube`).
#[derive(Debug, Default, Clone, Copy)]
pub struct RutubeIE;

/// Rutube numeric embed extractor (`rutube:embed`).
#[derive(Debug, Default, Clone, Copy)]
pub struct RutubeEmbedIE;

/// Rutube playlist extractor (`rutube:playlist`).
#[derive(Debug, Default, Clone, Copy)]
pub struct RutubePlaylistIE;

/// Rutube channel extractor (`rutube:channel`).
#[derive(Debug, Default, Clone, Copy)]
pub struct RutubeChannelIE;

impl RutubeIE {
    pub fn extract_id(url: &str) -> Option<String> {
        RUTUBE_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl RutubeEmbedIE {
    pub fn extract_id(url: &str) -> Option<String> {
        RUTUBE_EMBED_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl RutubePlaylistIE {
    pub fn extract_id(url: &str) -> Option<String> {
        RUTUBE_PLAYLIST_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl RutubeChannelIE {
    pub fn extract_id(url: &str) -> Option<String> {
        let caps = RUTUBE_CHANNEL_RE.captures(url)?;
        if caps.name("section").map(|m| m.as_str()) == Some("playlists") {
            return None;
        }
        let base = caps
            .name("id")
            .or_else(|| caps.name("slug"))
            .map(|m| m.as_str())?;
        if let Some(section) = caps.name("section").map(|m| m.as_str()) {
            Some(format!("{base}_{section}"))
        } else {
            Some(base.to_owned())
        }
    }
}

/// Parse Rutube `api/video/<id>/` + optional `api/play/options/<id>/` JSON into an `InfoDict`.
pub fn parse_rutube_video(
    raw_json: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let data = parse_json_value(raw_json, "Rutube video JSON")?;

    let id = dig_id(&data, &["id"]).unwrap_or_else(|| video_id.to_owned());
    let title = dig_str(&data, &["title"])
        .map(str::to_owned)
        .ok_or_else(|| ExtractorError::MissingField("title".to_owned()))?;

    let description = dig_str(&data, &["description"]).map(str::to_owned);
    let duration = dig_f64(&data, &["duration"]);
    let uploader = dig_str(&data, &["author", "name"]).map(str::to_owned);
    let uploader_id = dig_id(&data, &["author", "id"]);
    let view_count = dig_u64(&data, &["hits"]);
    let is_live = dig_bool(&data, &["is_livestream"]);
    let categories = dig_str(&data, &["category", "name"])
        .map(|c| vec![c.to_owned()])
        .unwrap_or_default();

    let mut thumbnails = Vec::new();
    if let Some(t_url) = dig_url(&data, &["thumbnail_url"]) {
        thumbnails.push(simple_thumbnail(t_url));
    }

    let mut formats = Vec::new();
    if let Some(balancer) = dig(&data, &["video_balancer"]).and_then(Value::as_object) {
        for (format_id, val) in balancer {
            if let Some(f_url) = val.as_str().and_then(crate::common::clean_url) {
                let ext = url_ext(&f_url).unwrap_or_else(|| "mp4".to_owned());
                let protocol = if ext == "m3u8" {
                    Some("m3u8_native".to_owned())
                } else {
                    None
                };
                formats.push(Format {
                    format_id: format_id.clone(),
                    url: f_url,
                    ext: if ext == "m3u8" { "mp4".to_owned() } else { ext },
                    protocol,
                    ..Format::default()
                });
            }
        }
    }
    if let Some(hls_arr) = dig(&data, &["live_streams", "hls"]).and_then(Value::as_array) {
        for item in hls_arr {
            if let Some(hls_url) = dig_url(item, &["url"]) {
                formats.push(Format {
                    format_id: "hls".to_owned(),
                    url: hls_url,
                    ext: "mp4".to_owned(),
                    protocol: Some("m3u8_native".to_owned()),
                    ..Format::default()
                });
            }
        }
    }

    let mut info = InfoDict {
        id: id.clone(),
        title,
        webpage_url: Some(
            url.map(str::to_owned)
                .unwrap_or_else(|| format!("https://rutube.ru/video/{id}/")),
        ),
        extractor: Some("rutube".to_owned()),
        extractor_key: Some("Rutube".to_owned()),
        description,
        duration,
        uploader,
        uploader_id,
        view_count,
        is_live,
        live_status: is_live.map(|l| if l { "is_live" } else { "not_live" }.to_owned()),
        categories,
        ext: Some("mp4".to_owned()),
        formats,
        thumbnails,
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut info, dig_str(&data, &["created_ts"]));

    if let Some(captions) = dig(&data, &["captions"]).and_then(Value::as_array) {
        for cap in captions {
            if let Some(file_url) = dig_url(cap, &["file"]) {
                let lang = dig_str(cap, &["code"]).unwrap_or("ru").to_owned();
                let name = dig_str(cap, &["langTitle"]).map(str::to_owned);
                let ext = url_ext(&file_url).unwrap_or_else(|| "vtt".to_owned());
                info.subtitles
                    .entry(lang)
                    .or_default()
                    .push(make_subtitle(file_url, ext, name));
            }
        }
    }

    Ok(info)
}

/// Parse Rutube playlist/channel API JSON (`results[]`) into a playlist `InfoDict`.
pub fn parse_rutube_playlist(
    raw_json: &str,
    list_id: &str,
    extractor_key: &str,
    ie_name: &str,
    url: &str,
) -> Result<InfoDict, ExtractorError> {
    let data = parse_json_value(raw_json, "Rutube playlist JSON")?;
    let results = dig(&data, &["results"])
        .and_then(Value::as_array)
        .ok_or_else(|| ExtractorError::MissingField("results".to_owned()))?;

    let mut entries = Vec::new();
    for item in results {
        let Some(vid) = dig_id(item, &["id"]) else {
            continue;
        };
        let title = dig_str(item, &["title"])
            .map(str::to_owned)
            .unwrap_or_else(|| vid.clone());
        let video_url = dig_url(item, &["video_url"])
            .unwrap_or_else(|| format!("https://rutube.ru/video/{vid}/"));
        let mut entry = InfoDict {
            id: vid,
            title,
            url: Some(video_url.clone()),
            webpage_url: Some(video_url),
            extractor: Some("rutube".to_owned()),
            extractor_key: Some("Rutube".to_owned()),
            duration: dig_f64(item, &["duration"]),
            uploader: dig_str(item, &["author", "name"]).map(str::to_owned),
            uploader_id: dig_id(item, &["author", "id"]),
            view_count: dig_u64(item, &["hits"]),
            ..InfoDict::default()
        };
        if let Some(t_url) = dig_url(item, &["thumbnail_url"]) {
            entry.thumbnails.push(simple_thumbnail(t_url));
        }
        entries.push(entry);
    }

    let title = dig_str(&data, &["title"])
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Rutube {list_id}"));
    let mut info = build_playlist_info(list_id.to_owned(), title, extractor_key, url, entries);
    info.extractor = Some(ie_name.to_owned());
    Ok(info)
}

impl InfoExtractor for RutubeIE {
    fn ie_key(&self) -> &'static str {
        "rutube"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "RutubeIE")?;
        parse_rutube_video(raw, &video_id, Some(url))
    }
}

impl InfoExtractor for RutubeEmbedIE {
    fn ie_key(&self) -> &'static str {
        "rutube:embed"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "RutubeEmbedIE")?;
        let mut info = parse_rutube_video(raw, &video_id, Some(url))?;
        info.extractor = Some("rutube:embed".to_owned());
        info.extractor_key = Some("RutubeEmbed".to_owned());
        Ok(info)
    }
}

impl InfoExtractor for RutubePlaylistIE {
    fn ie_key(&self) -> &'static str {
        "rutube:playlist"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let list_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "RutubePlaylistIE")?;
        parse_rutube_playlist(raw, &list_id, "RutubePlaylist", "rutube:playlist", url)
    }
}

impl InfoExtractor for RutubeChannelIE {
    fn ie_key(&self) -> &'static str {
        "rutube:channel"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let channel_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "RutubeChannelIE")?;
        parse_rutube_playlist(raw, &channel_id, "RutubeChannel", "rutube:channel", url)
    }
}
