//! Wistia extractors (`WistiaIE`, `WistiaPlaylistIE`, `WistiaChannelIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    build_playlist_info, dig, dig_f64, dig_i64, dig_str, dig_u32, dig_u64, dig_url, make_subtitle,
    parse_json_value, require_json_from_ctx, set_unix_timestamp, url_ext,
};

static WISTIA_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:wistia:|https?://(?:\w+\.)?wistia\.(?:net|com)/(?:embed/)?(?:iframe|medias)/)(?P<id>[a-z0-9]{10})",
    )
    .expect("valid WistiaIE regex")
});

static WISTIA_PLAYLIST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:\w+\.)?wistia\.(?:net|com)/(?:embed/)?playlists/(?P<id>[a-z0-9]{10})")
        .expect("valid WistiaPlaylistIE regex")
});

static WISTIA_CHANNEL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:wistiachannel:|https?://(?:\w+\.)?wistia\.(?:net|com)/(?:embed/)?channel/)(?P<id>[a-z0-9]{10})",
    )
    .expect("valid WistiaChannelIE regex")
});

/// Wistia single media extractor (`wistia`).
#[derive(Debug, Default, Clone, Copy)]
pub struct WistiaIE;

/// Wistia playlist extractor (`wistia:playlist`).
#[derive(Debug, Default, Clone, Copy)]
pub struct WistiaPlaylistIE;

/// Wistia channel extractor (`wistia:channel`).
#[derive(Debug, Default, Clone, Copy)]
pub struct WistiaChannelIE;

impl WistiaIE {
    pub fn extract_id(url: &str) -> Option<String> {
        WISTIA_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl WistiaPlaylistIE {
    pub fn extract_id(url: &str) -> Option<String> {
        WISTIA_PLAYLIST_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl WistiaChannelIE {
    pub fn extract_id(url: &str) -> Option<String> {
        WISTIA_CHANNEL_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

/// Parse a Wistia `embed/medias/<id>.json` config into an `InfoDict`.
pub fn parse_wistia_media(
    raw_json: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Wistia media JSON")?;
    if let Some(err) = dig_str(&root, &["error"]) {
        return Err(ExtractorError::extractor(
            format!("Error while getting Wistia media: {err}"),
            true,
        ));
    }

    let media = dig(&root, &["media"]).unwrap_or(&root);
    let id = dig_str(media, &["hashedId"]).unwrap_or(video_id).to_owned();
    let title = dig_str(media, &["name"])
        .map(str::to_owned)
        .ok_or_else(|| ExtractorError::MissingField("media.name".to_owned()))?;

    let mut formats = Vec::new();
    let mut thumbnails = Vec::new();

    if let Some(assets) = dig(media, &["assets"]).and_then(Value::as_array) {
        for asset in assets {
            let Some(a_url) = dig_url(asset, &["url"]) else {
                continue;
            };
            if let Some(status) = dig_i64(asset, &["status"])
                && status != 2
            {
                continue;
            }
            let a_type = dig_str(asset, &["type"]).unwrap_or("");
            if matches!(a_type, "preview" | "storyboard") {
                continue;
            }
            if matches!(a_type, "still" | "still_image") {
                thumbnails.push(ytdlp_extractors::Thumbnail {
                    url: a_url.replace(".bin", ".jpg"),
                    width: dig_u32(asset, &["width"]),
                    height: dig_u32(asset, &["height"]),
                    ..ytdlp_extractors::Thumbnail::default()
                });
                continue;
            }

            let container = dig_str(asset, &["container"]);
            let a_ext = dig_str(asset, &["ext"])
                .map(str::to_owned)
                .or_else(|| url_ext(&a_url))
                .unwrap_or_else(|| "mp4".to_owned());
            let display_name = dig_str(asset, &["display_name"]);
            let format_id = match (a_type.strip_suffix("_video"), display_name) {
                (Some(prefix), Some(dn)) => format!("{prefix}-{dn}"),
                _ if !a_type.is_empty() => a_type.to_owned(),
                _ => "mp4".to_owned(),
            };

            let is_m3u8 = container == Some("m3u8") || a_ext == "m3u8";
            let is_audio = display_name == Some("Audio");
            formats.push(Format {
                format_id,
                url: a_url,
                ext: if is_m3u8 { "mp4".to_owned() } else { a_ext },
                width: (!is_audio).then(|| dig_u32(asset, &["width"])).flatten(),
                height: (!is_audio).then(|| dig_u32(asset, &["height"])).flatten(),
                vcodec: if is_audio {
                    Some("none".to_owned())
                } else {
                    dig_str(asset, &["codec"]).map(str::to_owned)
                },
                tbr: dig_f64(asset, &["bitrate"]),
                filesize: (!is_m3u8).then(|| dig_u64(asset, &["size"])).flatten(),
                quality: (a_type == "original").then_some(1.0),
                container: container.map(str::to_owned),
                protocol: is_m3u8.then(|| "m3u8_native".to_owned()),
                ..Format::default()
            });
        }
    }

    let mut info = InfoDict {
        id: id.clone(),
        title,
        webpage_url: Some(
            url.map(str::to_owned)
                .unwrap_or_else(|| format!("https://fast.wistia.net/embed/iframe/{id}")),
        ),
        extractor: Some("wistia".to_owned()),
        extractor_key: Some("Wistia".to_owned()),
        description: dig_str(media, &["seoDescription"]).map(str::to_owned),
        duration: dig_f64(media, &["duration"]),
        ext: Some("mp4".to_owned()),
        formats,
        thumbnails,
        ..InfoDict::default()
    };
    set_unix_timestamp(&mut info, dig_i64(media, &["createdAt"]));

    if let Some(captions) = dig(media, &["captions"]).and_then(Value::as_array) {
        for cap in captions {
            if let Some(lang) = dig_str(cap, &["language"]) {
                let cap_url =
                    format!("https://fast.wistia.net/embed/captions/{id}.vtt?language={lang}");
                info.subtitles
                    .entry(lang.to_owned())
                    .or_default()
                    .push(make_subtitle(cap_url, "vtt", None));
            }
        }
    }

    Ok(info)
}

/// Parse a Wistia `embed/playlists/<id>.json` config into a playlist `InfoDict`.
pub fn parse_wistia_playlist(
    raw_json: &str,
    playlist_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Wistia playlist JSON")?;
    let medias = root
        .get(0)
        .and_then(|v| dig(v, &["medias"]))
        .or_else(|| dig(&root, &["medias"]))
        .and_then(Value::as_array)
        .ok_or_else(|| ExtractorError::MissingField("medias".to_owned()))?;

    let mut entries = Vec::new();
    for item in medias {
        if let Some(embed_cfg) = dig(item, &["embed_config"])
            && let Ok(entry) = parse_wistia_media(&embed_cfg.to_string(), playlist_id, None)
        {
            entries.push(entry);
        }
    }

    let webpage_url = url
        .map(str::to_owned)
        .unwrap_or_else(|| format!("https://fast.wistia.net/embed/playlists/{playlist_id}"));
    let mut info = build_playlist_info(
        playlist_id.to_owned(),
        playlist_id.to_owned(),
        "WistiaPlaylist",
        &webpage_url,
        entries,
    );
    info.extractor = Some("wistia:playlist".to_owned());
    Ok(info)
}

/// Parse a Wistia channel JSON (`embed/channel/<id>.json`) into a playlist `InfoDict`.
pub fn parse_wistia_channel(
    raw_json: &str,
    channel_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Wistia channel JSON")?;
    let title = dig_str(&root, &["name"])
        .map(str::to_owned)
        .unwrap_or_else(|| channel_id.to_owned());
    let description = dig_str(&root, &["description"]).map(str::to_owned);

    let mut entries = Vec::new();
    if let Some(series) = dig(&root, &["series"]).and_then(Value::as_array) {
        for s in series {
            if let Some(episodes) = dig(s, &["episodes"]).and_then(Value::as_array) {
                for ep in episodes {
                    if let Some(hid) = dig_str(ep, &["hashedId"]) {
                        let ep_title = dig_str(ep, &["title"])
                            .or_else(|| dig_str(ep, &["name"]))
                            .unwrap_or(hid)
                            .to_owned();
                        let ep_url = format!("https://fast.wistia.net/embed/iframe/{hid}");
                        entries.push(InfoDict {
                            id: hid.to_owned(),
                            title: ep_title,
                            url: Some(ep_url.clone()),
                            webpage_url: Some(ep_url),
                            extractor: Some("wistia".to_owned()),
                            extractor_key: Some("Wistia".to_owned()),
                            ..InfoDict::default()
                        });
                    }
                }
            }
        }
    }

    let webpage_url = url
        .map(str::to_owned)
        .unwrap_or_else(|| format!("https://fast.wistia.net/embed/channel/{channel_id}"));
    let mut info = build_playlist_info(
        channel_id.to_owned(),
        title,
        "WistiaChannel",
        &webpage_url,
        entries,
    );
    info.extractor = Some("wistia:channel".to_owned());
    info.description = description;
    Ok(info)
}

impl InfoExtractor for WistiaIE {
    fn ie_key(&self) -> &'static str {
        "wistia"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "WistiaIE")?;
        parse_wistia_media(raw, &video_id, Some(url))
    }
}

impl InfoExtractor for WistiaPlaylistIE {
    fn ie_key(&self) -> &'static str {
        "wistia:playlist"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let playlist_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "WistiaPlaylistIE")?;
        parse_wistia_playlist(raw, &playlist_id, Some(url))
    }
}

impl InfoExtractor for WistiaChannelIE {
    fn ie_key(&self) -> &'static str {
        "wistia:channel"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let channel_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "WistiaChannelIE")?;
        parse_wistia_channel(raw, &channel_id, Some(url))
    }
}
