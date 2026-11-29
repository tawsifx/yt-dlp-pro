//! SoundCloud extractors (`SoundcloudIE`, `SoundcloudSetIE`,
//! `SoundcloudUserIE`, `SoundcloudTrackStationIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Thumbnail,
};

use crate::common::{
    build_playlist_info, dig, dig_f64, dig_id, dig_str, dig_u64, dig_url, parse_json_value,
    require_json_from_ctx, set_iso8601_timestamp, simple_thumbnail,
};

static SC_TRACK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)^(?:https?://)?
        (?:
            (?:www\.|m\.)?soundcloud\.com/
                (?P<uploader>[\w\d-]+)/
                (?P<title>[\w\d-]+)
                (?:/(?P<token>[^?]+?))?
                (?:[?].*)?$
            |api(?:-v2)?\.soundcloud\.com/tracks/(?:soundcloud(?:%3A|:)tracks(?:%3A)?)?(?P<track_id>\d+)
                (?:/?\?secret_token=(?P<secret_token>[^&]+))?
        )",
    )
    .expect("valid SoundcloudIE regex")
});

static SC_SET_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:(?:www|m)\.)?soundcloud\.com/(?P<uploader>[\w\d-]+)/sets/(?P<slug_title>[:\w\d-]+)(?:/(?P<token>[^?/]+))?",
    )
    .expect("valid SoundcloudSetIE regex")
});

static SC_USER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)^https?://
        (?:www\.|m\.)?soundcloud\.com/
        (?P<id>[^/?\#&]+)
        (?:/(?P<rsc>tracks|albums|sets|reposts|likes|spotlight|comments))?
        /?(?:[?\#].*)?$",
    )
    .expect("valid SoundcloudUserIE regex")
});

static SC_STATION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:(?:www|m)\.)?soundcloud\.com/stations/track/[^/]+/(?P<id>[^/?#&]+)")
        .expect("valid SoundcloudTrackStationIE regex")
});

static SC_ABR_PRESET_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\d+)k$").expect("valid abr preset regex"));
static SC_ABR_URL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\.(\d+)\.(?:opus|mp3)[/?]").expect("valid abr url regex"));
static SC_IMAGE_REPL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"-(?:large|t500x500)\.(?P<ext>jpg|png)").expect("valid image regex")
});

/// SoundCloud single track extractor (`soundcloud`).
#[derive(Debug, Default, Clone, Copy)]
pub struct SoundcloudIE;

/// SoundCloud set/playlist extractor (`soundcloud:set`).
#[derive(Debug, Default, Clone, Copy)]
pub struct SoundcloudSetIE;

/// SoundCloud user profile/tab extractor (`soundcloud:user`).
#[derive(Debug, Default, Clone, Copy)]
pub struct SoundcloudUserIE;

/// SoundCloud track station extractor (`soundcloud:trackstation`).
#[derive(Debug, Default, Clone, Copy)]
pub struct SoundcloudTrackStationIE;

impl SoundcloudIE {
    pub fn extract_id(url: &str) -> Option<String> {
        if SoundcloudSetIE::extract_id(url).is_some()
            || SoundcloudTrackStationIE::extract_id(url).is_some()
        {
            return None;
        }
        let caps = SC_TRACK_RE.captures(url)?;
        if let Some(tid) = caps.name("track_id") {
            return Some(tid.as_str().to_owned());
        }
        let uploader = caps.name("uploader")?.as_str();
        let title = caps.name("title")?.as_str();
        if uploader == "stations" && title == "track" {
            return None;
        }
        if matches!(
            title,
            "tracks" | "albums" | "sets" | "reposts" | "likes" | "spotlight" | "comments"
        ) {
            return None;
        }
        if let Some(tok) = caps.name("token").map(|m| m.as_str())
            && matches!(tok, "albums" | "sets" | "recommended")
        {
            return None;
        }
        Some(format!("{uploader}/{title}"))
    }
}

impl SoundcloudSetIE {
    pub fn extract_id(url: &str) -> Option<String> {
        let caps = SC_SET_RE.captures(url)?;
        let uploader = caps.name("uploader")?.as_str();
        let slug = caps.name("slug_title")?.as_str();
        Some(format!("{uploader}/sets/{slug}"))
    }
}

impl SoundcloudUserIE {
    pub fn extract_id(url: &str) -> Option<String> {
        if SoundcloudSetIE::extract_id(url).is_some()
            || SoundcloudTrackStationIE::extract_id(url).is_some()
        {
            return None;
        }
        let caps = SC_USER_RE.captures(url)?;
        let user = caps.name("id")?.as_str();
        if matches!(
            user,
            "tracks"
                | "albums"
                | "sets"
                | "reposts"
                | "likes"
                | "spotlight"
                | "comments"
                | "stations"
                | "discover"
                | "stream"
                | "upload"
                | "search"
                | "charts"
                | "people"
                | "pages"
                | "terms-of-use"
                | "imprint"
        ) {
            return None;
        }
        let rsc = caps.name("rsc").map(|m| m.as_str()).unwrap_or("all");
        Some(format!("{user}/{rsc}"))
    }
}

impl SoundcloudTrackStationIE {
    pub fn extract_id(url: &str) -> Option<String> {
        SC_STATION_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

fn extract_sc_thumbnails(info: &Value) -> Vec<Thumbnail> {
    let artwork = dig_url(info, &["artwork_url"]);
    let base_url = artwork
        .clone()
        .or_else(|| dig_url(info, &["user", "avatar_url"]));
    let Some(thumb_url) = base_url else {
        return Vec::new();
    };

    if let Some(caps) = SC_IMAGE_REPL_RE.captures(&thumb_url) {
        let orig_ext = caps.name("ext").map(|m| m.as_str()).unwrap_or("jpg");
        let sizes: &[(&str, Option<u32>)] = &[
            ("mini", Some(16)),
            ("tiny", Some(if artwork.is_some() { 20 } else { 18 })),
            ("small", Some(32)),
            ("badge", Some(47)),
            ("t67x67", Some(67)),
            ("large", Some(100)),
            ("t300x300", Some(300)),
            ("crop", Some(400)),
            ("t500x500", Some(500)),
            ("original", None),
        ];
        sizes
            .iter()
            .map(|&(id, size)| {
                let ext = if id == "original" { orig_ext } else { "jpg" };
                let url = SC_IMAGE_REPL_RE
                    .replace(&thumb_url, format!("-{id}.{ext}"))
                    .into_owned();
                Thumbnail {
                    id: Some(id.to_owned()),
                    url,
                    width: size,
                    height: size,
                    preference: (id == "original").then_some(10),
                    ..Thumbnail::default()
                }
            })
            .collect()
    } else {
        vec![simple_thumbnail(thumb_url)]
    }
}

/// Parse a SoundCloud v2 track JSON object into an `InfoDict`.
pub fn parse_soundcloud_track(
    raw_json: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let info = parse_json_value(raw_json, "Soundcloud track")?;
    let track_id =
        dig_id(&info, &["id"]).ok_or_else(|| ExtractorError::MissingField("id".to_owned()))?;
    let title = dig_str(&info, &["title"]).unwrap_or(&track_id).to_owned();

    let mut formats = Vec::new();
    if let Some(transcodings) = dig(&info, &["media", "transcodings"]).and_then(Value::as_array) {
        for t in transcodings {
            let Some(format_url) = dig_url(t, &["url"]) else {
                continue;
            };
            let protocol_str = dig_str(t, &["format", "protocol"]).unwrap_or("http");
            if protocol_str.contains("encrypted") {
                continue;
            }
            let mime = dig_str(t, &["format", "mime_type"]).unwrap_or("");
            let preset = dig_str(t, &["preset"]).unwrap_or("mp3");
            let ext = if mime.contains("ogg") || preset.contains("opus") {
                "opus"
            } else if mime.contains("mp4") || mime.contains("aac") || preset.contains("aac") {
                "m4a"
            } else {
                "mp3"
            };
            let codec = if preset.contains("opus") {
                "opus"
            } else if ext == "m4a" {
                "aac"
            } else {
                "mp3"
            };
            let is_premium = dig_str(t, &["quality"]) == Some("hq");
            let abr = SC_ABR_PRESET_RE
                .captures(preset)
                .and_then(|c| c.get(1))
                .and_then(|m| m.as_str().parse::<f64>().ok())
                .or_else(|| {
                    SC_ABR_URL_RE
                        .captures(&format_url)
                        .and_then(|c| c.get(1))
                        .and_then(|m| m.as_str().parse::<f64>().ok())
                })
                .or_else(|| (is_premium && preset.contains("aac")).then_some(256.0));

            let is_preview = t.get("snipped").and_then(Value::as_bool).unwrap_or(false)
                || format_url.contains("/preview/");
            let format_id = if is_preview {
                format!("{protocol_str}_{preset}_preview")
            } else {
                format!("{protocol_str}_{preset}")
            };

            formats.push(Format {
                format_id,
                url: format_url,
                ext: ext.to_owned(),
                vcodec: Some("none".to_owned()),
                acodec: Some(codec.to_owned()),
                abr,
                protocol: Some(
                    if protocol_str == "hls" || protocol_str == "hls-aes" {
                        "m3u8_native"
                    } else {
                        "http"
                    }
                    .to_owned(),
                ),
                container: (ext == "m4a").then(|| "m4a_dash".to_owned()),
                quality: Some(if is_premium {
                    5.0
                } else if abr.is_some_and(|a| a >= 160.0) {
                    0.0
                } else {
                    -1.0
                }),
                format_note: is_premium.then(|| "Premium".to_owned()),
                preference: is_preview.then_some(-10),
                ..Format::default()
            });
        }
    }

    let mut out = InfoDict {
        id: track_id,
        title: title.clone(),
        webpage_url: dig_url(&info, &["permalink_url"]).or_else(|| url.map(str::to_owned)),
        extractor: Some("Soundcloud".to_owned()),
        extractor_key: Some("Soundcloud".to_owned()),
        description: dig_str(&info, &["description"]).map(str::to_owned),
        duration: dig_f64(&info, &["duration"]).map(|ms| ms / 1000.0),
        uploader: dig_str(&info, &["user", "username"]).map(str::to_owned),
        uploader_id: dig_id(&info, &["user", "id"])
            .or_else(|| dig_str(&info, &["user", "permalink"]).map(str::to_owned)),
        uploader_url: dig_url(&info, &["user", "permalink_url"]),
        view_count: dig_u64(&info, &["playback_count"]),
        like_count: dig_u64(&info, &["favoritings_count"])
            .or_else(|| dig_u64(&info, &["likes_count"])),
        thumbnails: extract_sc_thumbnails(&info),
        ext: formats.first().map(|f| f.ext.clone()),
        formats,
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut out, dig_str(&info, &["created_at"]));
    out.extra.insert("track".to_owned(), Value::String(title));
    if let Some(genre) = dig_str(&info, &["genre"]) {
        out.categories.push(genre.to_owned());
    }
    Ok(out)
}

/// Parse a SoundCloud playlist / set / user collection JSON object into a playlist `InfoDict`.
pub fn parse_soundcloud_collection(
    raw_json: &str,
    fallback_id: &str,
    extractor_key: &str,
    url: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, extractor_key)?;
    let id = dig_id(&root, &["id"]).unwrap_or_else(|| fallback_id.to_owned());
    let title = dig_str(&root, &["title"])
        .or_else(|| dig_str(&root, &["username"]))
        .unwrap_or(&id)
        .to_owned();

    let items = dig(&root, &["tracks"])
        .and_then(Value::as_array)
        .or_else(|| dig(&root, &["collection"]).and_then(Value::as_array));

    let mut entries = Vec::new();
    if let Some(arr) = items {
        for item in arr {
            let track_obj = dig(item, &["track"]).unwrap_or(item);
            if let Ok(entry) = parse_soundcloud_track(
                &serde_json::to_string(track_obj).unwrap_or_default(),
                dig_str(track_obj, &["permalink_url"]),
            ) {
                entries.push(entry);
            }
        }
    }

    Ok(build_playlist_info(id, title, extractor_key, url, entries))
}

impl InfoExtractor for SoundcloudIE {
    fn ie_key(&self) -> &'static str {
        "Soundcloud"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let _id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "Soundcloud")?;
        parse_soundcloud_track(raw, Some(url))
    }
}

impl InfoExtractor for SoundcloudSetIE {
    fn ie_key(&self) -> &'static str {
        "SoundcloudSet"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "SoundcloudSet")?;
        parse_soundcloud_collection(raw, &id, "SoundcloudSet", url)
    }
}

impl InfoExtractor for SoundcloudUserIE {
    fn ie_key(&self) -> &'static str {
        "SoundcloudUser"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "SoundcloudUser")?;
        parse_soundcloud_collection(raw, &id, "SoundcloudUser", url)
    }
}

impl InfoExtractor for SoundcloudTrackStationIE {
    fn ie_key(&self) -> &'static str {
        "SoundcloudTrackStation"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "SoundcloudTrackStation")?;
        parse_soundcloud_collection(raw, &id, "SoundcloudTrackStation", url)
    }
}
