//! Vimeo extractors (`VimeoIE`, `VimeoAlbumIE`, `VimeoChannelIE`,
//! `VimeoUserIE`, `VimeoOndemandIE`).

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::common::{
    build_playlist_info, dig, dig_f64, dig_str, dig_u32, dig_u64, dig_url, make_subtitle,
    parse_json_value, require_json_from_ctx, set_iso8601_timestamp, url_ext,
};

static VIMEO_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)
        ^https?://
            (?:(?:www|player)\.)?
            vimeo\.com/
            (?:
                (?P<u>user)|
                (?:.*?/)??
                (?P<q>(?:play_redirect_hls|moogaloop\.swf)\?clip_id=)?
                (?:videos?/)?
            )
            (?P<id>[0-9]+)
            (?:/(?P<unlisted_hash>[\da-f]{10}))?
            (?:[?&].*?)?(?:[\#].*)?$",
    )
    .expect("valid VimeoIE regex")
});

static VIMEO_ONDEMAND_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?vimeo\.com/ondemand/(?:[^/]+/)?(?P<id>[^/?#&]+)")
        .expect("valid VimeoOndemandIE regex")
});

static VIMEO_CHANNEL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?vimeo\.com/channels/(?P<id>[^/?#]+)/?(?:$|[?#])")
        .expect("valid VimeoChannelIE regex")
});

static VIMEO_ALBUM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.)?vimeo\.com/(?:album|showcase)/(?P<id>[^/?#]+)(?:$|[?#]|/embed)",
    )
    .expect("valid VimeoAlbumIE regex")
});

static VIMEO_USER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?vimeo\.com/(?P<id>[^/?#]+)(?:/videos)?/?(?:$|[?#])")
        .expect("valid VimeoUserIE regex")
});

/// Vimeo single-video extractor (`vimeo`).
#[derive(Debug, Default, Clone, Copy)]
pub struct VimeoIE;

/// Vimeo album/showcase extractor (`vimeo:album`).
#[derive(Debug, Default, Clone, Copy)]
pub struct VimeoAlbumIE;

/// Vimeo channel extractor (`vimeo:channel`).
#[derive(Debug, Default, Clone, Copy)]
pub struct VimeoChannelIE;

/// Vimeo user videos extractor (`vimeo:user`).
#[derive(Debug, Default, Clone, Copy)]
pub struct VimeoUserIE;

/// Vimeo On Demand extractor (`vimeo:ondemand`).
#[derive(Debug, Default, Clone, Copy)]
pub struct VimeoOndemandIE;

impl VimeoIE {
    pub fn extract_id(url: &str) -> Option<String> {
        if VimeoChannelIE::extract_id(url).is_some()
            || VimeoAlbumIE::extract_id(url).is_some()
            || VimeoOndemandIE::extract_id(url).is_some()
            || url.contains("/review/")
            || url.contains("/event/")
        {
            return None;
        }
        VIMEO_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl VimeoAlbumIE {
    pub fn extract_id(url: &str) -> Option<String> {
        VIMEO_ALBUM_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl VimeoChannelIE {
    pub fn extract_id(url: &str) -> Option<String> {
        VIMEO_CHANNEL_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl VimeoUserIE {
    pub fn extract_id(url: &str) -> Option<String> {
        if VimeoIE::extract_id(url).is_some()
            || VimeoAlbumIE::extract_id(url).is_some()
            || VimeoChannelIE::extract_id(url).is_some()
            || VimeoOndemandIE::extract_id(url).is_some()
        {
            return None;
        }
        VIMEO_USER_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
            .filter(|id| {
                !id.chars().all(|c| c.is_ascii_digit())
                    && !matches!(
                        id.as_str(),
                        "watchlater"
                            | "channels"
                            | "album"
                            | "showcase"
                            | "ondemand"
                            | "groups"
                            | "event"
                            | "events"
                            | "home"
                    )
            })
    }
}

impl VimeoOndemandIE {
    pub fn extract_id(url: &str) -> Option<String> {
        VIMEO_ONDEMAND_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

/// Parse a Vimeo `player.vimeo.com/video/<id>/config` JSON payload into an `InfoDict`.
pub fn parse_vimeo_config(
    raw_json: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Vimeo config")?;
    let video = dig(&root, &["video"]).unwrap_or(&root);
    let request = dig(&root, &["request"]);

    let id = dig_str(video, &["id"])
        .map(str::to_owned)
        .or_else(|| dig_u64(video, &["id"]).map(|n| n.to_string()))
        .unwrap_or_else(|| video_id.to_owned());
    let title = dig_str(video, &["title"])
        .or_else(|| dig_str(video, &["name"]))
        .unwrap_or(&id)
        .to_owned();

    let mut formats = Vec::new();

    // Progressive MP4 streams under request.files.progressive
    if let Some(req) = request {
        if let Some(prog) = dig(req, &["files", "progressive"]).and_then(Value::as_array) {
            for f in prog {
                let Some(f_url) = dig_url(f, &["url"]) else {
                    continue;
                };
                let quality = dig_str(f, &["quality"]).unwrap_or("progressive");
                let ext = url_ext(&f_url).unwrap_or_else(|| "mp4".to_owned());
                formats.push(Format {
                    format_id: format!("http-{quality}"),
                    url: f_url,
                    ext,
                    width: dig_u32(f, &["width"]),
                    height: dig_u32(f, &["height"]),
                    fps: dig_f64(f, &["fps"]),
                    protocol: Some("https".to_owned()),
                    ..Format::default()
                });
            }
        }

        // HLS CDNs under request.files.hls.cdns
        if let Some(cdns) = dig(req, &["files", "hls", "cdns"]).and_then(Value::as_object) {
            for (cdn_name, cdn_val) in cdns {
                if let Some(hls_url) = dig_url(cdn_val, &["url"]) {
                    formats.push(Format {
                        format_id: format!("hls-{cdn_name}"),
                        url: hls_url,
                        ext: "mp4".to_owned(),
                        protocol: Some("m3u8_native".to_owned()),
                        ..Format::default()
                    });
                }
            }
        }

        // DASH CDNs under request.files.dash.cdns
        if let Some(cdns) = dig(req, &["files", "dash", "cdns"]).and_then(Value::as_object) {
            for (cdn_name, cdn_val) in cdns {
                if let Some(dash_url) = dig_url(cdn_val, &["url"]) {
                    formats.push(Format {
                        format_id: format!("dash-{cdn_name}"),
                        url: dash_url,
                        ext: "mp4".to_owned(),
                        protocol: Some("http_dash_segments".to_owned()),
                        ..Format::default()
                    });
                }
            }
        }
    }

    // Subtitles under request.text_tracks
    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(tracks) = request
        .and_then(|r| dig(r, &["text_tracks"]))
        .and_then(Value::as_array)
    {
        for tt in tracks {
            let Some(sub_url) = dig_url(tt, &["url"]) else {
                continue;
            };
            let lang = dig_str(tt, &["lang"]).unwrap_or("und").to_owned();
            let name = dig_str(tt, &["label"]).map(str::to_owned);
            subtitles
                .entry(lang)
                .or_default()
                .push(make_subtitle(sub_url, "vtt", name));
        }
    }

    // Thumbnails under video.thumbs
    let mut thumbnails = Vec::new();
    if let Some(thumbs) = dig(video, &["thumbs"]).and_then(Value::as_object) {
        for (size_key, val) in thumbs {
            if let Some(t_url) = val.as_str().and_then(crate::common::clean_url) {
                thumbnails.push(Thumbnail {
                    id: Some(size_key.clone()),
                    url: t_url,
                    width: size_key.parse::<u32>().ok(),
                    ..Thumbnail::default()
                });
            }
        }
    }

    let live_status = match dig_str(video, &["live", "status"]) {
        Some("streaming") => Some("is_live".to_owned()),
        Some("done") => Some("was_live".to_owned()),
        _ => None,
    };

    let mut info = InfoDict {
        id,
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("Vimeo".to_owned()),
        extractor_key: Some("Vimeo".to_owned()),
        description: dig_str(video, &["description"]).map(str::to_owned),
        duration: dig_f64(video, &["duration"]),
        uploader: dig_str(video, &["owner", "name"]).map(str::to_owned),
        uploader_id: dig_str(video, &["owner", "account_type"])
            .and_then(|_| dig_url(video, &["owner", "url"]))
            .and_then(|u| u.rsplit('/').next().map(str::to_owned))
            .or_else(|| dig_u64(video, &["owner", "id"]).map(|n| n.to_string())),
        uploader_url: dig_url(video, &["owner", "url"]),
        view_count: dig_u64(video, &["stats", "plays"]),
        live_status: live_status.clone(),
        is_live: live_status.as_deref().map(|s| s == "is_live"),
        ext: Some("mp4".to_owned()),
        formats,
        subtitles,
        thumbnails,
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut info, dig_str(video, &["created_time"]));
    Ok(info)
}

/// Parse a Vimeo collection/channel/album/user/ondemand API JSON payload into a playlist `InfoDict`.
pub fn parse_vimeo_playlist(
    raw_json: &str,
    playlist_id: &str,
    extractor_key: &str,
    url: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, extractor_key)?;
    let title = dig_str(&root, &["name"])
        .or_else(|| dig_str(&root, &["title"]))
        .unwrap_or(playlist_id)
        .to_owned();
    let items = dig(&root, &["data"])
        .and_then(Value::as_array)
        .or_else(|| dig(&root, &["videos"]).and_then(Value::as_array))
        .or_else(|| root.as_array());

    let mut entries = Vec::new();
    if let Some(arr) = items {
        for item in arr {
            let vid = dig_str(item, &["uri"])
                .and_then(|u| u.rsplit('/').next())
                .map(str::to_owned)
                .or_else(|| dig_u64(item, &["id"]).map(|n| n.to_string()))
                .or_else(|| dig_str(item, &["id"]).map(str::to_owned));
            if let Some(id) = vid {
                let entry_url =
                    dig_url(item, &["link"]).unwrap_or_else(|| format!("https://vimeo.com/{id}"));
                let mut entry = InfoDict {
                    id,
                    title: dig_str(item, &["name"])
                        .or_else(|| dig_str(item, &["title"]))
                        .unwrap_or("Untitled")
                        .to_owned(),
                    url: Some(entry_url),
                    extractor_key: Some("Vimeo".to_owned()),
                    duration: dig_f64(item, &["duration"]),
                    ..InfoDict::default()
                };
                set_iso8601_timestamp(&mut entry, dig_str(item, &["created_time"]));
                entries.push(entry);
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

impl InfoExtractor for VimeoIE {
    fn ie_key(&self) -> &'static str {
        "Vimeo"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "Vimeo")?;
        parse_vimeo_config(raw, &id, Some(url))
    }
}

impl InfoExtractor for VimeoAlbumIE {
    fn ie_key(&self) -> &'static str {
        "VimeoAlbum"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "VimeoAlbum")?;
        parse_vimeo_playlist(raw, &id, "VimeoAlbum", url)
    }
}

impl InfoExtractor for VimeoChannelIE {
    fn ie_key(&self) -> &'static str {
        "VimeoChannel"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "VimeoChannel")?;
        parse_vimeo_playlist(raw, &id, "VimeoChannel", url)
    }
}

impl InfoExtractor for VimeoUserIE {
    fn ie_key(&self) -> &'static str {
        "VimeoUser"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "VimeoUser")?;
        parse_vimeo_playlist(raw, &id, "VimeoUser", url)
    }
}

impl InfoExtractor for VimeoOndemandIE {
    fn ie_key(&self) -> &'static str {
        "VimeoOndemand"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "VimeoOndemand")?;
        parse_vimeo_playlist(raw, &id, "VimeoOndemand", url)
    }
}
