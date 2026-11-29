//! TED extractors (`TedTalkIE`, `TedSeriesIE`, `TedPlaylistIE`, `TedEmbedIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    build_playlist_info, clean_html, dig, dig_f64, dig_id, dig_str, dig_u32, dig_u64, dig_url,
    extract_next_data, parse_json_value, set_iso8601_timestamp, simple_thumbnail,
};

static TED_TALK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://www\.ted\.com/talks(?:/lang/[^/#?]+)?/(?P<id>[\w-]+)")
        .expect("valid TedTalkIE regex")
});

static TED_SERIES_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://www\.ted\.com/series(?:/lang/[^/#?]+)?/(?P<id>[\w-]+)(?:#season_(?P<season>\d+))?",
    )
    .expect("valid TedSeriesIE regex")
});

static TED_PLAYLIST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://www\.ted\.com/playlists(?:/\d+)?(?:/lang/[^/#?]+)?/(?P<id>[\w-]+)")
        .expect("valid TedPlaylistIE regex")
});

static TED_EMBED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://embed(?:-ssl)?\.ted\.com/(?P<id>.+)").expect("valid TedEmbedIE regex")
});

/// TED Talk extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct TedTalkIE;

/// TED Series extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct TedSeriesIE;

/// TED Playlist extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct TedPlaylistIE;

/// TED Embed extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct TedEmbedIE;

impl TedTalkIE {
    pub fn extract_id(url: &str) -> Option<String> {
        TED_TALK_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl TedSeriesIE {
    pub fn extract_id(url: &str) -> Option<String> {
        TED_SERIES_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }

    pub fn extract_season(url: &str) -> Option<String> {
        TED_SERIES_RE
            .captures(url)
            .and_then(|c| c.name("season"))
            .map(|m| m.as_str().to_owned())
    }
}

impl TedPlaylistIE {
    pub fn extract_id(url: &str) -> Option<String> {
        TED_PLAYLIST_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl TedEmbedIE {
    pub fn extract_id(url: &str) -> Option<String> {
        TED_EMBED_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

fn load_next_or_json(ctx: &ExtractionContext, context: &str) -> Result<Value, ExtractorError> {
    if let Some(raw_json) = ctx.player_response_json.as_deref() {
        return parse_json_value(raw_json, context);
    }
    let webpage = ctx.webpage.as_deref().ok_or_else(|| {
        ExtractorError::MissingField(format!(
            "{context}: expected player_response_json or webpage in ExtractionContext"
        ))
    })?;
    if webpage.trim_start().starts_with('{') {
        parse_json_value(webpage, context)
    } else {
        extract_next_data(webpage, context)
    }
}

/// Parse a TED Talk `__NEXT_DATA__` or `videoData` JSON into an `InfoDict`.
pub fn parse_ted_talk(
    raw_or_html: &str,
    fallback_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = if raw_or_html.trim_start().starts_with('{') {
        parse_json_value(raw_or_html, "TedTalk")?
    } else {
        extract_next_data(raw_or_html, "TedTalk")?
    };

    let talk = dig(&root, &["props", "pageProps", "videoData"]).unwrap_or(&root);
    let video_id = dig_id(talk, &["id"]).unwrap_or_else(|| fallback_id.to_owned());
    let title = dig_str(talk, &["title"])
        .and_then(clean_html)
        .unwrap_or_else(|| video_id.clone());

    let player_data = dig(talk, &["videoPlayerData"]).unwrap_or(talk);
    let mut formats = Vec::new();

    if let Some(resources) = dig(player_data, &["resources"]).and_then(Value::as_object) {
        if let Some(hls_url) = resources.get("hls").and_then(|h| dig_url(h, &["stream"])) {
            formats.push(Format {
                format_id: "hls".to_owned(),
                url: hls_url,
                ext: "mp4".to_owned(),
                protocol: Some("m3u8_native".to_owned()),
                ..Format::default()
            });
        }
        if let Some(h264_list) = resources.get("h264").and_then(Value::as_array) {
            for res in h264_list {
                if let Some(file_url) = dig_url(res, &["file"]) {
                    let bitrate = dig_f64(res, &["bitrate"]);
                    let fmt_id = match bitrate {
                        Some(b) => format!("h264-{}k", b as u64),
                        None => "h264".to_owned(),
                    };
                    formats.push(Format {
                        format_id: fmt_id,
                        url: file_url,
                        ext: "mp4".to_owned(),
                        tbr: bitrate,
                        ..Format::default()
                    });
                }
            }
        }
        if let Some(rtmp_list) = resources.get("rtmp").and_then(Value::as_array)
            && let Some(streamer) = dig_str(talk, &["streamer"])
        {
            for res in rtmp_list {
                if let Some(file_path) = dig_str(res, &["file"]) {
                    let name = dig_str(res, &["name"]).unwrap_or("stream");
                    formats.push(Format {
                        format_id: format!("rtmp-{name}"),
                        url: format!("{streamer}/{file_path}"),
                        ext: "flv".to_owned(),
                        width: dig_u32(res, &["width"]),
                        height: dig_u32(res, &["height"]),
                        tbr: dig_f64(res, &["bitrate"]),
                        ..Format::default()
                    });
                }
            }
        }
    }

    if let Some(audio_url) = dig_url(talk, &["audioDownload"]) {
        formats.push(Format {
            format_id: "audio".to_owned(),
            url: audio_url,
            ext: "mp3".to_owned(),
            vcodec: Some("none".to_owned()),
            ..Format::default()
        });
    }

    let mut thumbnails = Vec::new();
    if let Some(thumb) = dig_url(player_data, &["thumb"]) {
        let trimmed = thumb.split('?').next().unwrap_or(&thumb).to_owned();
        thumbnails.push(simple_thumbnail(trimmed));
    }

    let tags = dig_str(player_data, &["targeting", "tag"])
        .map(|s| {
            s.split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let mut info = InfoDict {
        id: video_id,
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("TedTalk".to_owned()),
        extractor_key: Some("TedTalk".to_owned()),
        description: dig_str(talk, &["description"]).and_then(clean_html),
        uploader: dig_str(talk, &["presenterDisplayName"]).map(str::to_owned),
        duration: dig_f64(talk, &["duration"]),
        view_count: dig_u64(talk, &["viewedCount"]),
        ext: Some("mp4".to_owned()),
        thumbnails,
        tags,
        formats,
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut info, dig_str(talk, &["publishedAt"]));
    Ok(info)
}

fn parse_video_nodes(playlist: &Value) -> Vec<InfoDict> {
    dig(playlist, &["videos", "nodes"])
        .and_then(Value::as_array)
        .map(|nodes| {
            nodes
                .iter()
                .filter_map(|node| {
                    let canonical = dig_url(node, &["canonicalUrl"])?;
                    let id = TedTalkIE::extract_id(&canonical).unwrap_or_else(|| canonical.clone());
                    Some(InfoDict {
                        id,
                        title: dig_str(node, &["title"]).unwrap_or("").to_owned(),
                        url: Some(canonical.clone()),
                        webpage_url: Some(canonical),
                        extractor: Some("TedTalk".to_owned()),
                        extractor_key: Some("TedTalk".to_owned()),
                        ..InfoDict::default()
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Parse a TED Series `__NEXT_DATA__` / `pageProps` JSON into a playlist `InfoDict`.
pub fn parse_ted_series(
    root: &Value,
    fallback_id: &str,
    season_filter: Option<&str>,
    url: &str,
) -> InfoDict {
    let page_props = dig(root, &["props", "pageProps"]).unwrap_or(root);
    let series_id = dig_id(page_props, &["series", "id"]).unwrap_or_else(|| fallback_id.to_owned());
    let series_name = dig_str(page_props, &["series", "name"])
        .unwrap_or(fallback_id)
        .to_owned();

    let mut entries = Vec::new();
    if let Some(seasons) = dig(page_props, &["seasons"]).and_then(Value::as_array) {
        for s in seasons {
            if let Some(target) = season_filter {
                let sn = dig_id(s, &["seasonNumber"]);
                if sn.as_deref() != Some(target) {
                    continue;
                }
            }
            entries.extend(parse_video_nodes(s));
        }
    }

    let (id, title) = match season_filter {
        Some(season) => (
            format!("{series_id}_{season}"),
            format!("{series_name} Season {season}"),
        ),
        None => (series_id, series_name.clone()),
    };

    let mut info = build_playlist_info(id, title, "TedSeries", url, entries);
    info.extra
        .insert("series".to_owned(), Value::String(series_name));
    info
}

/// Parse a TED Playlist `__NEXT_DATA__` / `pageProps` JSON into a playlist `InfoDict`.
pub fn parse_ted_playlist(root: &Value, fallback_id: &str, url: &str) -> InfoDict {
    let playlist = dig(root, &["props", "pageProps", "playlist"])
        .or_else(|| dig(root, &["playlist"]))
        .unwrap_or(root);
    let id = dig_id(playlist, &["id"]).unwrap_or_else(|| fallback_id.to_owned());
    let title = dig_str(playlist, &["title"])
        .unwrap_or(fallback_id)
        .to_owned();
    let entries = parse_video_nodes(playlist);
    build_playlist_info(id, title, "TedPlaylist", url, entries)
}

impl InfoExtractor for TedTalkIE {
    fn ie_key(&self) -> &'static str {
        "TedTalk"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "TedTalkIE: expected player_response_json or webpage".to_owned(),
                )
            })?;
        parse_ted_talk(raw, &id, Some(url))
    }
}

impl InfoExtractor for TedSeriesIE {
    fn ie_key(&self) -> &'static str {
        "TedSeries"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let season = Self::extract_season(url);
        let root = load_next_or_json(ctx, "TedSeriesIE")?;
        Ok(parse_ted_series(&root, &id, season.as_deref(), url))
    }
}

impl InfoExtractor for TedPlaylistIE {
    fn ie_key(&self) -> &'static str {
        "TedPlaylist"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let root = load_next_or_json(ctx, "TedPlaylistIE")?;
        Ok(parse_ted_playlist(&root, &id, url))
    }
}

impl InfoExtractor for TedEmbedIE {
    fn ie_key(&self) -> &'static str {
        "TedEmbed"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "TedEmbedIE: expected player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_ted_talk(raw, &id, Some(url))?;
        info.extractor = Some("TedEmbed".to_owned());
        info.extractor_key = Some("TedEmbed".to_owned());
        Ok(info)
    }
}
