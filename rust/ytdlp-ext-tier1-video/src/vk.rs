//! VK and VK Play extractors (`VKIE`, `VKUserVideosIE`, `VKWallPostIE`, `VKPlayIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    build_playlist_info, clean_html, clean_url, dig, dig_bool, dig_f64, dig_i64, dig_id, dig_str,
    dig_u64, dig_url, make_subtitle, parse_json_value, require_json_from_ctx, set_unix_timestamp,
    simple_thumbnail, unescape_html,
};

static VK_EMBED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:(?:(?:m|new|vksport)\.)?vk(?:(?:video)?\.ru|\.com)/video_|(?:www\.)?daxab\.com/)ext\.php\?.*?\boid=(?P<oid>-?\d+).*?\bid=(?P<id>\d+)",
    )
    .expect("valid VK embed regex")
});

static VK_VIDEO_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:(?:(?:m|new|vksport)\.)?vk(?:(?:video)?\.ru|\.com)/(?:.+?\?.*?z=)?(?:video|clip)|(?:www\.)?daxab\.com/embed/)(?P<videoid>-?\d+_\d+)",
    )
    .expect("valid VK video regex")
});

static VK_USER_PLAYLIST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:(?:m|new)\.)?vk(?:video\.ru|\.com/video)/playlist/(?P<id>-?\d+_-?\d+)",
    )
    .expect("valid VKUserVideosIE playlist regex")
});

static VK_USER_HANDLE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:(?:m|new)\.)?vk(?:video\.ru|\.com/video)/(?P<id>@[^/?#]+)(?:/all)?/?(?:[?#]|$)")
        .expect("valid VKUserVideosIE handle regex")
});

static VK_WALL_POST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:(?:m|new)\.)?vk\.com/(?:[^?]+\?.*\bw=)?wall(?P<id>-?\d+_\d+)")
        .expect("valid VKWallPostIE regex")
});

static VKPLAY_RECORD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:vkplay\.live|live\.vk(?:play|video)\.ru)/(?P<username>[^/#?]+)/record/(?P<id>[\da-f-]+)",
    )
    .expect("valid VKPlayIE regex")
});

static VK_HEIGHT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:url|cache)(\d+)").expect("valid height regex"));

static VK_DATA_AUDIO_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"data-audio="([^"]+)""#).expect("valid data-audio regex"));

static VK_VIDEO_LINK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"<a[^>]+href=["'](/video(?:-?[\d_]+)[^"']*)["']"#).expect("valid video link regex")
});

/// VK video extractor (`vk`).
#[derive(Debug, Default, Clone, Copy)]
pub struct VKIE;

/// VK user/channel videos extractor (`vk:uservideos`).
#[derive(Debug, Default, Clone, Copy)]
pub struct VKUserVideosIE;

/// VK wall post extractor (`vk:wallpost`).
#[derive(Debug, Default, Clone, Copy)]
pub struct VKWallPostIE;

/// VK Play VOD record extractor (`vkplay`).
#[derive(Debug, Default, Clone, Copy)]
pub struct VKPlayIE;

impl VKIE {
    pub fn extract_id(url: &str) -> Option<String> {
        if let Some(caps) = VK_VIDEO_RE.captures(url) {
            return caps.name("videoid").map(|m| m.as_str().to_owned());
        }
        if let Some(caps) = VK_EMBED_RE.captures(url) {
            let oid = caps.name("oid")?.as_str();
            let id = caps.name("id")?.as_str();
            return Some(format!("{oid}_{id}"));
        }
        None
    }
}

impl VKUserVideosIE {
    pub fn extract_id(url: &str) -> Option<String> {
        if let Some(caps) = VK_USER_PLAYLIST_RE.captures(url) {
            return caps.name("id").map(|m| m.as_str().to_owned());
        }
        if url.contains("z=video") {
            return None;
        }
        VK_USER_HANDLE_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl VKWallPostIE {
    pub fn extract_id(url: &str) -> Option<String> {
        VK_WALL_POST_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl VKPlayIE {
    pub fn extract_id(url: &str) -> Option<String> {
        VKPLAY_RECORD_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

/// Parse VK player JSON (`playerParams` or `player.params[0]`) into an `InfoDict`.
pub fn parse_vk_player(
    raw_json: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "VK player JSON")?;
    let data = dig(&root, &["params", "0"])
        .or_else(|| root.get("params").and_then(|p| p.get(0)))
        .unwrap_or(&root);

    let id = dig_id(data, &["vid"])
        .and_then(|vid| dig_id(data, &["oid"]).map(|oid| format!("{oid}_{vid}")))
        .unwrap_or_else(|| video_id.to_owned());

    let title = dig_str(data, &["md_title"])
        .map(unescape_html)
        .ok_or_else(|| ExtractorError::MissingField("md_title".to_owned()))?;

    let uploader = dig_str(data, &["md_author"]).map(unescape_html);
    let uploader_id = dig_id(data, &["author_id"]).or_else(|| dig_id(data, &["oid"]));
    let duration = dig_f64(data, &["duration"]);
    let is_live = dig_i64(data, &["live"]).map(|v| v == 2);

    let mut thumbnails = Vec::new();
    for key in [
        "jpg",
        "first_frame_1280",
        "first_frame_800",
        "first_frame_320",
    ] {
        if let Some(t_url) = dig_url(data, &[key]) {
            let mut t = simple_thumbnail(t_url);
            t.id = Some(key.to_owned());
            thumbnails.push(t);
        }
    }

    let mut formats = Vec::new();
    if let Some(obj) = data.as_object() {
        for (format_id, val) in obj {
            let Some(fmt_url) = val.as_str().and_then(clean_url) else {
                continue;
            };
            if format_id.starts_with("url")
                || format_id.starts_with("cache")
                || matches!(
                    format_id.as_str(),
                    "extra_data" | "live_mp4" | "postlive_mp4"
                )
            {
                let height = VK_HEIGHT_RE
                    .captures(format_id)
                    .and_then(|c| c.get(1))
                    .and_then(|m| m.as_str().parse::<u32>().ok());
                formats.push(Format {
                    format_id: format_id.clone(),
                    url: fmt_url,
                    ext: "mp4".to_owned(),
                    height,
                    source_preference: Some(1),
                    ..Format::default()
                });
            } else if format_id.starts_with("hls") && format_id != "hls_live_playback" {
                formats.push(Format {
                    format_id: format_id.clone(),
                    url: fmt_url,
                    ext: "mp4".to_owned(),
                    protocol: Some("m3u8_native".to_owned()),
                    ..Format::default()
                });
            } else if format_id.starts_with("dash") && !format_id.contains("live") {
                formats.push(Format {
                    format_id: format_id.clone(),
                    url: fmt_url,
                    ext: "mp4".to_owned(),
                    protocol: Some("mpd".to_owned()),
                    ..Format::default()
                });
            }
        }
    }

    let mut info = InfoDict {
        id: id.clone(),
        title,
        webpage_url: Some(
            url.map(str::to_owned)
                .unwrap_or_else(|| format!("https://vk.com/video{id}")),
        ),
        extractor: Some("vk".to_owned()),
        extractor_key: Some("VK".to_owned()),
        description: dig_str(data, &["desc"]).and_then(clean_html),
        uploader,
        uploader_id,
        duration,
        is_live,
        live_status: is_live.map(|l| if l { "is_live" } else { "not_live" }.to_owned()),
        ext: Some("mp4".to_owned()),
        formats,
        thumbnails,
        ..InfoDict::default()
    };
    set_unix_timestamp(&mut info, dig_i64(data, &["date"]));

    if let Some(subs) = dig(data, &["subs"]).and_then(Value::as_array) {
        for sub in subs {
            if let Some(sub_url) = dig_url(sub, &["url"]) {
                let lang = dig_str(sub, &["lang"]).unwrap_or("und").to_owned();
                let title = dig_str(sub, &["title"]).map(str::to_owned);
                info.subtitles
                    .entry(lang)
                    .or_default()
                    .push(make_subtitle(sub_url, "srt", title));
            }
        }
    }

    Ok(info)
}

/// Parse VK user videos/playlist JSON (`load_videos_silent` payload) into a playlist `InfoDict`.
pub fn parse_vk_user_videos(
    raw_json: &str,
    list_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "VK user videos JSON")?;
    let list = dig(&root, &["list"])
        .and_then(Value::as_array)
        .or_else(|| root.as_array())
        .ok_or_else(|| ExtractorError::MissingField("list".to_owned()))?;

    let mut entries = Vec::new();
    for item in list {
        if let Some(arr) = item.as_array()
            && arr.len() >= 2
            && let (Some(oid), Some(vid)) = (arr[0].as_i64(), arr[1].as_i64())
        {
            let full_id = format!("{oid}_{vid}");
            let title = arr
                .get(3)
                .and_then(Value::as_str)
                .map(unescape_html)
                .unwrap_or_else(|| full_id.clone());
            entries.push(InfoDict {
                id: full_id.clone(),
                title,
                url: Some(format!("https://vk.com/video{full_id}")),
                webpage_url: Some(format!("https://vk.com/video{full_id}")),
                extractor: Some("vk".to_owned()),
                extractor_key: Some("VK".to_owned()),
                ..InfoDict::default()
            });
        }
    }

    let webpage_url = url
        .map(str::to_owned)
        .unwrap_or_else(|| format!("https://vk.com/video/{list_id}"));
    let title = dig_str(&root, &["title"])
        .map(str::to_owned)
        .unwrap_or_else(|| format!("VK videos {list_id}"));
    let mut info = build_playlist_info(
        list_id.to_owned(),
        title,
        "VKUserVideos",
        &webpage_url,
        entries,
    );
    info.extractor = Some("vk:uservideos".to_owned());
    Ok(info)
}

/// Parse a VK wall post HTML snippet containing `data-audio="..."` and/or `/video...` links.
pub fn parse_vk_wall_post(
    raw_html: &str,
    post_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let mut entries = Vec::new();

    for caps in VK_DATA_AUDIO_RE.captures_iter(raw_html) {
        let json_str = unescape_html(caps.get(1).map(|m| m.as_str()).unwrap_or(""));
        if let Ok(audio) = parse_json_value(&json_str, "VK wall audio")
            && let Some(audio_url) = dig_url(&audio, &["url"])
        {
            let owner_id = dig_id(&audio, &["owner_id"]).unwrap_or_default();
            let id = dig_id(&audio, &["id"]).unwrap_or_default();
            let full_id = format!("{owner_id}_{id}");
            let title = dig_str(&audio, &["title"])
                .map(unescape_html)
                .unwrap_or_default();
            let artist = dig_str(&audio, &["artist"])
                .map(unescape_html)
                .unwrap_or_default();
            let combined_title = match (artist.is_empty(), title.is_empty()) {
                (false, false) => format!("{artist} - {title}"),
                (false, true) => artist,
                (true, false) => title,
                (true, true) => full_id.clone(),
            };
            entries.push(InfoDict {
                id: full_id,
                title: combined_title,
                duration: dig_f64(&audio, &["duration"]),
                formats: vec![Format {
                    format_id: "audio".to_owned(),
                    url: audio_url,
                    ext: "m4a".to_owned(),
                    vcodec: Some("none".to_owned()),
                    acodec: Some("mp3".to_owned()),
                    ..Format::default()
                }],
                ..InfoDict::default()
            });
        }
    }

    for caps in VK_VIDEO_LINK_RE.captures_iter(raw_html) {
        if let Some(path) = caps.get(1).map(|m| m.as_str()) {
            let full_url = format!("https://vk.com{path}");
            let vid = path.trim_start_matches("/video").to_owned();
            entries.push(InfoDict {
                id: vid.clone(),
                title: vid,
                url: Some(full_url.clone()),
                webpage_url: Some(full_url),
                extractor: Some("vk".to_owned()),
                extractor_key: Some("VK".to_owned()),
                ..InfoDict::default()
            });
        }
    }

    let webpage_url = url
        .map(str::to_owned)
        .unwrap_or_else(|| format!("https://vk.com/wall{post_id}"));
    let mut info = build_playlist_info(
        post_id.to_owned(),
        format!("Wall post {post_id}"),
        "VKWallPost",
        &webpage_url,
        entries,
    );
    info.extractor = Some("vk:wallpost".to_owned());
    Ok(info)
}

/// Parse VK Play VOD record JSON (`data.record` or direct record object) into an `InfoDict`.
pub fn parse_vkplay_record(
    raw_json: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "VK Play record JSON")?;
    let record = dig(&root, &["data", "record"]).unwrap_or(&root);

    let id = dig_id(record, &["id"]).unwrap_or_else(|| video_id.to_owned());
    let title = dig_str(record, &["title"])
        .map(str::to_owned)
        .ok_or_else(|| ExtractorError::MissingField("title".to_owned()))?;

    let uploader = dig_str(record, &["user", "nick"])
        .or_else(|| dig_str(record, &["blog", "owner", "nick"]))
        .map(str::to_owned);
    let uploader_id =
        dig_id(record, &["user", "id"]).or_else(|| dig_id(record, &["blog", "owner", "id"]));

    let mut thumbnails = Vec::new();
    if let Some(t_url) = dig_url(record, &["previewUrl"]) {
        thumbnails.push(simple_thumbnail(t_url));
    }

    let mut formats = Vec::new();
    if let Some(player_urls) = dig(record, &["data", "0", "playerUrls"])
        .or_else(|| {
            record
                .get("data")
                .and_then(|d| d.get(0))
                .and_then(|v| v.get("playerUrls"))
        })
        .and_then(Value::as_array)
    {
        for stream in player_urls {
            let Some(stream_url) = dig_url(stream, &["url"]) else {
                continue;
            };
            let format_id = dig_str(stream, &["type"]).unwrap_or("unknown").to_owned();
            if matches!(format_id.as_str(), "hls" | "live_hls" | "live_playback_hls")
                || stream_url.contains(".m3u8")
            {
                formats.push(Format {
                    format_id,
                    url: stream_url,
                    ext: "mp4".to_owned(),
                    protocol: Some("m3u8_native".to_owned()),
                    ..Format::default()
                });
            } else if format_id == "dash" {
                formats.push(Format {
                    format_id,
                    url: stream_url,
                    ext: "mp4".to_owned(),
                    protocol: Some("mpd".to_owned()),
                    ..Format::default()
                });
            } else if !matches!(format_id.as_str(), "live_dash" | "live_playback_dash") {
                let (width, height) = match format_id.as_str() {
                    "tiny" => (Some(256), Some(144)),
                    "lowest" => (Some(426), Some(240)),
                    "low" => (Some(640), Some(360)),
                    "medium" => (Some(852), Some(480)),
                    "high" => (Some(1280), Some(720)),
                    "full_hd" => (Some(1920), Some(1080)),
                    "quad_hd" => (Some(2560), Some(1440)),
                    _ => (None, None),
                };
                formats.push(Format {
                    format_id,
                    url: stream_url,
                    ext: "mp4".to_owned(),
                    width,
                    height,
                    ..Format::default()
                });
            }
        }
    }

    let mut info = InfoDict {
        id: id.clone(),
        title,
        webpage_url: Some(
            url.map(str::to_owned)
                .unwrap_or_else(|| format!("https://vkplay.live/record/{id}")),
        ),
        extractor: Some("vkplay".to_owned()),
        extractor_key: Some("VKPlay".to_owned()),
        uploader,
        uploader_id,
        duration: dig_f64(record, &["duration"]),
        view_count: dig_u64(record, &["count", "views"]),
        like_count: dig_u64(record, &["count", "likes"]),
        is_live: dig_bool(record, &["isOnline"]),
        categories: dig_str(record, &["category", "title"])
            .map(|c| vec![c.to_owned()])
            .unwrap_or_default(),
        ext: Some("mp4".to_owned()),
        formats,
        thumbnails,
        ..InfoDict::default()
    };
    set_unix_timestamp(&mut info, dig_i64(record, &["startTime"]));
    Ok(info)
}

impl InfoExtractor for VKIE {
    fn ie_key(&self) -> &'static str {
        "vk"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "VKIE")?;
        parse_vk_player(raw, &video_id, Some(url))
    }
}

impl InfoExtractor for VKUserVideosIE {
    fn ie_key(&self) -> &'static str {
        "vk:uservideos"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let list_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "VKUserVideosIE")?;
        parse_vk_user_videos(raw, &list_id, Some(url))
    }
}

impl InfoExtractor for VKWallPostIE {
    fn ie_key(&self) -> &'static str {
        "vk:wallpost"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let post_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "VKWallPostIE")?;
        parse_vk_wall_post(raw, &post_id, Some(url))
    }
}

impl InfoExtractor for VKPlayIE {
    fn ie_key(&self) -> &'static str {
        "vkplay"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "VKPlayIE")?;
        parse_vkplay_record(raw, &video_id, Some(url))
    }
}
