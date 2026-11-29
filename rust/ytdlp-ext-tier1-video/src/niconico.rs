//! Niconico extractors (`NiconicoIE`, `NiconicoPlaylistIE`, `NiconicoUserIE`, `NiconicoLiveIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    build_playlist_info, clean_html, dig, dig_bool, dig_f64, dig_id, dig_str, dig_u32, dig_u64,
    dig_url, parse_json_value, require_json_from_ctx, set_iso8601_timestamp, simple_thumbnail,
    unescape_html, url_ext,
};

static NICONICO_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:(?:embed|sp|www)\.)?nicovideo\.jp/(?:shorts|watch)/(?P<id>(?:[a-z]{2})?\d+)",
    )
    .expect("valid NiconicoIE regex")
});

static NICONICO_PLAYLIST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:(?:www\.|sp\.)?nicovideo\.jp|nico\.ms)/(?:user/\d+/)?(?:my/)?mylist/(?:#/)?(?P<id>\d+)",
    )
    .expect("valid NiconicoPlaylistIE regex")
});

static NICONICO_USER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?nicovideo\.jp/user/(?P<id>\d+)(?:/video)?/?(?:$|[#?])")
        .expect("valid NiconicoUserIE regex")
});

static NICONICO_LIVE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:sp\.)?live2?\.nicovideo\.jp/(?:watch|gate)/(?P<id>lv\d+)")
        .expect("valid NiconicoLiveIE regex")
});

static EMBEDDED_DATA_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"<script[^>]+id=["']embedded-data["'][^>]+data-props=["']([^"']+)["']"#)
        .expect("valid Niconico embedded-data regex")
});

/// Niconico video extractor (`niconico`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NiconicoIE;

/// Niconico mylist playlist extractor (`niconico:playlist`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NiconicoPlaylistIE;

/// Niconico user videos extractor (`niconico:user`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NiconicoUserIE;

/// Niconico live broadcast extractor (`niconico:live`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NiconicoLiveIE;

impl NiconicoIE {
    pub fn extract_id(url: &str) -> Option<String> {
        NICONICO_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl NiconicoPlaylistIE {
    pub fn extract_id(url: &str) -> Option<String> {
        NICONICO_PLAYLIST_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl NiconicoUserIE {
    pub fn extract_id(url: &str) -> Option<String> {
        NICONICO_USER_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl NiconicoLiveIE {
    pub fn extract_id(url: &str) -> Option<String> {
        NICONICO_LIVE_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

/// Parse Niconico `api/watch/v3` (or `v3_guest`) JSON into an `InfoDict`.
pub fn parse_niconico_watch(
    raw_json: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Niconico watch JSON")?;
    let api_data = dig(&root, &["data"]).unwrap_or(&root);

    if let Some(status) = dig_u64(&root, &["meta", "status"])
        && status != 200
    {
        let reason = dig_str(api_data, &["reasonCode"])
            .or_else(|| dig_str(&root, &["meta", "errorCode"]))
            .unwrap_or("API error");
        return Err(ExtractorError::extractor(
            format!("Niconico API error ({status}): {reason}"),
            true,
        ));
    }

    let video = dig(api_data, &["video"])
        .ok_or_else(|| ExtractorError::MissingField("data.video".to_owned()))?;

    let id = dig_id(video, &["id"]).unwrap_or_else(|| video_id.to_owned());
    let title = dig_str(video, &["title"])
        .map(str::to_owned)
        .ok_or_else(|| ExtractorError::MissingField("video.title".to_owned()))?;

    let description = dig_str(video, &["description"]).and_then(clean_html);
    let duration = dig_f64(video, &["duration"]);
    let view_count = dig_u64(video, &["count", "view"]);
    let like_count = dig_u64(video, &["count", "like"]);

    let owner_or_channel = dig(api_data, &["channel"]).or_else(|| dig(api_data, &["owner"]));
    let uploader = owner_or_channel
        .and_then(|o| dig_str(o, &["name"]).or_else(|| dig_str(o, &["nickname"])))
        .map(str::to_owned);
    let uploader_id = owner_or_channel.and_then(|o| dig_id(o, &["id"]));
    let channel = dig(api_data, &["channel"])
        .and_then(|c| dig_str(c, &["name"]))
        .map(str::to_owned)
        .or_else(|| uploader.clone());
    let channel_id = dig(api_data, &["channel"])
        .and_then(|c| dig_id(c, &["id"]))
        .or_else(|| uploader_id.clone());

    let mut thumbnails = Vec::new();
    if let Some(thumb_obj) = dig(video, &["thumbnail"]).and_then(Value::as_object) {
        for (key, val) in thumb_obj {
            if let Some(t_url) = val.as_str().and_then(crate::common::clean_url) {
                let mut t = simple_thumbnail(t_url);
                t.id = Some(key.clone());
                t.preference = Some(match key.as_str() {
                    "ogp" => 5,
                    "player" => 4,
                    "largeUrl" => 3,
                    "middleUrl" => 2,
                    "url" => 1,
                    _ => 0,
                });
                thumbnails.push(t);
            }
        }
    }

    let tags = dig(api_data, &["tag", "items"])
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|t| dig_str(t, &["name"]).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();

    let categories = dig_str(api_data, &["genre", "label"])
        .map(|g| vec![g.to_owned()])
        .unwrap_or_default();

    let mut formats = Vec::new();
    if let Some(hls_url) = dig_url(api_data, &["media", "domand", "hlsUrl"])
        .or_else(|| dig_url(api_data, &["media", "delivery", "hlsUrl"]))
    {
        formats.push(Format {
            format_id: "hls".to_owned(),
            url: hls_url,
            ext: "mp4".to_owned(),
            protocol: Some("m3u8_native".to_owned()),
            ..Format::default()
        });
    }
    if let Some(videos) = dig(api_data, &["media", "domand", "videos"]).and_then(Value::as_array) {
        for v in videos {
            if dig_bool(v, &["isAvailable"]) == Some(false) {
                continue;
            }
            if let Some(v_url) = dig_url(v, &["url"]) {
                let fid = dig_id(v, &["id"]).unwrap_or_else(|| "video".to_owned());
                formats.push(Format {
                    format_id: fid,
                    url: v_url,
                    ext: "mp4".to_owned(),
                    width: dig_u32(v, &["width"]),
                    height: dig_u32(v, &["height"]),
                    vbr: dig_f64(v, &["bitRate"]).map(|b| b / 1000.0),
                    quality: dig_f64(v, &["qualityLevel"]),
                    acodec: Some("none".to_owned()),
                    ..Format::default()
                });
            }
        }
    }
    if let Some(audios) = dig(api_data, &["media", "domand", "audios"]).and_then(Value::as_array) {
        for a in audios {
            if dig_bool(a, &["isAvailable"]) == Some(false) {
                continue;
            }
            if let Some(a_url) = dig_url(a, &["url"]) {
                let fid = dig_id(a, &["id"]).unwrap_or_else(|| "audio".to_owned());
                formats.push(Format {
                    format_id: fid,
                    url: a_url,
                    ext: "m4a".to_owned(),
                    abr: dig_f64(a, &["bitRate"]).map(|b| b / 1000.0),
                    asr: dig_u32(a, &["samplingRate"]),
                    quality: dig_f64(a, &["qualityLevel"]),
                    vcodec: Some("none".to_owned()),
                    acodec: Some("aac".to_owned()),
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
                .unwrap_or_else(|| format!("https://www.nicovideo.jp/watch/{id}")),
        ),
        extractor: Some("niconico".to_owned()),
        extractor_key: Some("Niconico".to_owned()),
        description,
        uploader,
        uploader_id,
        channel,
        channel_id,
        duration,
        view_count,
        like_count,
        ext: Some("mp4".to_owned()),
        formats,
        thumbnails,
        tags,
        categories,
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut info, dig_str(video, &["registeredAt"]));
    if let Some(cc) = dig_u64(video, &["count", "comment"]) {
        info.extra.insert("comment_count".to_owned(), cc.into());
    }
    Ok(info)
}

/// Parse Niconico `v2/mylists/<id>` JSON into a playlist `InfoDict`.
pub fn parse_niconico_mylist(
    raw_json: &str,
    list_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Niconico mylist JSON")?;
    let mylist = dig(&root, &["data", "mylist"]).unwrap_or(&root);

    let id = dig_id(mylist, &["id"]).unwrap_or_else(|| list_id.to_owned());
    let title = dig_str(mylist, &["name"])
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Mylist {id}"));
    let description = dig_str(mylist, &["description"]).map(str::to_owned);
    let uploader = dig_str(mylist, &["owner", "name"])
        .or_else(|| dig_str(mylist, &["owner", "user", "nickname"]))
        .map(str::to_owned);
    let uploader_id = dig_id(mylist, &["owner", "id"]);

    let mut entries = Vec::new();
    if let Some(items) = dig(mylist, &["items"]).and_then(Value::as_array) {
        for item in items {
            let video = dig(item, &["video"]).unwrap_or(item);
            let Some(vid) = dig_id(video, &["id"]) else {
                continue;
            };
            let v_title = dig_str(video, &["title"])
                .map(str::to_owned)
                .unwrap_or_else(|| vid.clone());
            let mut entry = InfoDict {
                id: vid.clone(),
                title: v_title,
                url: Some(format!("https://www.nicovideo.jp/watch/{vid}")),
                webpage_url: Some(format!("https://www.nicovideo.jp/watch/{vid}")),
                extractor: Some("niconico".to_owned()),
                extractor_key: Some("Niconico".to_owned()),
                description: dig_str(video, &["shortDescription"]).map(str::to_owned),
                duration: dig_f64(video, &["duration"]),
                view_count: dig_u64(video, &["count", "view"]),
                uploader: dig_str(video, &["owner", "name"])
                    .or_else(|| dig_str(video, &["owner", "user", "nickname"]))
                    .map(str::to_owned),
                uploader_id: dig_id(video, &["owner", "id"]),
                ..InfoDict::default()
            };
            if let Some(t_url) = dig_url(video, &["thumbnail", "nHdUrl"])
                .or_else(|| dig_url(video, &["thumbnail", "largeUrl"]))
                .or_else(|| dig_url(video, &["thumbnail", "url"]))
            {
                entry.thumbnails.push(simple_thumbnail(t_url));
            }
            entries.push(entry);
        }
    }

    let webpage_url = url
        .map(str::to_owned)
        .unwrap_or_else(|| format!("https://www.nicovideo.jp/mylist/{id}"));
    let mut info = build_playlist_info(id, title, "NiconicoPlaylist", &webpage_url, entries);
    info.extractor = Some("niconico:playlist".to_owned());
    info.description = description;
    info.uploader = uploader;
    info.uploader_id = uploader_id;
    Ok(info)
}

/// Parse Niconico `v2/users/<id>/videos` JSON into a playlist `InfoDict`.
pub fn parse_niconico_user_videos(
    raw_json: &str,
    user_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Niconico user videos JSON")?;
    let data = dig(&root, &["data"]).unwrap_or(&root);

    let mut entries = Vec::new();
    if let Some(items) = dig(data, &["items"]).and_then(Value::as_array) {
        for item in items {
            let essential = dig(item, &["essential"]).unwrap_or(item);
            let Some(vid) = dig_id(essential, &["id"]) else {
                continue;
            };
            let v_title = dig_str(essential, &["title"])
                .map(str::to_owned)
                .unwrap_or_else(|| vid.clone());
            entries.push(InfoDict {
                id: vid.clone(),
                title: v_title,
                url: Some(format!("https://www.nicovideo.jp/watch/{vid}")),
                webpage_url: Some(format!("https://www.nicovideo.jp/watch/{vid}")),
                extractor: Some("niconico".to_owned()),
                extractor_key: Some("Niconico".to_owned()),
                duration: dig_f64(essential, &["duration"]),
                view_count: dig_u64(essential, &["count", "view"]),
                ..InfoDict::default()
            });
        }
    }

    let webpage_url = url
        .map(str::to_owned)
        .unwrap_or_else(|| format!("https://www.nicovideo.jp/user/{user_id}"));
    let mut info = build_playlist_info(
        user_id.to_owned(),
        format!("Niconico user {user_id}"),
        "NiconicoUser",
        &webpage_url,
        entries,
    );
    info.extractor = Some("niconico:user".to_owned());
    Ok(info)
}

/// Parse Niconico Live `embedded-data` JSON (or HTML containing `<script id="embedded-data" data-props="...">`).
pub fn parse_niconico_live(
    raw: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let json_str = if raw.trim_start().starts_with('{') {
        raw.to_owned()
    } else {
        let caps = EMBEDDED_DATA_RE
            .captures(raw)
            .ok_or_else(|| ExtractorError::MissingField("embedded-data data-props".to_owned()))?;
        unescape_html(caps.get(1).map(|m| m.as_str()).unwrap_or(""))
    };

    let data = parse_json_value(&json_str, "Niconico live embedded-data")?;
    let program = dig(&data, &["program"])
        .ok_or_else(|| ExtractorError::MissingField("program".to_owned()))?;

    let id = dig_id(program, &["nicoliveProgramId"]).unwrap_or_else(|| video_id.to_owned());
    let title = dig_str(program, &["title"])
        .map(str::to_owned)
        .ok_or_else(|| ExtractorError::MissingField("program.title".to_owned()))?;
    let description = dig_str(program, &["description"]).and_then(clean_html);
    let channel = dig_str(&data, &["socialGroup", "name"]).map(str::to_owned);
    let channel_id = dig_id(&data, &["socialGroup", "id"]);
    let channel_url = channel_id
        .as_ref()
        .map(|cid| format!("https://ch.nicovideo.jp/channel/{cid}"));
    let uploader = dig_str(program, &["supplier", "name"]).map(str::to_owned);
    let view_count = dig_u64(program, &["statistics", "watchCount"]);
    let timestamp = dig_i64_or_iso(program, &["beginTime"]);

    let mut thumbnails = Vec::new();
    if let Some(thumb_obj) = dig(program, &["thumbnail"]).and_then(Value::as_object) {
        for (name, val) in thumb_obj {
            if let Some(t_url) = val.as_str().and_then(crate::common::clean_url) {
                let mut t = simple_thumbnail(t_url);
                t.id = Some(name.clone());
                thumbnails.push(t);
            }
        }
    }

    let mut formats = Vec::new();
    if let Some(m3u8_url) =
        dig_url(&data, &["stream", "uri"]).or_else(|| dig_url(program, &["stream", "uri"]))
    {
        formats.push(Format {
            format_id: "hls".to_owned(),
            url: m3u8_url.clone(),
            ext: url_ext(&m3u8_url).unwrap_or_else(|| "mp4".to_owned()),
            protocol: Some("m3u8_native".to_owned()),
            ..Format::default()
        });
    }

    let mut info = InfoDict {
        id: id.clone(),
        title,
        webpage_url: Some(
            url.map(str::to_owned)
                .unwrap_or_else(|| format!("https://live.nicovideo.jp/watch/{id}")),
        ),
        extractor: Some("niconico:live".to_owned()),
        extractor_key: Some("NiconicoLive".to_owned()),
        description,
        uploader,
        channel,
        channel_id,
        channel_url,
        view_count,
        timestamp,
        is_live: Some(true),
        live_status: Some("is_live".to_owned()),
        ext: Some("mp4".to_owned()),
        formats,
        thumbnails,
        ..InfoDict::default()
    };
    if let Some(ts) = timestamp {
        info.upload_date = Some(crate::common::format_utc_date(ts));
    }
    Ok(info)
}

fn dig_i64_or_iso(val: &Value, path: &[&str]) -> Option<i64> {
    crate::common::dig_i64(val, path).or_else(|| {
        dig_str(val, path)
            .and_then(crate::common::parse_iso8601_parts)
            .map(|(ts, _)| ts)
    })
}

impl InfoExtractor for NiconicoIE {
    fn ie_key(&self) -> &'static str {
        "niconico"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "NiconicoIE")?;
        parse_niconico_watch(raw, &video_id, Some(url))
    }
}

impl InfoExtractor for NiconicoPlaylistIE {
    fn ie_key(&self) -> &'static str {
        "niconico:playlist"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let list_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "NiconicoPlaylistIE")?;
        parse_niconico_mylist(raw, &list_id, Some(url))
    }
}

impl InfoExtractor for NiconicoUserIE {
    fn ie_key(&self) -> &'static str {
        "niconico:user"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let user_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "NiconicoUserIE")?;
        parse_niconico_user_videos(raw, &user_id, Some(url))
    }
}

impl InfoExtractor for NiconicoLiveIE {
    fn ie_key(&self) -> &'static str {
        "niconico:live"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "NiconicoLiveIE")?;
        parse_niconico_live(raw, &video_id, Some(url))
    }
}
