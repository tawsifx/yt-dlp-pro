//! Mixcloud extractors (`MixcloudIE`, `MixcloudUserIE`, `MixcloudPlaylistIE`).

use std::sync::LazyLock;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    build_playlist_info, clean_html, dig, dig_bool, dig_f64, dig_str, dig_u64, dig_url,
    parse_json_value, require_json_from_ctx, set_iso8601_timestamp, simple_thumbnail, url_ext,
};

const DECRYPTION_KEY: &[u8] = b"IFYOUWANTTHEARTISTSTOGETPAIDDONOTDOWNLOADFROMMIXCLOUD";

static MIXCLOUD_USER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.)?mixcloud\.com/(?P<id>[^/?#]+)(?:/(?P<type>uploads|favorites|listens|stream))?/?(?:[?#]|$)",
    )
    .expect("valid MixcloudUserIE regex")
});

static MIXCLOUD_PLAYLIST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.)?mixcloud\.com/(?P<user>[^/?#]+)/playlists/(?P<playlist>[^/?#]+)/?(?:[?#]|$)",
    )
    .expect("valid MixcloudPlaylistIE regex")
});

static MIXCLOUD_TRACK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:(?:www|beta|m)\.)?mixcloud\.com/(?P<user>[^/?#]+)/(?P<slug>[^/?#]+)")
        .expect("valid MixcloudIE regex")
});

/// Mixcloud single cloudcast/track extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct MixcloudIE;

/// Mixcloud user uploads/favorites/listens/stream extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct MixcloudUserIE;

/// Mixcloud playlist extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct MixcloudPlaylistIE;

/// Decrypt Mixcloud's base64 + XOR-obfuscated stream URL.
pub fn decrypt_xor_url(encoded_b64: &str) -> Result<String, ExtractorError> {
    let bytes = BASE64
        .decode(encoded_b64.trim())
        .map_err(|e| ExtractorError::parse("Mixcloud streamInfo base64", e.to_string()))?;
    let decrypted: Vec<u8> = bytes
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ DECRYPTION_KEY[i % DECRYPTION_KEY.len()])
        .collect();
    String::from_utf8(decrypted)
        .map_err(|e| ExtractorError::parse("Mixcloud streamInfo utf8", e.to_string()))
}

impl MixcloudIE {
    pub fn extract_user_and_slug(url: &str) -> Option<(String, String)> {
        let caps = MIXCLOUD_TRACK_RE.captures(url)?;
        let user = caps.name("user")?.as_str();
        let slug = caps.name("slug")?.as_str();
        if matches!(
            slug,
            "stream" | "uploads" | "favorites" | "listens" | "playlists"
        ) {
            return None;
        }
        Some((user.to_owned(), slug.to_owned()))
    }

    pub fn extract_id(url: &str) -> Option<String> {
        Self::extract_user_and_slug(url).map(|(u, s)| format!("{u}_{s}"))
    }
}

impl MixcloudUserIE {
    pub fn extract_id(url: &str) -> Option<String> {
        let caps = MIXCLOUD_USER_RE.captures(url)?;
        let user = caps.name("id")?.as_str();
        if matches!(user, "discover" | "categories" | "search" | "upload") {
            return None;
        }
        let kind = caps.name("type").map(|m| m.as_str()).unwrap_or("uploads");
        Some(format!("{user}_{kind}"))
    }
}

impl MixcloudPlaylistIE {
    pub fn extract_id(url: &str) -> Option<String> {
        let caps = MIXCLOUD_PLAYLIST_RE.captures(url)?;
        let user = caps.name("user")?.as_str();
        let playlist = caps.name("playlist")?.as_str();
        Some(format!("{user}_{playlist}"))
    }
}

/// Parse a Mixcloud GraphQL `cloudcastLookup` (or full `{ data: { cloudcastLookup: ... } }`) response.
pub fn parse_mixcloud_cloudcast(
    raw_json: &str,
    track_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Mixcloud cloudcast")?;
    let cloudcast = dig(&root, &["data", "cloudcastLookup"]).unwrap_or(&root);
    if cloudcast.is_null() {
        return Err(ExtractorError::extractor("Track not found", true));
    }

    if let Some(reason) = dig_str(cloudcast, &["restrictedReason"]) {
        let msg = match reason {
            "tracklist" => "Track unavailable in your country due to licensing restrictions",
            "repeat_play" => "You have reached your play limit for this track",
            _ => "Track is restricted",
        };
        return Err(ExtractorError::extractor(msg, true));
    }

    let mut formats = Vec::new();
    if let Some(stream_info) = dig(cloudcast, &["streamInfo"]) {
        for (key, fmt_id, protocol) in [
            ("url", "http", None),
            ("hlsUrl", "hls", Some("m3u8_native")),
            ("dashUrl", "dash", Some("http_dash_segments")),
        ] {
            if let Some(enc) = dig_str(stream_info, &[key]) {
                let decrypted_url = if enc.starts_with("http://") || enc.starts_with("https://") {
                    enc.to_owned()
                } else {
                    decrypt_xor_url(enc)?
                };
                let ext = url_ext(&decrypted_url).unwrap_or_else(|| {
                    if key == "hlsUrl" {
                        "m4a".to_owned()
                    } else {
                        "mp3".to_owned()
                    }
                });
                formats.push(Format {
                    format_id: fmt_id.to_owned(),
                    url: decrypted_url,
                    ext,
                    vcodec: Some("none".to_owned()),
                    protocol: protocol.map(str::to_owned),
                    ..Format::default()
                });
            }
        }
    }

    if formats.is_empty() && dig_bool(cloudcast, &["isExclusive"]) == Some(true) {
        return Err(ExtractorError::extractor(
            "Exclusive Mixcloud track requires login",
            true,
        ));
    }

    let title = dig_str(cloudcast, &["name"])
        .and_then(clean_html)
        .unwrap_or_else(|| track_id.to_owned());

    let mut thumbnails = Vec::new();
    if let Some(pic) = dig_url(cloudcast, &["picture", "url"]) {
        thumbnails.push(simple_thumbnail(pic));
    }

    let tags = dig(cloudcast, &["tags"])
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|t| dig_str(t, &["tag", "name"]).and_then(clean_html))
                .collect()
        })
        .unwrap_or_default();

    let mut info = InfoDict {
        id: track_id.to_owned(),
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("Mixcloud".to_owned()),
        extractor_key: Some("Mixcloud".to_owned()),
        description: dig_str(cloudcast, &["description"]).and_then(clean_html),
        uploader: dig_str(cloudcast, &["owner", "displayName"]).map(str::to_owned),
        uploader_id: dig_str(cloudcast, &["owner", "username"]).map(str::to_owned),
        uploader_url: dig_url(cloudcast, &["owner", "url"]),
        duration: dig_f64(cloudcast, &["audioLength"]),
        view_count: dig_u64(cloudcast, &["plays"]),
        like_count: dig_u64(cloudcast, &["favorites", "totalCount"]),
        ext: formats.first().map(|f| f.ext.clone()),
        thumbnails,
        tags,
        formats,
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut info, dig_str(cloudcast, &["publishDate"]));

    if let Some(artists) = dig(cloudcast, &["featuringArtistList"]).and_then(Value::as_array) {
        let list: Vec<Value> = artists.iter().filter(|v| v.is_string()).cloned().collect();
        if !list.is_empty() {
            info.extra.insert("artists".to_owned(), Value::Array(list));
        }
    }

    Ok(info)
}

/// Parse a Mixcloud user or playlist GraphQL response into a playlist `InfoDict`.
pub fn parse_mixcloud_list(
    raw_json: &str,
    playlist_id: &str,
    list_kind: &str,
    is_playlist: bool,
    url: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Mixcloud list")?;
    let lookup_key = if is_playlist {
        "playlistLookup"
    } else {
        "userLookup"
    };
    let container = dig(&root, &["data", lookup_key]).unwrap_or(&root);
    let title_base = dig_str(
        container,
        &[if is_playlist { "name" } else { "displayName" }],
    )
    .unwrap_or(playlist_id);
    let title = if is_playlist {
        title_base.to_owned()
    } else {
        format!("{title_base} ({list_kind})")
    };

    let items_key = if is_playlist { "items" } else { list_kind };
    let edges = dig(container, &[items_key, "edges"])
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut entries = Vec::new();
    for edge in edges {
        let node = dig(edge, &["node"]).unwrap_or(edge);
        let cloudcast = if is_playlist {
            dig(node, &["cloudcast"]).unwrap_or(node)
        } else {
            node
        };
        if let Some(item_url) = dig_url(cloudcast, &["url"]) {
            let slug = dig_str(cloudcast, &["slug"]).unwrap_or("");
            let owner = dig_str(cloudcast, &["owner", "username"]).unwrap_or("");
            let id = if !owner.is_empty() && !slug.is_empty() {
                format!("{owner}_{slug}")
            } else {
                MixcloudIE::extract_id(&item_url).unwrap_or_else(|| item_url.clone())
            };
            entries.push(InfoDict {
                id,
                title: dig_str(cloudcast, &["name"]).unwrap_or(slug).to_owned(),
                url: Some(item_url.clone()),
                webpage_url: Some(item_url),
                extractor: Some("Mixcloud".to_owned()),
                extractor_key: Some("Mixcloud".to_owned()),
                ..InfoDict::default()
            });
        }
    }

    let mut info = build_playlist_info(
        playlist_id.to_owned(),
        title,
        if is_playlist {
            "MixcloudPlaylist"
        } else {
            "MixcloudUser"
        },
        url,
        entries,
    );
    info.description = dig_str(
        container,
        &[if is_playlist { "description" } else { "biog" }],
    )
    .and_then(clean_html);
    Ok(info)
}

impl InfoExtractor for MixcloudIE {
    fn ie_key(&self) -> &'static str {
        "Mixcloud"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let track_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "MixcloudIE")?;
        parse_mixcloud_cloudcast(raw, &track_id, Some(url))
    }
}

impl InfoExtractor for MixcloudUserIE {
    fn ie_key(&self) -> &'static str {
        "MixcloudUser"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let caps = MIXCLOUD_USER_RE
            .captures(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let playlist_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let kind = caps.name("type").map(|m| m.as_str()).unwrap_or("uploads");
        let raw = require_json_from_ctx(ctx, "MixcloudUserIE")?;
        parse_mixcloud_list(raw, &playlist_id, kind, false, url)
    }
}

impl InfoExtractor for MixcloudPlaylistIE {
    fn ie_key(&self) -> &'static str {
        "MixcloudPlaylist"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let playlist_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "MixcloudPlaylistIE")?;
        parse_mixcloud_list(raw, &playlist_id, "items", true, url)
    }
}
