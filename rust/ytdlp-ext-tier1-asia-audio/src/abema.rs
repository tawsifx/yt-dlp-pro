//! AbemaTV extractors (`AbemaTVIE`, `AbemaTVTitleIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    build_playlist_info, clean_html, dig, dig_bool, dig_str, dig_u64, dig_url, parse_json_value,
    require_json_from_ctx, simple_thumbnail,
};

static ABEMA_VIDEO_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://abema\.tv/(?P<type>now-on-air|video/episode|channels/.+?/slots)/(?P<id>[^?/]+)",
    )
    .expect("valid AbemaTVIE regex")
});

static ABEMA_TITLE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://abema\.tv/video/title/(?P<id>[^?/#]+)/?(?:\?(?:[^#]+&)?s=(?P<season>[^&#]+))?",
    )
    .expect("valid AbemaTVTitleIE regex")
});

/// AbemaTV episode / slot / live channel extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct AbemaTVIE;

/// AbemaTV series/title playlist extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct AbemaTVTitleIE;

impl AbemaTVIE {
    pub fn extract_id(url: &str) -> Option<String> {
        ABEMA_VIDEO_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }

    pub fn extract_type_and_id(url: &str) -> Option<(String, String)> {
        let caps = ABEMA_VIDEO_RE.captures(url)?;
        let kind = caps.name("type")?.as_str();
        let last_segment = kind.rsplit('/').next().unwrap_or(kind);
        let id = caps.name("id")?.as_str();
        Some((last_segment.to_owned(), id.to_owned()))
    }
}

impl AbemaTVTitleIE {
    pub fn extract_id(url: &str) -> Option<String> {
        ABEMA_TITLE_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

/// Parse an AbemaTV API JSON (`programs/{id}`, `media/slots/{id}`, or `channels`) into an `InfoDict`.
pub fn parse_abema_video(
    raw_json: &str,
    video_type: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let data = parse_json_value(raw_json, "AbemaTV")?;

    let (title, description, m3u8_url, is_live) = match video_type {
        "now-on-air" => {
            let channels = dig(&data, &["channels"])
                .and_then(Value::as_array)
                .ok_or_else(|| ExtractorError::MissingField("channels".to_owned()))?;
            let ch = channels
                .iter()
                .find(|c| dig_str(c, &["id"]) == Some(video_id))
                .ok_or_else(|| {
                    ExtractorError::extractor(
                        format!("Cannot find on-air {video_id} channel."),
                        true,
                    )
                })?;
            let hls = dig_url(ch, &["playback", "hls"])
                .ok_or_else(|| ExtractorError::MissingField("playback.hls".to_owned()))?;
            let name = dig_str(ch, &["name"]).unwrap_or(video_id).to_owned();
            (name, None, hls, true)
        }
        "slots" => {
            let title = dig_str(&data, &["slot", "title"])
                .and_then(clean_html)
                .unwrap_or_else(|| video_id.to_owned());
            let desc = dig_str(&data, &["slot", "content"]).and_then(clean_html);
            let hls = format!("https://vod-abematv.akamaized.net/slot/{video_id}/playlist.m3u8");
            (title, desc, hls, false)
        }
        _ => {
            let title = dig_str(&data, &["episode", "title"])
                .and_then(clean_html)
                .unwrap_or_else(|| video_id.to_owned());
            let desc = dig_str(&data, &["episode", "content"]).and_then(clean_html);
            let hls = format!("https://vod-abematv.akamaized.net/program/{video_id}/playlist.m3u8");
            (title, desc, hls, false)
        }
    };

    let mut thumbnails = Vec::new();
    if let Some(thumb) =
        dig_url(&data, &["episode", "thumbImg"]).or_else(|| dig_url(&data, &["slot", "thumbImg"]))
    {
        thumbnails.push(simple_thumbnail(thumb));
    }

    let mut info = InfoDict {
        id: video_id.to_owned(),
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("AbemaTV".to_owned()),
        extractor_key: Some("AbemaTV".to_owned()),
        description,
        is_live: Some(is_live),
        live_status: Some(if is_live { "is_live" } else { "not_live" }.to_owned()),
        ext: Some("mp4".to_owned()),
        thumbnails,
        formats: vec![Format {
            format_id: "hls".to_owned(),
            url: m3u8_url,
            ext: "mp4".to_owned(),
            protocol: Some("m3u8_native".to_owned()),
            ..Format::default()
        }],
        ..InfoDict::default()
    };

    if let Some(series) = dig_str(&data, &["series", "title"]) {
        info.extra
            .insert("series".to_owned(), Value::String(series.to_owned()));
    }
    if let Some(season_num) = dig_u64(&data, &["season", "sequence"]) {
        info.extra
            .insert("season_number".to_owned(), Value::Number(season_num.into()));
    }
    if let Some(ep_num) = dig_u64(&data, &["episode", "number"]) {
        info.extra
            .insert("episode_number".to_owned(), Value::Number(ep_num.into()));
    }
    if video_type == "episode"
        && let Some(is_free) = dig_bool(&data, &["label", "free"])
    {
        info.extra.insert(
            "availability".to_owned(),
            Value::String(if is_free { "public" } else { "premium_only" }.to_owned()),
        );
    }

    Ok(info)
}

/// Parse an AbemaTV title/series JSON (`video/series/{id}` + `programs`) into a playlist `InfoDict`.
pub fn parse_abema_title(
    raw_json: &str,
    title_id: &str,
    url: &str,
) -> Result<InfoDict, ExtractorError> {
    let data = parse_json_value(raw_json, "AbemaTVTitle")?;
    let title = dig_str(&data, &["title"])
        .or_else(|| dig_str(&data, &["series", "title"]))
        .and_then(clean_html)
        .unwrap_or_else(|| title_id.to_owned());

    let programs = dig(&data, &["programs"])
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut entries = Vec::new();
    for prog in programs {
        if let Some(ep_id) = dig_str(prog, &["id"]) {
            let ep_url = format!("https://abema.tv/video/episode/{ep_id}");
            let ep_title = dig_str(prog, &["episode", "title"])
                .or_else(|| dig_str(prog, &["title"]))
                .unwrap_or(ep_id)
                .to_owned();
            entries.push(InfoDict {
                id: ep_id.to_owned(),
                title: ep_title,
                url: Some(ep_url.clone()),
                webpage_url: Some(ep_url),
                extractor: Some("AbemaTV".to_owned()),
                extractor_key: Some("AbemaTV".to_owned()),
                ..InfoDict::default()
            });
        }
    }

    let mut info = build_playlist_info(title_id.to_owned(), title, "AbemaTVTitle", url, entries);
    info.description = dig_str(&data, &["content"])
        .or_else(|| dig_str(&data, &["series", "content"]))
        .and_then(clean_html);
    Ok(info)
}

impl InfoExtractor for AbemaTVIE {
    fn ie_key(&self) -> &'static str {
        "AbemaTV"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (video_type, video_id) = Self::extract_type_and_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "AbemaTVIE")?;
        parse_abema_video(raw, &video_type, &video_id, Some(url))
    }
}

impl InfoExtractor for AbemaTVTitleIE {
    fn ie_key(&self) -> &'static str {
        "AbemaTVTitle"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "AbemaTVTitleIE")?;
        parse_abema_title(raw, &id, url)
    }
}
