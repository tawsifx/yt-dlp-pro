//! Audiomack extractors (`AudiomackIE`, `AudiomackAlbumIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    build_playlist_info, clean_html, dig_id, dig_str, dig_url, parse_json_value,
    require_json_from_ctx, url_ext,
};

static AUDIOMACK_SONG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.)?audiomack\.com/(?:song/(?P<id1>[\w/-]+)|(?P<user>[^/?#]+)/song/(?P<id2>[\w/-]+))",
    )
    .expect("valid AudiomackIE regex")
});

static AUDIOMACK_ALBUM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.)?audiomack\.com/(?:album/(?P<id1>[\w/-]+)|(?P<user>[^/?#]+)/album/(?P<id2>[\w/-]+))",
    )
    .expect("valid AudiomackAlbumIE regex")
});

/// Audiomack single song extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct AudiomackIE;

/// Audiomack album/mixtape playlist extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct AudiomackAlbumIE;

impl AudiomackIE {
    pub fn extract_id(url: &str) -> Option<String> {
        let caps = AUDIOMACK_SONG_RE.captures(url)?;
        if let Some(id1) = caps.name("id1") {
            Some(id1.as_str().to_owned())
        } else {
            let user = caps.name("user")?.as_str();
            let id2 = caps.name("id2")?.as_str();
            Some(format!("{user}/{id2}"))
        }
    }
}

impl AudiomackAlbumIE {
    pub fn extract_id(url: &str) -> Option<String> {
        let caps = AUDIOMACK_ALBUM_RE.captures(url)?;
        if let Some(id1) = caps.name("id1") {
            Some(id1.as_str().to_owned())
        } else {
            let user = caps.name("user")?.as_str();
            let id2 = caps.name("id2")?.as_str();
            Some(format!("{user}/{id2}"))
        }
    }
}

/// Parse an Audiomack `/api/music/url/song/...` JSON response into an `InfoDict`.
pub fn parse_audiomack_song(
    raw_json: &str,
    fallback_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let data = parse_json_value(raw_json, "Audiomack song")?;
    if data.get("error").is_some_and(|e| !e.is_null()) {
        return Err(ExtractorError::extractor("Invalid Audiomack URL", true));
    }

    let stream_url =
        dig_url(&data, &["url"]).ok_or_else(|| ExtractorError::MissingField("url".to_owned()))?;
    let id = dig_id(&data, &["id"]).unwrap_or_else(|| fallback_id.to_owned());
    let title = dig_str(&data, &["title"])
        .and_then(clean_html)
        .unwrap_or_else(|| id.clone());
    let ext = url_ext(&stream_url).unwrap_or_else(|| "mp3".to_owned());

    Ok(InfoDict {
        id,
        title,
        url: Some(stream_url.clone()),
        webpage_url: url.map(str::to_owned),
        extractor: Some("Audiomack".to_owned()),
        extractor_key: Some("Audiomack".to_owned()),
        uploader: dig_str(&data, &["artist"]).map(str::to_owned),
        ext: Some(ext.clone()),
        formats: vec![Format {
            format_id: "http".to_owned(),
            url: stream_url,
            ext,
            vcodec: Some("none".to_owned()),
            ..Format::default()
        }],
        ..InfoDict::default()
    })
}

/// Parse an array of Audiomack album track API JSON objects (or `{ "tracks": [...] }`) into a playlist `InfoDict`.
pub fn parse_audiomack_album(
    raw_json: &str,
    fallback_id: &str,
    url: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Audiomack album")?;
    let items: &[Value] = if let Some(arr) = root.as_array() {
        arr
    } else if let Some(arr) = root.get("tracks").and_then(Value::as_array) {
        arr
    } else {
        return Err(ExtractorError::MissingField(
            "Audiomack album tracks array".to_owned(),
        ));
    };

    let mut album_id: Option<String> = None;
    let mut album_title: Option<String> = None;
    let mut entries = Vec::new();

    for item in items {
        let Some(stream_url) = dig_url(item, &["url"]) else {
            continue;
        };
        if album_id.is_none() {
            album_id = dig_id(item, &["album_id"]);
        }
        if album_title.is_none() {
            album_title = dig_str(item, &["album_title"]).and_then(clean_html);
        }
        let song_id = dig_id(item, &["id"]).unwrap_or_else(|| format!("track_{}", entries.len()));
        let title = dig_str(item, &["title"])
            .and_then(clean_html)
            .unwrap_or_else(|| song_id.clone());
        let ext = url_ext(&stream_url).unwrap_or_else(|| "mp3".to_owned());

        entries.push(InfoDict {
            id: song_id,
            title,
            url: Some(stream_url.clone()),
            extractor: Some("Audiomack".to_owned()),
            extractor_key: Some("Audiomack".to_owned()),
            uploader: dig_str(item, &["artist"]).map(str::to_owned),
            ext: Some(ext.clone()),
            formats: vec![Format {
                format_id: "http".to_owned(),
                url: stream_url,
                ext,
                vcodec: Some("none".to_owned()),
                ..Format::default()
            }],
            ..InfoDict::default()
        });
    }

    let final_id = album_id.unwrap_or_else(|| fallback_id.to_owned());
    let final_title = album_title.unwrap_or_else(|| final_id.clone());
    Ok(build_playlist_info(
        final_id,
        final_title,
        "AudiomackAlbum",
        url,
        entries,
    ))
}

impl InfoExtractor for AudiomackIE {
    fn ie_key(&self) -> &'static str {
        "Audiomack"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "AudiomackIE")?;
        parse_audiomack_song(raw, &id, Some(url))
    }
}

impl InfoExtractor for AudiomackAlbumIE {
    fn ie_key(&self) -> &'static str {
        "AudiomackAlbum"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "AudiomackAlbumIE")?;
        parse_audiomack_album(raw, &id, url)
    }
}
