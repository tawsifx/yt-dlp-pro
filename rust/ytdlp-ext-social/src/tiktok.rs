//! TikTok extractors (`TikTokIe`, `TikTokUserIe`, `TikTokSoundIe`, `TikTokVmIe`,
//! `TikTokLiveIe`) matching `yt_dlp/extractor/tiktok.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::common::{
    determine_ext, extract_context_json, extract_script_json, proto_relative_url,
    timestamp_to_upload_date, truncate_string, value_as_f64, value_as_i64, value_as_str,
    value_as_u32, value_as_u64,
};

static TIKTOK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.|m\.)?tiktokv?\.com/(?:embed|(?:share|@(?P<user_id>[\w\.-]+)?)/video)/(?P<id>\d+)",
    )
    .expect("valid TikTok URL regex")
});

static TIKTOK_USER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:tiktokuser:|https?://(?:www\.)?tiktok\.com/@)(?P<id>[\w.-]+)/?(?:$|[#?])")
        .expect("valid TikTokUser URL regex")
});

static TIKTOK_SOUND_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?tiktok\.com/music/[\w\.-]+-(?P<id>\d+)(?:[/?#&]|$)")
        .expect("valid TikTokSound URL regex")
});

static TIKTOK_VM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:(?:vm|vt)\.tiktok\.com|(?:www\.)?tiktok\.com/t)/(?P<id>\w+)")
        .expect("valid TikTokVM URL regex")
});

static TIKTOK_LIVE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:(?:www\.)?tiktok\.com/@(?P<uploader>[\w.-]+)/live|m\.tiktok\.com/share/live/(?P<id>\d+))",
    )
    .expect("valid TikTokLive URL regex")
});

/// Main TikTok video extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct TikTokIe;

impl TikTokIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        TIKTOK_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for TikTokIe {
    fn ie_key(&self) -> &'static str {
        "TikTok"
    }

    fn suitable(&self, url: &str) -> bool {
        TIKTOK_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;

        if let Ok(json) = extract_context_json(ctx) {
            return parse_tiktok_json(&json, &video_id, url, self.ie_key());
        }

        if let Some(html) = ctx.webpage.as_deref()
            && let Some(json) = extract_tiktok_html_json(html)
        {
            return parse_tiktok_json(&json, &video_id, url, self.ie_key());
        }

        Err(ExtractorError::extractor(
            "Unable to extract TikTok video without JSON or webpage state",
            true,
        ))
    }
}

/// TikTok user profile extractor (`tiktok:user`).
#[derive(Debug, Default, Clone, Copy)]
pub struct TikTokUserIe;

impl TikTokUserIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        TIKTOK_USER_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for TikTokUserIe {
    fn ie_key(&self) -> &'static str {
        "TikTokUser"
    }

    fn suitable(&self, url: &str) -> bool {
        TIKTOK_USER_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let user_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;

        let json = if let Ok(j) = extract_context_json(ctx) {
            j
        } else if let Some(html) = ctx.webpage.as_deref() {
            extract_tiktok_html_json(html).ok_or_else(|| {
                ExtractorError::extractor("Unable to find TikTok user state in webpage", true)
            })?
        } else {
            return Err(ExtractorError::extractor(
                "No webpage or JSON provided for TikTokUser",
                true,
            ));
        };

        let user_detail = json
            .pointer("/__DEFAULT_SCOPE__/webapp.user-detail")
            .or_else(|| json.get("webapp.user-detail"))
            .unwrap_or(&json);
        let user = user_detail.pointer("/userInfo/user").unwrap_or(user_detail);
        let sec_uid = value_as_str(user.get("secUid")).unwrap_or_else(|| user_id.clone());
        let unique_id = value_as_str(user.get("uniqueId")).unwrap_or_else(|| user_id.clone());
        let nickname = value_as_str(user.get("nickname")).unwrap_or_else(|| unique_id.clone());

        let mut extra = IndexMap::new();
        extra.insert("_type".to_owned(), Value::String("playlist".to_owned()));
        if let Some(count) = value_as_u64(user_detail.pointer("/userInfo/stats/videoCount")) {
            extra.insert("playlist_count".to_owned(), Value::from(count));
        }

        Ok(InfoDict {
            id: sec_uid,
            title: nickname,
            webpage_url: Some(url.to_owned()),
            extractor: Some(self.ie_key().to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            uploader: Some(unique_id.clone()),
            uploader_id: value_as_str(user.get("id")),
            uploader_url: Some(format!("https://www.tiktok.com/@{unique_id}")),
            extra,
            ..Default::default()
        })
    }
}

/// TikTok sound / music extractor (`tiktok:sound`).
#[derive(Debug, Default, Clone, Copy)]
pub struct TikTokSoundIe;

impl TikTokSoundIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        TIKTOK_SOUND_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for TikTokSoundIe {
    fn ie_key(&self) -> &'static str {
        "TikTokSound"
    }

    fn suitable(&self, url: &str) -> bool {
        TIKTOK_SOUND_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let sound_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;

        let music = json
            .pointer("/musicInfo/music")
            .or_else(|| json.get("music"))
            .unwrap_or(&json);
        let title =
            value_as_str(music.get("title")).unwrap_or_else(|| format!("TikTok Sound {sound_id}"));
        let play_url = value_as_str(music.get("playUrl"));

        let formats = play_url
            .map(|u| {
                let ext = determine_ext(&u, "m4a");
                vec![Format {
                    format_id: "audio".to_owned(),
                    url: proto_relative_url(&u),
                    ext,
                    vcodec: Some("none".to_owned()),
                    acodec: Some("aac".to_owned()),
                    ..Default::default()
                }]
            })
            .unwrap_or_default();

        let mut extra = IndexMap::new();
        extra.insert("_type".to_owned(), Value::String("playlist".to_owned()));

        Ok(InfoDict {
            id: sound_id,
            title,
            webpage_url: Some(url.to_owned()),
            extractor: Some(self.ie_key().to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            uploader: value_as_str(music.get("authorName")),
            duration: value_as_f64(music.get("duration"), 1.0),
            formats,
            extra,
            ..Default::default()
        })
    }
}

/// TikTok short-link (`vm.tiktok.com` / `vt.tiktok.com` / `tiktok.com/t/`) extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct TikTokVmIe;

impl TikTokVmIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        TIKTOK_VM_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for TikTokVmIe {
    fn ie_key(&self) -> &'static str {
        "TikTokVM"
    }

    fn suitable(&self, url: &str) -> bool {
        TIKTOK_VM_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let short_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;

        if let Ok(json) = extract_context_json(ctx) {
            return parse_tiktok_json(&json, &short_id, url, self.ie_key());
        }
        if let Some(html) = ctx.webpage.as_deref()
            && let Some(json) = extract_tiktok_html_json(html)
        {
            return parse_tiktok_json(&json, &short_id, url, self.ie_key());
        }

        Err(ExtractorError::extractor(
            "TikTokVM short link requires resolved target webpage or JSON",
            true,
        ))
    }
}

/// TikTok Live stream extractor (`tiktok:live`).
#[derive(Debug, Default, Clone, Copy)]
pub struct TikTokLiveIe;

impl TikTokLiveIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<(Option<String>, Option<String>)> {
        let caps = TIKTOK_LIVE_RE.captures(url)?;
        let uploader = caps.name("uploader").map(|m| m.as_str().to_owned());
        let id = caps.name("id").map(|m| m.as_str().to_owned());
        Some((uploader, id))
    }
}

impl InfoExtractor for TikTokLiveIe {
    fn ie_key(&self) -> &'static str {
        "TikTokLive"
    }

    fn suitable(&self, url: &str) -> bool {
        TIKTOK_LIVE_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (uploader_hint, room_hint) =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;

        let json = if let Ok(j) = extract_context_json(ctx) {
            j
        } else if let Some(html) = ctx.webpage.as_deref() {
            extract_tiktok_html_json(html).ok_or_else(|| {
                ExtractorError::extractor("Unable to find TikTok Live state in webpage", true)
            })?
        } else {
            return Err(ExtractorError::extractor(
                "No webpage or JSON provided for TikTokLive",
                true,
            ));
        };

        parse_tiktok_live_json(
            &json,
            uploader_hint.as_deref(),
            room_hint.as_deref(),
            url,
            self.ie_key(),
        )
    }
}

fn extract_tiktok_html_json(html: &str) -> Option<Value> {
    extract_script_json(html, "__UNIVERSAL_DATA_FOR_REHYDRATION__")
        .or_else(|| extract_script_json(html, "SIGI_STATE"))
}

/// Parse TikTok web/app `aweme_detail` or `__UNIVERSAL_DATA_FOR_REHYDRATION__` JSON.
pub fn parse_tiktok_json(
    root: &Value,
    fallback_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let aweme = root
        .pointer("/__DEFAULT_SCOPE__/webapp.video-detail/itemInfo/itemStruct")
        .or_else(|| root.pointer("/itemInfo/itemStruct"))
        .or_else(|| root.get("aweme_detail"))
        .or_else(|| {
            root.pointer("/ItemModule")
                .and_then(Value::as_object)
                .and_then(|m| m.values().next())
        })
        .unwrap_or(root);

    let video_id = value_as_str(aweme.get("id").or_else(|| aweme.get("aweme_id")))
        .unwrap_or_else(|| fallback_id.to_owned());

    let mut formats = Vec::new();
    if let Some(video) = aweme.get("video") {
        let play_width = value_as_u32(video.get("width"));
        let play_height = value_as_u32(video.get("height"));

        if let Some(bitrates) = video.get("bitrateInfo").and_then(Value::as_array) {
            for binfo in bitrates {
                let addr = binfo.get("PlayAddr").unwrap_or(binfo);
                let vcodec = value_as_str(binfo.get("CodecType")).map(|c| c.to_ascii_lowercase());
                let tbr = value_as_f64(binfo.get("Bitrate"), 1000.0);
                let width = value_as_u32(addr.get("Width")).or(play_width);
                let height = value_as_u32(addr.get("Height")).or(play_height);
                let filesize = value_as_u64(addr.get("DataSize"));
                if let Some(url_list) = addr.get("UrlList").and_then(Value::as_array) {
                    for (idx, uval) in url_list.iter().enumerate() {
                        if let Some(vurl) = value_as_str(Some(uval)) {
                            formats.push(Format {
                                format_id: format!(
                                    "{}-{}",
                                    vcodec.as_deref().unwrap_or("h264"),
                                    idx
                                ),
                                url: proto_relative_url(&vurl),
                                ext: "mp4".to_owned(),
                                vcodec: vcodec.clone(),
                                width,
                                height,
                                tbr,
                                filesize,
                                protocol: Some("https".to_owned()),
                                ..Default::default()
                            });
                        }
                    }
                }
            }
        }

        if let Some(play_url) = value_as_str(
            video
                .get("playAddr")
                .or_else(|| video.pointer("/play_addr/url_list/0")),
        ) {
            formats.push(Format {
                format_id: "play".to_owned(),
                url: proto_relative_url(&play_url),
                ext: "mp4".to_owned(),
                width: play_width,
                height: play_height,
                protocol: Some("https".to_owned()),
                ..Default::default()
            });
        }

        if let Some(dl_url) = value_as_str(
            video
                .get("downloadAddr")
                .or_else(|| video.pointer("/download/url")),
        ) {
            formats.push(Format {
                format_id: "download".to_owned(),
                url: proto_relative_url(&dl_url),
                ext: "mp4".to_owned(),
                format_note: Some("watermarked".to_owned()),
                preference: Some(-2),
                protocol: Some("https".to_owned()),
                ..Default::default()
            });
        }
    }

    if let Some(audio_url) = value_as_str(
        aweme
            .pointer("/music/playUrl")
            .or_else(|| aweme.pointer("/music/play_url/url_list/0")),
    ) {
        let ext = determine_ext(&audio_url, "m4a");
        formats.push(Format {
            format_id: "audio".to_owned(),
            url: proto_relative_url(&audio_url),
            ext: ext.clone(),
            acodec: Some(if ext == "m4a" { "aac".to_owned() } else { ext }),
            vcodec: Some("none".to_owned()),
            protocol: Some("https".to_owned()),
            ..Default::default()
        });
    }

    if formats.is_empty() {
        return Err(ExtractorError::extractor(
            "No video formats found in TikTok metadata",
            true,
        ));
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(sub_infos) = aweme
        .pointer("/video/subtitleInfos")
        .and_then(Value::as_array)
    {
        for sub in sub_infos {
            if let Some(surl) = value_as_str(sub.get("Url")) {
                let lang =
                    value_as_str(sub.get("LanguageCodeName")).unwrap_or_else(|| "und".to_owned());
                let ext = value_as_str(sub.get("Format")).unwrap_or_else(|| "webvtt".to_owned());
                subtitles.entry(lang).or_default().push(Subtitle {
                    url: Some(proto_relative_url(&surl)),
                    ext,
                    ..Default::default()
                });
            }
        }
    }

    let mut thumbnails = Vec::new();
    for cover_id in ["thumbnail", "cover", "dynamicCover", "originCover"] {
        if let Some(cover_url) = value_as_str(
            aweme
                .pointer(&format!("/video/{cover_id}"))
                .or_else(|| aweme.get(cover_id)),
        ) {
            thumbnails.push(Thumbnail {
                id: Some(cover_id.to_owned()),
                url: proto_relative_url(&cover_url),
                preference: Some(if cover_id == "dynamicCover" { -2 } else { -1 }),
                ..Default::default()
            });
        }
    }

    let author = aweme
        .get("authorInfo")
        .or_else(|| aweme.get("author"))
        .unwrap_or(aweme);
    let channel = value_as_str(author.get("nickname"));
    let channel_id = value_as_str(author.get("authorSecId").or_else(|| author.get("secUid")));
    let uploader = value_as_str(author.get("uniqueId").or_else(|| author.get("author")));
    let uploader_id = value_as_str(
        author
            .get("authorId")
            .or_else(|| author.get("uid"))
            .or_else(|| author.get("id")),
    );
    let channel_url = channel_id
        .as_ref()
        .map(|cid| format!("https://www.tiktok.com/@{cid}"));
    let uploader_url = uploader
        .as_ref()
        .or(uploader_id.as_ref())
        .map(|u| format!("https://www.tiktok.com/@{u}"));

    let description = value_as_str(aweme.get("desc"));
    let title = description
        .as_deref()
        .filter(|d| !d.is_empty())
        .map(|d| truncate_string(d, 72))
        .unwrap_or_else(|| format!("TikTok video #{video_id}"));

    let timestamp = value_as_i64(aweme.get("createTime").or_else(|| aweme.get("create_time")));
    let duration = value_as_f64(aweme.pointer("/video/duration"), 1.0)
        .filter(|d| *d > 0.0)
        .or_else(|| value_as_f64(aweme.pointer("/music/duration"), 1.0));

    let stats = aweme.get("stats").or_else(|| aweme.get("statistics"));
    let view_count =
        value_as_u64(stats.and_then(|s| s.get("playCount").or_else(|| s.get("play_count"))));
    let like_count =
        value_as_u64(stats.and_then(|s| s.get("diggCount").or_else(|| s.get("digg_count"))));

    let mut extra = IndexMap::new();
    if let Some(rc) =
        value_as_u64(stats.and_then(|s| s.get("shareCount").or_else(|| s.get("share_count"))))
    {
        extra.insert("repost_count".to_owned(), Value::from(rc));
    }
    if let Some(cc) =
        value_as_u64(stats.and_then(|s| s.get("commentCount").or_else(|| s.get("comment_count"))))
    {
        extra.insert("comment_count".to_owned(), Value::from(cc));
    }
    if let Some(sc) =
        value_as_u64(stats.and_then(|s| s.get("collectCount").or_else(|| s.get("collect_count"))))
    {
        extra.insert("save_count".to_owned(), Value::from(sc));
    }

    Ok(InfoDict {
        id: video_id,
        title,
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        description,
        uploader,
        uploader_id,
        uploader_url,
        channel,
        channel_id,
        channel_url,
        duration,
        view_count,
        like_count,
        timestamp,
        upload_date: timestamp.and_then(timestamp_to_upload_date),
        ext: Some("mp4".to_owned()),
        formats,
        subtitles,
        thumbnails,
        extra,
        ..Default::default()
    })
}

/// Parse TikTok Live room JSON (`LiveRoom.liveRoomUserInfo` or `/webcast/room/info` response).
pub fn parse_tiktok_live_json(
    root: &Value,
    uploader_hint: Option<&str>,
    room_hint: Option<&str>,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let room_info = root
        .pointer("/LiveRoom/liveRoomUserInfo")
        .or_else(|| root.get("data"))
        .unwrap_or(root);
    let live_room = room_info.get("liveRoom").unwrap_or(room_info);
    let user = room_info
        .get("user")
        .or_else(|| room_info.get("owner"))
        .unwrap_or(room_info);

    let status = value_as_i64(live_room.get("status").or_else(|| room_info.get("status")));
    if let Some(st) = status
        && st != 2
    {
        return Err(ExtractorError::extractor(
            "This TikTok livestream has ended or user is not live",
            true,
        ));
    }

    let room_id = value_as_str(user.get("roomId").or_else(|| live_room.get("id_str")))
        .or_else(|| room_hint.map(str::to_owned))
        .ok_or_else(|| ExtractorError::MissingField("roomId".to_owned()))?;
    let uploader = value_as_str(user.get("uniqueId").or_else(|| user.get("display_id")))
        .or_else(|| uploader_hint.map(str::to_owned));
    let uploader_id = value_as_str(user.get("id").or_else(|| user.get("id_str")));
    let title =
        value_as_str(live_room.get("title")).unwrap_or_else(|| format!("TikTok Live {room_id}"));

    let mut formats = Vec::new();
    if let Some(flv_map) = live_room
        .pointer("/streamData/pull_data/stream_data")
        .and_then(Value::as_str)
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .and_then(|v| v.get("data").cloned())
        .and_then(|d| d.as_object().cloned())
    {
        for (quality, entry) in flv_map {
            if let Some(flv_url) = value_as_str(entry.pointer("/main/flv")) {
                formats.push(Format {
                    format_id: format!("flv-{quality}"),
                    url: flv_url,
                    ext: "flv".to_owned(),
                    protocol: Some("https".to_owned()),
                    ..Default::default()
                });
            }
            if let Some(hls_url) = value_as_str(entry.pointer("/main/hls")) {
                formats.push(Format {
                    format_id: format!("hls-{quality}"),
                    url: hls_url,
                    ext: "mp4".to_owned(),
                    protocol: Some("m3u8_native".to_owned()),
                    ..Default::default()
                });
            }
        }
    }
    if formats.is_empty()
        && let Some(hls) = value_as_str(live_room.pointer("/stream_url/hls_pull_url"))
    {
        formats.push(Format {
            format_id: "hls".to_owned(),
            url: hls,
            ext: "mp4".to_owned(),
            protocol: Some("m3u8_native".to_owned()),
            ..Default::default()
        });
    }

    Ok(InfoDict {
        id: room_id,
        title,
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        uploader_url: uploader
            .as_ref()
            .map(|u| format!("https://www.tiktok.com/@{u}")),
        uploader,
        uploader_id,
        is_live: Some(true),
        live_status: Some("is_live".to_owned()),
        ext: Some("mp4".to_owned()),
        formats,
        ..Default::default()
    })
}
