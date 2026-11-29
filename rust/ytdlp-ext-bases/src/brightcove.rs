//! Brightcove base and player extractors (`BrightcoveNewIE`, `BrightcoveLegacyIE`).
//!
//! Mirrors `yt_dlp/extractor/brightcove.py`.

use std::sync::LazyLock;

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::helpers::{
    clean_html, finalize_info, json_f64_scaled, json_str, json_u32, json_u64, mimetype2ext,
    parse_context_json, parse_iso8601, parse_query_params, url_or_none,
};

static BRIGHTCOVE_NEW_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://players\.brightcove\.net/(?P<account_id>\d+)/(?P<player_id>[^/]+)_(?P<embed>[^/]+)/index\.html\?.*(?P<content_type>video|playlist)Id=(?P<video_id>\d+|ref:[^&]+)",
    )
    .expect("valid BrightcoveNewIE regex")
});

static BRIGHTCOVE_LEGACY_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:https?://[^/]*brightcove\.com/(?:services|viewer).*?\?|brightcove:)(?P<query>.*)$",
    )
    .expect("valid BrightcoveLegacyIE regex")
});

static BRIGHTCOVE_EMBED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"<(?:iframe|video-js|video)\b[^>]*(?:src=["'](?P<src>https?://players\.brightcove\.net/[^"']+)["']|data-video-id=["'](?P<vid>\d+|ref:[^"']+)["'])"#,
    )
    .expect("valid Brightcove embed regex")
});

const COMMON_THUMB_RES: &[(u32, u32)] = &[
    (160, 90),
    (320, 180),
    (480, 720),
    (640, 360),
    (768, 432),
    (1024, 576),
    (1280, 720),
    (1366, 768),
    (1920, 1080),
];

/// Build the Brightcove Playback API v1 URL for a video or playlist.
pub fn brightcove_playback_api_url(
    account_id: &str,
    content_type: &str,
    video_id: &str,
    has_token: bool,
) -> String {
    let host = if has_token { "edge-auth" } else { "edge" };
    format!(
        "https://{host}.api.brightcove.com/playback/v1/accounts/{account_id}/{content_type}s/{video_id}"
    )
}

/// Extract Brightcove player embed URLs from an HTML webpage.
pub fn extract_brightcove_urls(webpage: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for caps in BRIGHTCOVE_EMBED_RE.captures_iter(webpage) {
        if let Some(src) = caps.name("src") {
            let u = src.as_str().to_owned();
            if !urls.contains(&u) {
                urls.push(u);
            }
        }
    }
    urls
}

/// Decode the publisher ID from a Brightcove Legacy `playerKey` (`...,<b64_pub_id>,...`).
pub fn decode_legacy_player_key(player_key: &str) -> Option<u64> {
    let enc_pub_id = player_key.split(',').nth(1)?;
    let normalized = enc_pub_id.replace(['~', '='], "");
    let bytes = URL_SAFE_NO_PAD.decode(normalized.as_bytes()).ok()?;
    if bytes.len() != 8 {
        return None;
    }
    let arr: [u8; 8] = bytes.try_into().ok()?;
    Some(u64::from_be_bytes(arr))
}

/// Parse Brightcove Playback API v1 JSON (`BrightcoveNewBaseIE._parse_brightcove_metadata`).
pub fn parse_brightcove_metadata(
    json_data: &Value,
    video_id: &str,
    headers: &IndexMap<String, String>,
) -> Result<InfoDict, ExtractorError> {
    let mut formats = Vec::new();
    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();

    let mut clean_headers = headers.clone();
    clean_headers.shift_remove("Authorization");

    if let Some(sources) = json_data.get("sources").and_then(|v| v.as_array()) {
        for source in sources {
            let container = source.get("container").and_then(json_str);
            let mime = source.get("type").and_then(json_str);
            let ext = mimetype2ext(mime.as_deref());
            let src = source
                .get("src")
                .and_then(json_str)
                .and_then(|s| url_or_none(Some(&s)));
            let streaming_src = source
                .get("streaming_src")
                .and_then(json_str)
                .and_then(|s| url_or_none(Some(&s)));
            let stream_name = source.get("stream_name").and_then(json_str);
            let app_name = source.get("app_name").and_then(json_str);

            let has_drm = container.as_deref() == Some("WVM")
                || source.get("key_systems").is_some_and(|v| !v.is_null())
                || ext.as_deref() == Some("ism");

            if ext.as_deref() == Some("m3u8") || container.as_deref() == Some("M2TS") {
                let Some(manifest_url) = src else { continue };
                formats.push(Format {
                    format_id: "hls".to_owned(),
                    url: manifest_url,
                    ext: "mp4".to_owned(),
                    protocol: Some("m3u8_native".to_owned()),
                    container,
                    has_drm,
                    http_headers: clean_headers.clone(),
                    ..Format::default()
                });
            } else if ext.as_deref() == Some("mpd") {
                let Some(manifest_url) = src else { continue };
                formats.push(Format {
                    format_id: "dash".to_owned(),
                    url: manifest_url,
                    ext: "mp4".to_owned(),
                    protocol: Some("http_dash_segments".to_owned()),
                    container,
                    has_drm,
                    http_headers: clean_headers.clone(),
                    ..Format::default()
                });
            } else {
                let has_rtmp = stream_name.is_some() && app_name.is_some();
                if src.is_none() && streaming_src.is_none() && !has_rtmp {
                    continue;
                }
                let tbr = source
                    .get("avg_bitrate")
                    .and_then(|v| json_f64_scaled(v, 1000.0));
                let height = source.get("height").and_then(json_u32);
                let width = source.get("width").and_then(json_u32);
                let format_ext = ext
                    .or_else(|| container.as_ref().map(|c| c.to_ascii_lowercase()))
                    .unwrap_or_else(|| "mp4".to_owned());

                let (vcodec, eff_width, eff_height) = if width == Some(0) && height == Some(0) {
                    (Some("none".to_owned()), None, None)
                } else {
                    (source.get("codec").and_then(json_str), width, height)
                };

                let build_id = |kind: &str| {
                    let mut parts = vec![kind.to_owned()];
                    if let Some(b) = tbr {
                        parts.push(format!("{}k", b as u64));
                    }
                    if let Some(h) = height {
                        parts.push(format!("{h}p"));
                    }
                    parts.join("-")
                };

                let (url, format_id, source_preference, protocol) = if let Some(u) = src {
                    (u, build_id("http"), Some(0), None)
                } else if let Some(u) = streaming_src {
                    (u, build_id("http-streaming"), Some(-1), None)
                } else {
                    (
                        app_name.unwrap_or_default(),
                        build_id("rtmp"),
                        None,
                        Some("rtmp".to_owned()),
                    )
                };

                formats.push(Format {
                    format_id,
                    url,
                    ext: format_ext,
                    tbr,
                    filesize: source.get("size").and_then(json_u64),
                    container,
                    width: eff_width,
                    height: eff_height,
                    vcodec,
                    source_preference,
                    protocol,
                    has_drm,
                    http_headers: clean_headers.clone(),
                    ..Format::default()
                });
            }
        }
    }

    if formats.is_empty()
        && let Some(errors) = json_data.get("errors").and_then(|v| v.as_array())
        && let Some(err) = errors.first()
    {
        let msg = err
            .get("message")
            .and_then(json_str)
            .or_else(|| err.get("error_subcode").and_then(json_str))
            .or_else(|| err.get("error_code").and_then(json_str))
            .unwrap_or_else(|| "Brightcove API error".to_owned());
        return Err(ExtractorError::extractor(msg, true));
    }

    if let Some(tracks) = json_data.get("text_tracks").and_then(|v| v.as_array()) {
        for track in tracks {
            if track.get("kind").and_then(json_str).as_deref() != Some("captions") {
                continue;
            }
            let Some(track_url) = track
                .get("src")
                .and_then(json_str)
                .and_then(|s| url_or_none(Some(&s)))
            else {
                continue;
            };
            let lang = track
                .get("srclang")
                .and_then(json_str)
                .or_else(|| track.get("label").and_then(json_str))
                .unwrap_or_else(|| "en".to_owned())
                .to_ascii_lowercase();
            subtitles.entry(lang).or_default().push(Subtitle {
                url: Some(track_url),
                ext: "vtt".to_owned(),
                ..Subtitle::default()
            });
        }
    }

    let duration = json_data
        .get("duration")
        .and_then(|v| json_f64_scaled(v, 1000.0));
    let is_live = duration.map(|d| d <= 0.0);

    let thumb_base = json_data
        .get("poster")
        .and_then(json_str)
        .or_else(|| json_data.get("thumbnail").and_then(json_str));
    let res_re = Regex::new(r"\d+x\d+").expect("valid res regex");
    let thumbnails = if let Some(base) = thumb_base {
        COMMON_THUMB_RES
            .iter()
            .map(|&(w, h)| Thumbnail {
                url: res_re.replace(&base, format!("{w}x{h}")).into_owned(),
                width: Some(w),
                height: Some(h),
                ..Thumbnail::default()
            })
            .collect()
    } else {
        Vec::new()
    };

    let title = json_data
        .get("name")
        .and_then(json_str)
        .map(|s| clean_html(&s))
        .unwrap_or_else(|| video_id.to_owned());
    let description = json_data
        .get("description")
        .and_then(json_str)
        .map(|s| clean_html(&s));
    let tags = json_data
        .get("tags")
        .and_then(|v| v.as_array())
        .map(|arr| arr.iter().filter_map(json_str).collect())
        .unwrap_or_default();
    let timestamp = json_data
        .get("published_at")
        .and_then(json_str)
        .and_then(|s| parse_iso8601(&s));
    let uploader_id = json_data.get("account_id").and_then(json_str);

    Ok(InfoDict {
        id: video_id.to_owned(),
        title,
        description,
        uploader_id,
        duration,
        timestamp,
        is_live,
        formats,
        subtitles,
        thumbnails,
        tags,
        ..InfoDict::default()
    })
}

/// Extractor for `players.brightcove.net` (`BrightcoveNewIE`).
#[derive(Debug, Default, Clone, Copy)]
pub struct BrightcoveNewIe;

impl BrightcoveNewIe {
    pub fn new() -> Self {
        Self
    }

    /// Match a Brightcove New player URL and return `(account_id, player_id, embed, content_type, video_id)`.
    pub fn match_url(url: &str) -> Option<(String, String, String, String, String)> {
        let caps = BRIGHTCOVE_NEW_URL_RE.captures(url)?;
        Some((
            caps["account_id"].to_owned(),
            caps["player_id"].to_owned(),
            caps["embed"].to_owned(),
            caps["content_type"].to_owned(),
            caps["video_id"].to_owned(),
        ))
    }
}

impl InfoExtractor for BrightcoveNewIe {
    fn ie_key(&self) -> &'static str {
        "brightcove:new"
    }

    fn suitable(&self, url: &str) -> bool {
        BRIGHTCOVE_NEW_URL_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (_account_id, _player_id, _embed, content_type, video_id) =
            Self::match_url(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_data = parse_context_json(ctx, "Brightcove Playback API")?;

        if content_type == "playlist" {
            let mut info = InfoDict {
                id: json_data
                    .get("id")
                    .and_then(json_str)
                    .unwrap_or_else(|| video_id.clone()),
                title: json_data
                    .get("name")
                    .and_then(json_str)
                    .unwrap_or_else(|| video_id.clone()),
                description: json_data.get("description").and_then(json_str),
                ..InfoDict::default()
            };
            if let Some(videos) = json_data.get("videos").and_then(|v| v.as_array()) {
                info.extra
                    .insert("entries_count".to_owned(), Value::from(videos.len() as u64));
                if let Some(first) = videos.first() {
                    let first_id = first
                        .get("id")
                        .and_then(json_str)
                        .unwrap_or_else(|| video_id.clone());
                    let parsed = parse_brightcove_metadata(first, &first_id, &IndexMap::new())?;
                    info.formats = parsed.formats;
                    info.subtitles = parsed.subtitles;
                    info.thumbnails = parsed.thumbnails;
                }
            }
            return Ok(finalize_info(info, self.ie_key(), url));
        }

        let info = parse_brightcove_metadata(&json_data, &video_id, &IndexMap::new())?;
        Ok(finalize_info(info, self.ie_key(), url))
    }
}

/// Extractor for legacy `brightcove.com/services` and `brightcove:...` URLs (`BrightcoveLegacyIE`).
#[derive(Debug, Default, Clone, Copy)]
pub struct BrightcoveLegacyIe;

impl BrightcoveLegacyIe {
    pub fn new() -> Self {
        Self
    }

    /// Resolve a legacy Brightcove URL into `(video_id, brightcove_new_url)` when possible.
    pub fn resolve_to_new_url(url: &str) -> Option<(String, String)> {
        let normalized = Regex::new(r"([?&])(?:videoI[dD]|idVideo|bctid)=")
            .expect("valid param regex")
            .replace_all(url, "${1}@videoPlayer=");
        let normalized = normalized.replace("bckey=", "playerKey=");
        let caps = BRIGHTCOVE_LEGACY_URL_RE.captures(&normalized)?;
        let query_str = format!("?{}", &caps["query"]);
        let params = parse_query_params(&query_str);
        let video_id = params.get("@videoPlayer")?.clone();
        let publisher_id = params
            .get("publisherId")
            .filter(|p| p.chars().all(|c| c.is_ascii_digit()))
            .cloned()
            .or_else(|| {
                params
                    .get("playerKey")
                    .and_then(|pk| decode_legacy_player_key(pk))
                    .map(|id| id.to_string())
            })?;
        let new_url = format!(
            "https://players.brightcove.net/{publisher_id}/default_default/index.html?videoId={video_id}"
        );
        Some((video_id, new_url))
    }
}

impl InfoExtractor for BrightcoveLegacyIe {
    fn ie_key(&self) -> &'static str {
        "brightcove:legacy"
    }

    fn suitable(&self, url: &str) -> bool {
        BRIGHTCOVE_LEGACY_URL_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        if !self.suitable(url) {
            return Err(ExtractorError::UnsupportedUrl(url.to_owned()));
        }
        let (video_id, new_url) = Self::resolve_to_new_url(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;

        if ctx.player_response_json.is_some() || ctx.webpage.is_some() {
            let json_data = parse_context_json(ctx, "Brightcove Legacy Playback API")?;
            let mut info = parse_brightcove_metadata(&json_data, &video_id, &IndexMap::new())?;
            info.extra
                .insert("resolved_url".to_owned(), Value::String(new_url));
            return Ok(finalize_info(info, self.ie_key(), url));
        }

        let info = InfoDict {
            id: video_id.clone(),
            title: video_id,
            url: Some(new_url),
            ..InfoDict::default()
        };
        Ok(finalize_info(info, self.ie_key(), url))
    }
}
