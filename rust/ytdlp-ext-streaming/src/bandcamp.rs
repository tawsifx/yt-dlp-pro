//! Bandcamp extractors (`BandcampIE`, `BandcampAlbumIE`,
//! `BandcampWeeklyIE`, `BandcampUserIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    build_playlist_info, clean_url, dig, dig_f64, dig_id, dig_str, dig_url, parse_json_value,
    require_json_from_ctx, set_iso8601_timestamp, simple_thumbnail, unescape_html,
};

static BC_TRACK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?P<uploader>[^/]+)\.bandcamp\.com/track/(?P<id>[^/?#&]+)")
        .expect("valid BandcampIE regex")
});

static BC_ALBUM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:(?P<subdomain>[^.]+)\.)?bandcamp\.com/album/(?P<id>[^/?#&]+)")
        .expect("valid BandcampAlbumIE regex")
});

static BC_WEEKLY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?bandcamp\.com/radio/?\?(?:[^#]+&)?show=(?P<id>\d+)")
        .expect("valid BandcampWeeklyIE regex")
});

static BC_USER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?P<id>[^.]+)\.bandcamp\.com(?:/music)?/?(?:[#?]|$)")
        .expect("valid BandcampUserIE regex")
});

static BC_TRALBUM_ATTR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"data-tralbum=(?:"([^"]+)"|'([^']+)')"#).expect("valid data-tralbum regex")
});

/// Bandcamp single track extractor (`Bandcamp`).
#[derive(Debug, Default, Clone, Copy)]
pub struct BandcampIE;

/// Bandcamp album extractor (`Bandcamp:album`).
#[derive(Debug, Default, Clone, Copy)]
pub struct BandcampAlbumIE;

/// Bandcamp Weekly radio show extractor (`Bandcamp:weekly`).
#[derive(Debug, Default, Clone, Copy)]
pub struct BandcampWeeklyIE;

/// Bandcamp user/label discography extractor (`Bandcamp:user`).
#[derive(Debug, Default, Clone, Copy)]
pub struct BandcampUserIE;

impl BandcampIE {
    pub fn extract_id(url: &str) -> Option<String> {
        BC_TRACK_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl BandcampAlbumIE {
    pub fn extract_id(url: &str) -> Option<String> {
        if BandcampWeeklyIE::extract_id(url).is_some() || BandcampIE::extract_id(url).is_some() {
            return None;
        }
        BC_ALBUM_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl BandcampWeeklyIE {
    pub fn extract_id(url: &str) -> Option<String> {
        BC_WEEKLY_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl BandcampUserIE {
    pub fn extract_id(url: &str) -> Option<String> {
        if BandcampIE::extract_id(url).is_some()
            || BandcampAlbumIE::extract_id(url).is_some()
            || BandcampWeeklyIE::extract_id(url).is_some()
        {
            return None;
        }
        BC_USER_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
            .filter(|id| id != "www")
    }
}

fn extract_tralbum_json_from_ctx(
    ctx: &ExtractionContext,
    context: &str,
) -> Result<String, ExtractorError> {
    if let Some(json) = ctx.player_response_json.as_deref() {
        return Ok(json.to_owned());
    }
    if let Some(html) = ctx.webpage.as_deref() {
        if let Some(caps) = BC_TRALBUM_ATTR_RE.captures(html)
            && let Some(m) = caps.get(1).or_else(|| caps.get(2))
        {
            return Ok(unescape_html(m.as_str()));
        }
        if html.trim_start().starts_with('{') {
            return Ok(html.to_owned());
        }
        return Err(ExtractorError::parse(
            context,
            "data-tralbum attribute not found in webpage",
        ));
    }
    Err(ExtractorError::MissingField(format!(
        "{context}: expected player_response_json or webpage"
    )))
}

fn parse_bandcamp_track_entry(tralbum: &Value, track_info: &Value, url: Option<&str>) -> InfoDict {
    let mut formats = Vec::new();
    if let Some(file_obj) = dig(track_info, &["file"]).and_then(Value::as_object) {
        for (format_id, val) in file_obj {
            if let Some(f_url) = val.as_str().and_then(clean_url) {
                let (ext, abr) = match format_id.split_once('-') {
                    Some((e, a)) => (e.to_owned(), a.parse::<f64>().ok()),
                    None => ("mp3".to_owned(), None),
                };
                formats.push(Format {
                    format_id: format_id.clone(),
                    url: f_url,
                    ext: ext.clone(),
                    vcodec: Some("none".to_owned()),
                    acodec: Some(ext),
                    abr,
                    ..Format::default()
                });
            }
        }
    }

    let track_id = dig_id(track_info, &["track_id"])
        .or_else(|| dig_id(track_info, &["id"]))
        .unwrap_or_default();
    let track_title = dig_str(track_info, &["title"])
        .unwrap_or(&track_id)
        .to_owned();
    let artist = dig_str(tralbum, &["current", "artist"])
        .or_else(|| dig_str(tralbum, &["artist"]))
        .map(str::to_owned);
    let title = match artist.as_deref() {
        Some(a) => format!("{a} - {track_title}"),
        None => track_title.clone(),
    };

    let mut thumbnails = Vec::new();
    if let Some(art_id) = dig_id(tralbum, &["art_id"]) {
        thumbnails.push(simple_thumbnail(format!(
            "https://f4.bcbits.com/img/a{art_id}_5.jpg"
        )));
    }

    let mut info = InfoDict {
        id: track_id,
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("Bandcamp".to_owned()),
        extractor_key: Some("Bandcamp".to_owned()),
        duration: dig_f64(track_info, &["duration"]),
        uploader: artist,
        ext: formats.first().map(|f| f.ext.clone()),
        thumbnails,
        formats,
        ..InfoDict::default()
    };
    set_iso8601_timestamp(
        &mut info,
        dig_str(tralbum, &["current", "publish_date"])
            .or_else(|| dig_str(tralbum, &["album_publish_date"])),
    );
    info.extra
        .insert("track".to_owned(), Value::String(track_title.to_owned()));
    if let Some(album) = dig_str(tralbum, &["current", "title"]) {
        info.extra
            .insert("album".to_owned(), Value::String(album.to_owned()));
    }
    info
}

/// Parse a Bandcamp `data-tralbum` JSON object into a single-track `InfoDict`.
pub fn parse_bandcamp_tralbum(
    raw_json: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let tralbum = parse_json_value(raw_json, "Bandcamp tralbum")?;
    let track_info = dig(&tralbum, &["trackinfo"])
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .ok_or_else(|| ExtractorError::MissingField("trackinfo[0]".to_owned()))?;
    Ok(parse_bandcamp_track_entry(&tralbum, track_info, url))
}

/// Parse a Bandcamp album `data-tralbum` JSON object into a playlist `InfoDict`.
pub fn parse_bandcamp_album(
    raw_json: &str,
    album_id: &str,
    url: &str,
) -> Result<InfoDict, ExtractorError> {
    let tralbum = parse_json_value(raw_json, "BandcampAlbum tralbum")?;
    let tracks = dig(&tralbum, &["trackinfo"])
        .and_then(Value::as_array)
        .ok_or_else(|| ExtractorError::MissingField("trackinfo".to_owned()))?;
    let title = dig_str(&tralbum, &["current", "title"])
        .unwrap_or(album_id)
        .to_owned();
    let entries = tracks
        .iter()
        .filter(|t| dig_f64(t, &["duration"]).is_some())
        .map(|t| parse_bandcamp_track_entry(&tralbum, t, None))
        .collect();
    Ok(build_playlist_info(
        album_id.to_owned(),
        title,
        "BandcampAlbum",
        url,
        entries,
    ))
}

/// Parse a Bandcamp Weekly show JSON object into an `InfoDict`.
pub fn parse_bandcamp_weekly(
    raw_json: &str,
    show_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let show = parse_json_value(raw_json, "BandcampWeekly")?;
    let title = dig_str(&show, &["audio_title"])
        .or_else(|| dig_str(&show, &["subtitle"]))
        .unwrap_or(show_id)
        .to_owned();
    let mut formats = Vec::new();
    if let Some(streams) = dig(&show, &["audio_stream"]).and_then(Value::as_object) {
        for (fmt_id, val) in streams {
            if let Some(f_url) = val.as_str().and_then(clean_url) {
                let ext = fmt_id.split('-').next().unwrap_or("mp3").to_owned();
                formats.push(Format {
                    format_id: fmt_id.clone(),
                    url: f_url,
                    ext: ext.clone(),
                    vcodec: Some("none".to_owned()),
                    acodec: Some(ext),
                    ..Format::default()
                });
            }
        }
    }
    let mut info = InfoDict {
        id: show_id.to_owned(),
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("BandcampWeekly".to_owned()),
        extractor_key: Some("BandcampWeekly".to_owned()),
        description: dig_str(&show, &["desc"]).map(str::to_owned),
        duration: dig_f64(&show, &["audio_duration"]),
        ext: formats.first().map(|f| f.ext.clone()),
        formats,
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut info, dig_str(&show, &["published_date"]));
    Ok(info)
}

/// Parse a Bandcamp user/label discography JSON payload into a playlist `InfoDict`.
pub fn parse_bandcamp_user(
    raw_json: &str,
    user_id: &str,
    url: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "BandcampUser")?;
    let items = dig(&root, &["items"])
        .and_then(Value::as_array)
        .or_else(|| root.as_array());
    let mut entries = Vec::new();
    if let Some(arr) = items {
        for item in arr {
            if let Some(item_url) = dig_url(item, &["page_url"]).or_else(|| dig_url(item, &["url"]))
            {
                entries.push(InfoDict {
                    id: dig_id(item, &["id"]).unwrap_or_else(|| item_url.clone()),
                    title: dig_str(item, &["title"]).unwrap_or("Untitled").to_owned(),
                    url: Some(item_url),
                    ..InfoDict::default()
                });
            }
        }
    }
    Ok(build_playlist_info(
        user_id.to_owned(),
        user_id.to_owned(),
        "BandcampUser",
        url,
        entries,
    ))
}

impl InfoExtractor for BandcampIE {
    fn ie_key(&self) -> &'static str {
        "Bandcamp"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let _id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = extract_tralbum_json_from_ctx(ctx, "Bandcamp")?;
        parse_bandcamp_tralbum(&raw, Some(url))
    }
}

impl InfoExtractor for BandcampAlbumIE {
    fn ie_key(&self) -> &'static str {
        "BandcampAlbum"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = extract_tralbum_json_from_ctx(ctx, "BandcampAlbum")?;
        parse_bandcamp_album(&raw, &id, url)
    }
}

impl InfoExtractor for BandcampWeeklyIE {
    fn ie_key(&self) -> &'static str {
        "BandcampWeekly"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "BandcampWeekly")?;
        parse_bandcamp_weekly(raw, &id, Some(url))
    }
}

impl InfoExtractor for BandcampUserIE {
    fn ie_key(&self) -> &'static str {
        "BandcampUser"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "BandcampUser")?;
        parse_bandcamp_user(raw, &id, url)
    }
}
