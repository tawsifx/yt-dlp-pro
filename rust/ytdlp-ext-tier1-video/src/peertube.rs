//! PeerTube extractors (`PeerTubeIE`, `PeerTubePlaylistIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    build_playlist_info, clean_url, dig, dig_f64, dig_id, dig_str, dig_u32, dig_u64, dig_url,
    make_subtitle, parse_json_value, require_json_from_ctx, set_iso8601_timestamp,
    simple_thumbnail, url_ext,
};

static PEERTUBE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:peertube:(?P<host>[^:]+):|https?://(?P<host_2>[^/?#]+)/(?:videos/(?:watch|embed)|api/v\d/videos|w)/)(?P<id>[\da-zA-Z]{22}|[\da-fA-F]{8}-[\da-fA-F]{4}-[\da-fA-F]{4}-[\da-fA-F]{4}-[\da-fA-F]{12})",
    )
    .expect("valid PeerTubeIE regex")
});

static PEERTUBE_PLAYLIST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?P<host>[^/?#]+)/(?P<type>a|c|w/p)/(?P<id>[^/?#]+)")
        .expect("valid PeerTubePlaylistIE regex")
});

/// PeerTube video extractor (`PeerTube`).
#[derive(Debug, Default, Clone, Copy)]
pub struct PeerTubeIE;

/// PeerTube playlist/account/channel extractor (`PeerTube:Playlist`).
#[derive(Debug, Default, Clone, Copy)]
pub struct PeerTubePlaylistIE;

impl PeerTubeIE {
    pub fn extract_host_and_id(url: &str) -> Option<(String, String)> {
        let caps = PEERTUBE_RE.captures(url)?;
        let host = caps
            .name("host")
            .or_else(|| caps.name("host_2"))?
            .as_str()
            .to_owned();
        let id = caps.name("id")?.as_str().to_owned();
        Some((host, id))
    }

    pub fn extract_id(url: &str) -> Option<String> {
        Self::extract_host_and_id(url).map(|(_, id)| id)
    }
}

impl PeerTubePlaylistIE {
    pub fn extract_id(url: &str) -> Option<String> {
        PEERTUBE_PLAYLIST_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

/// Parse PeerTube `/api/v1/videos/<id>` JSON into an `InfoDict`.
pub fn parse_peertube_video(
    raw_json: &str,
    host: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let data = parse_json_value(raw_json, "PeerTube video JSON")?;

    let id = dig_id(&data, &["uuid"])
        .or_else(|| dig_id(&data, &["shortUUID"]))
        .unwrap_or_else(|| video_id.to_owned());
    let title = dig_str(&data, &["name"])
        .map(str::to_owned)
        .ok_or_else(|| ExtractorError::MissingField("name".to_owned()))?;

    let base_origin = format!("https://{host}");
    let resolve_url = |path: &str| -> Option<String> {
        clean_url(path).or_else(|| {
            if path.starts_with('/') {
                Some(format!("{base_origin}{path}"))
            } else {
                None
            }
        })
    };

    let mut formats = Vec::new();
    let mut is_live = false;

    if let Some(playlists) = dig(&data, &["streamingPlaylists"]).and_then(Value::as_array) {
        for pl in playlists {
            if let Some(pl_url) = dig_str(pl, &["playlistUrl"]).and_then(resolve_url) {
                is_live = true;
                formats.push(Format {
                    format_id: "hls".to_owned(),
                    url: pl_url,
                    ext: "mp4".to_owned(),
                    protocol: Some("m3u8_native".to_owned()),
                    ..Format::default()
                });
            }
            if let Some(pl_files) = dig(pl, &["files"]).and_then(Value::as_array) {
                for f in pl_files {
                    if let Some(fmt) = parse_peertube_file(f) {
                        is_live = false;
                        formats.push(fmt);
                    }
                }
            }
        }
    }

    if let Some(files) = dig(&data, &["files"]).and_then(Value::as_array) {
        for f in files {
            if let Some(fmt) = parse_peertube_file(f) {
                is_live = false;
                formats.push(fmt);
            }
        }
    }

    let mut thumbnails = Vec::new();
    for key in ["thumbnailPath", "previewPath"] {
        if let Some(t_url) = dig_str(&data, &[key]).and_then(resolve_url) {
            let mut t = simple_thumbnail(t_url);
            t.id = Some(key.to_owned());
            thumbnails.push(t);
        }
    }

    let tags = dig(&data, &["tags"])
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();

    let categories = dig_str(&data, &["category", "label"])
        .map(|c| vec![c.to_owned()])
        .unwrap_or_default();

    let mut info = InfoDict {
        id: id.clone(),
        title,
        webpage_url: Some(
            url.map(str::to_owned)
                .unwrap_or_else(|| format!("{base_origin}/w/{id}")),
        ),
        extractor: Some("PeerTube".to_owned()),
        extractor_key: Some("PeerTube".to_owned()),
        description: dig_str(&data, &["description"]).map(str::to_owned),
        duration: dig_f64(&data, &["duration"]),
        view_count: dig_u64(&data, &["views"]),
        like_count: dig_u64(&data, &["likes"]),
        uploader: dig_str(&data, &["account", "displayName"])
            .or_else(|| dig_str(&data, &["account", "name"]))
            .map(str::to_owned),
        uploader_id: dig_id(&data, &["account", "id"]),
        uploader_url: dig_url(&data, &["account", "url"]),
        channel: dig_str(&data, &["channel", "displayName"])
            .or_else(|| dig_str(&data, &["channel", "name"]))
            .map(str::to_owned),
        channel_id: dig_id(&data, &["channel", "id"]),
        channel_url: dig_url(&data, &["channel", "url"]),
        is_live: Some(is_live),
        ext: Some("mp4".to_owned()),
        formats,
        thumbnails,
        tags,
        categories,
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut info, dig_str(&data, &["publishedAt"]));

    if let Some(lang) = dig_str(&data, &["language", "id"]) {
        info.extra
            .insert("language".to_owned(), Value::String(lang.to_owned()));
    }
    if let Some(license) = dig_str(&data, &["licence", "label"]) {
        info.extra
            .insert("license".to_owned(), Value::String(license.to_owned()));
    }

    if let Some(captions) = dig(&data, &["captions"]).and_then(Value::as_array) {
        for cap in captions {
            if let Some(cap_url) = dig_str(cap, &["captionPath"]).and_then(resolve_url) {
                let lang = dig_str(cap, &["language", "id"]).unwrap_or("en").to_owned();
                let ext = url_ext(&cap_url).unwrap_or_else(|| "vtt".to_owned());
                info.subtitles
                    .entry(lang)
                    .or_default()
                    .push(make_subtitle(cap_url, ext, None));
            }
        }
    }

    Ok(info)
}

fn parse_peertube_file(file: &Value) -> Option<Format> {
    let file_url = dig_url(file, &["fileUrl"])?;
    let label = dig_str(file, &["resolution", "label"])
        .unwrap_or("mp4")
        .to_owned();
    let height = label
        .strip_suffix('p')
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|&h| h > 0);
    let is_audio = label == "0p";
    Some(Format {
        format_id: label,
        url: file_url.clone(),
        ext: url_ext(&file_url).unwrap_or_else(|| "mp4".to_owned()),
        height,
        fps: (!is_audio).then(|| dig_f64(file, &["fps"])).flatten(),
        filesize: dig_u64(file, &["size"]),
        vcodec: is_audio.then(|| "none".to_owned()),
        width: dig_u32(file, &["width"]),
        ..Format::default()
    })
}

/// Parse PeerTube playlist/channel/account `/videos` JSON (`data[]`) into a playlist `InfoDict`.
pub fn parse_peertube_playlist(
    raw_json: &str,
    host: &str,
    list_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "PeerTube playlist JSON")?;
    let data = dig(&root, &["data"])
        .and_then(Value::as_array)
        .ok_or_else(|| ExtractorError::MissingField("data".to_owned()))?;

    let mut entries = Vec::new();
    for item in data {
        let video = dig(item, &["video"]).unwrap_or(item);
        let Some(short_uuid) = dig_id(video, &["shortUUID"]).or_else(|| dig_id(video, &["uuid"]))
        else {
            continue;
        };
        let title = dig_str(video, &["name"])
            .map(str::to_owned)
            .unwrap_or_else(|| short_uuid.clone());
        let video_url = format!("https://{host}/w/{short_uuid}");
        entries.push(InfoDict {
            id: short_uuid,
            title,
            url: Some(video_url.clone()),
            webpage_url: Some(video_url),
            extractor: Some("PeerTube".to_owned()),
            extractor_key: Some("PeerTube".to_owned()),
            duration: dig_f64(video, &["duration"]),
            ..InfoDict::default()
        });
    }

    let title = dig_str(&root, &["displayName"])
        .map(str::to_owned)
        .unwrap_or_else(|| list_id.to_owned());
    let webpage_url = url
        .map(str::to_owned)
        .unwrap_or_else(|| format!("https://{host}/w/p/{list_id}"));
    let mut info = build_playlist_info(
        list_id.to_owned(),
        title,
        "PeerTube:Playlist",
        &webpage_url,
        entries,
    );
    info.description = dig_str(&root, &["description"]).map(str::to_owned);
    Ok(info)
}

impl InfoExtractor for PeerTubeIE {
    fn ie_key(&self) -> &'static str {
        "PeerTube"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_host_and_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (host, video_id) = Self::extract_host_and_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "PeerTubeIE")?;
        parse_peertube_video(raw, &host, &video_id, Some(url))
    }
}

impl InfoExtractor for PeerTubePlaylistIE {
    fn ie_key(&self) -> &'static str {
        "PeerTube:Playlist"
    }

    fn suitable(&self, url: &str) -> bool {
        PEERTUBE_PLAYLIST_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let caps = PEERTUBE_PLAYLIST_RE
            .captures(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let host = caps
            .name("host")
            .map(|m| m.as_str())
            .unwrap_or("framatube.org");
        let list_id = caps.name("id").map(|m| m.as_str()).unwrap_or("");
        let raw = require_json_from_ctx(ctx, "PeerTubePlaylistIE")?;
        parse_peertube_playlist(raw, host, list_id, Some(url))
    }
}
