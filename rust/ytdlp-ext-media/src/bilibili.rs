//! Bilibili extractors (`bilibili.py`):
//! - `BiliBiliIE`
//! - `BiliBiliBangumiIE`
//! - `BilibiliSpaceVideoIE`
//! - `BiliLiveIE`

use std::sync::OnceLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Thumbnail,
};

use crate::util::{
    extract_json_after_marker, json_f64, json_i64, json_str, json_u64, make_format,
    mimetype_to_ext, parse_json_value, parse_resolution, timestamp_to_upload_date,
};

fn bilibili_valid_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)^https?://(?:www\.)?bilibili\.com/(?:video/|festival/[^/?#]+\?(?:[^#]*&)?bvid=)(?P<prefix>[aAbB][vV])(?P<id>[^/?#&]+)",
        )
        .expect("valid BiliBiliIE regex")
    })
}

fn bangumi_valid_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^https?://(?:www\.)?bilibili\.com/bangumi/play/ep(?P<id>\d+)")
            .expect("valid BiliBiliBangumiIE regex")
    })
}

fn space_video_valid_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^https?://space\.bilibili\.com/(?P<id>\d+)(?P<video>(?:/upload)?/video)?/?(?:[?#]|$)",
        )
        .expect("valid BilibiliSpaceVideoIE regex")
    })
}

fn live_valid_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^https?://live\.bilibili\.com/(?:blanc/)?(?P<id>\d+)")
            .expect("valid BiliLiveIE regex")
    })
}

/// Extract `(prefix, id)` from a `BiliBiliIE` URL (e.g. `("BV", "1xx411c7mD")`).
pub fn extract_bilibili_id(url: &str) -> Option<(String, String)> {
    let caps = bilibili_valid_re().captures(url)?;
    let prefix = caps.name("prefix")?.as_str().to_ascii_uppercase();
    let id = caps.name("id")?.as_str().to_owned();
    Some((prefix, id))
}

/// Extract episode ID from a `BiliBiliBangumiIE` URL.
pub fn extract_bangumi_id(url: &str) -> Option<String> {
    bangumi_valid_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract user mid from a `BilibiliSpaceVideoIE` URL.
pub fn extract_space_video_id(url: &str) -> Option<String> {
    space_video_valid_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract room ID from a `BiliLiveIE` URL.
pub fn extract_live_id(url: &str) -> Option<String> {
    live_valid_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Parse Bilibili `playurl` / `video_info` JSON (`dash` + `durl`) into `Format`s.
pub fn parse_bilibili_playinfo(play_info: &Value) -> Vec<Format> {
    static FMT_ID_RE: OnceLock<Regex> = OnceLock::new();
    let fmt_id_re =
        FMT_ID_RE.get_or_init(|| Regex::new(r"-(\d+)\.m4s\?").expect("valid format id regex"));

    let mut format_names: IndexMap<i64, String> = IndexMap::new();
    if let Some(arr) = play_info.get("support_formats").and_then(Value::as_array) {
        for item in arr {
            if let Some(q) = json_i64(item, "quality")
                && let Some(desc) =
                    json_str(item, "new_description").or_else(|| json_str(item, "display_desc"))
            {
                format_names.insert(q, desc.to_owned());
            }
        }
    }

    let mut formats = Vec::new();
    let mut audio_items: Vec<&Value> = Vec::new();
    if let Some(dash) = play_info.get("dash") {
        if let Some(arr) = dash.get("audio").and_then(Value::as_array) {
            audio_items.extend(arr.iter());
        }
        if let Some(arr) = dash
            .get("dolby")
            .and_then(|d| d.get("audio"))
            .and_then(Value::as_array)
        {
            audio_items.extend(arr.iter());
        }
        if let Some(flac) = dash.get("flac").and_then(|f| f.get("audio"))
            && flac.is_object()
        {
            audio_items.push(flac);
        }

        for audio in &audio_items {
            let Some(url) = json_str(audio, "baseUrl")
                .or_else(|| json_str(audio, "base_url"))
                .or_else(|| json_str(audio, "url"))
            else {
                continue;
            };
            let ext = mimetype_to_ext(
                json_str(audio, "mimeType").or_else(|| json_str(audio, "mime_type")),
            );
            let format_id = json_i64(audio, "id")
                .map(|id| id.to_string())
                .unwrap_or_else(|| "audio".to_owned());
            let mut fmt = make_format(format_id, url, ext);
            fmt.acodec = json_str(audio, "codecs").map(str::to_ascii_lowercase);
            fmt.vcodec = Some("none".to_owned());
            fmt.tbr = json_f64(audio, "bandwidth").map(|b| b / 1000.0);
            fmt.filesize = json_u64(audio, "size");
            formats.push(fmt);
        }

        let has_audio = !audio_items.is_empty();
        if let Some(videos) = dash.get("video").and_then(Value::as_array) {
            for video in videos {
                let Some(url) = json_str(video, "baseUrl")
                    .or_else(|| json_str(video, "base_url"))
                    .or_else(|| json_str(video, "url"))
                else {
                    continue;
                };
                let ext = mimetype_to_ext(
                    json_str(video, "mimeType").or_else(|| json_str(video, "mime_type")),
                );
                let qid = json_i64(video, "id");
                let format_id = fmt_id_re
                    .captures(url)
                    .and_then(|c| c.get(1).map(|m| m.as_str().to_owned()))
                    .or_else(|| qid.map(|id| id.to_string()))
                    .unwrap_or_else(|| "video".to_owned());
                let mut fmt = make_format(format_id, url, ext);
                fmt.fps = json_f64(video, "frameRate").or_else(|| json_f64(video, "frame_rate"));
                fmt.width = json_u64(video, "width").and_then(|v| u32::try_from(v).ok());
                fmt.height = json_u64(video, "height").and_then(|v| u32::try_from(v).ok());
                fmt.vcodec = json_str(video, "codecs").map(str::to_owned);
                fmt.acodec = if has_audio {
                    Some("none".to_owned())
                } else {
                    None
                };
                fmt.dynamic_range = match qid {
                    Some(126) => Some("DV".to_owned()),
                    Some(125) => Some("HDR10".to_owned()),
                    _ => None,
                };
                fmt.tbr = json_f64(video, "bandwidth").map(|b| b / 1000.0);
                fmt.filesize = json_u64(video, "size");
                fmt.quality = qid.map(|q| q as f64);
                fmt.format = qid.and_then(|q| format_names.get(&q).cloned());
                formats.push(fmt);
            }
        }
    }

    if let Some(durl) = play_info.get("durl").and_then(Value::as_array)
        && let Some(first) = durl.first()
        && let Some(url) = json_str(first, "url")
    {
        let q = json_i64(play_info, "quality");
        let format_id = q
            .map(|v| v.to_string())
            .unwrap_or_else(|| "durl".to_owned());
        let mut fmt = make_format(format_id, url, "mp4");
        let total_size: u64 = durl.iter().filter_map(|d| json_u64(d, "size")).sum();
        if total_size > 0 {
            fmt.filesize = Some(total_size);
        }
        fmt.quality = q.map(|v| v as f64);
        fmt.format_note = q.and_then(|v| format_names.get(&v).cloned());
        if let Some(note) = fmt.format_note.as_deref() {
            let (w, h) = parse_resolution(note);
            fmt.width = fmt.width.or(w);
            fmt.height = fmt.height.or(h);
        }
        if durl.len() > 1 {
            fmt.protocol = Some("http_dash_segments".to_owned());
        }
        formats.push(fmt);
    }

    formats
}

/// Parse Bilibili `window.__INITIAL_STATE__` JSON (or webpage containing it) into `InfoDict`.
pub fn parse_bilibili_initial_state(
    input: &str,
    fallback_id: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    static STATE_RE: OnceLock<Regex> = OnceLock::new();
    let state_re = STATE_RE.get_or_init(|| {
        Regex::new(r"window\.__INITIAL_STATE__\s*=").expect("valid initial state regex")
    });

    let json_slice = if input.trim_start().starts_with('{') {
        input
    } else {
        extract_json_after_marker(input, state_re).ok_or_else(|| {
            ExtractorError::parse("BiliBili", "Could not locate window.__INITIAL_STATE__")
        })?
    };

    let state = parse_json_value(json_slice, "BiliBili __INITIAL_STATE__")?;

    if let Some(code) = state.get("error").and_then(|e| json_i64(e, "trueCode")) {
        return match code {
            -403 => Err(ExtractorError::extractor(
                "Login required to view this Bilibili video",
                true,
            )),
            -404 => Err(ExtractorError::extractor(
                "This video may be deleted or geo-restricted",
                true,
            )),
            other => Err(ExtractorError::extractor(
                format!("Bilibili error code {other}"),
                true,
            )),
        };
    }

    let is_festival = state.get("videoData").is_none();
    let video_data = if is_festival {
        state.get("videoInfo")
    } else {
        state.get("videoData")
    }
    .ok_or_else(|| ExtractorError::MissingField("videoData / videoInfo".to_owned()))?;

    let bvid = json_str(video_data, "bvid")
        .or(fallback_id)
        .unwrap_or_default()
        .to_owned();
    let title = json_str(video_data, "title")
        .unwrap_or("Bilibili Video")
        .to_owned();

    let mut info = InfoDict {
        id: bvid.clone(),
        title,
        webpage_url: (!bvid.is_empty()).then(|| format!("https://www.bilibili.com/video/{bvid}")),
        extractor: Some("BiliBili".to_owned()),
        extractor_key: Some("BiliBili".to_owned()),
        description: json_str(video_data, "desc").map(str::to_owned),
        duration: json_f64(video_data, "duration"),
        timestamp: json_i64(video_data, "pubdate"),
        ..InfoDict::default()
    };
    info.upload_date = info.timestamp.and_then(timestamp_to_upload_date);

    if let Some(stat) = video_data.get("stat") {
        info.view_count = json_u64(stat, "view");
        info.like_count = json_u64(stat, "like");
    }

    if let Some(up) = state.get("upData") {
        info.uploader = json_str(up, "name").map(str::to_owned);
        info.uploader_id = json_u64(up, "mid").map(|m| m.to_string());
    } else if is_festival {
        info.uploader = json_str(video_data, "upName").map(str::to_owned);
        info.uploader_id = json_u64(video_data, "upMid").map(|m| m.to_string());
    }

    if let Some(pic) = json_str(video_data, "pic") {
        info.thumbnails.push(Thumbnail {
            url: pic.to_owned(),
            ..Thumbnail::default()
        });
    }

    if let Some(tags) = state.get("tags").and_then(Value::as_array) {
        info.tags = tags
            .iter()
            .filter_map(|t| json_str(t, "tag_name").map(str::to_owned))
            .collect();
    }

    if let Some(play_info) = state
        .get("playInfo")
        .or_else(|| state.get("playinfo"))
        .or_else(|| state.get("data"))
    {
        info.formats = parse_bilibili_playinfo(play_info);
    }

    info.http_headers
        .insert("Referer".to_owned(), "https://www.bilibili.com/".to_owned());

    Ok(info)
}

/// Parse Bilibili Bangumi `playurl` / `season` JSON into `InfoDict`.
pub fn parse_bilibili_bangumi(
    json_str_input: &str,
    episode_id: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_str_input, "BiliBiliBangumi")?;
    let mut play_info = &root;
    if let Some(raw) = play_info.get("raw") {
        play_info = raw;
    }
    if let Some(data) = play_info.get("data") {
        play_info = data;
    }
    if let Some(result) = play_info.get("result") {
        play_info = result;
    }

    let video_info = play_info.get("video_info").unwrap_or(play_info);
    let formats = parse_bilibili_playinfo(video_info);

    let bangumi_info = root.get("season").or_else(|| root.get("bangumi_info"));
    let mut title = format!("ep{episode_id}");
    let mut thumbnail = None;
    let mut timestamp = None;

    if let Some(binfo) = bangumi_info {
        if let Some(cov) = json_str(binfo, "square_cover").or_else(|| json_str(binfo, "cover")) {
            thumbnail = Some(cov.to_owned());
        }
        if let Some(eps) = binfo.get("episodes").and_then(Value::as_array)
            && let Some(ep) = eps
                .iter()
                .find(|e| json_u64(e, "id").map(|id| id.to_string()).as_deref() == Some(episode_id))
        {
            let ep_num = json_str(ep, "title").unwrap_or("");
            let long_title = json_str(ep, "long_title").unwrap_or("");
            let combined = [ep_num, long_title]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            if !combined.is_empty() {
                title = combined;
            }
            timestamp = json_i64(ep, "pub_time");
        }
    }

    let mut info = InfoDict {
        id: episode_id.to_owned(),
        title,
        webpage_url: Some(format!(
            "https://www.bilibili.com/bangumi/play/ep{episode_id}"
        )),
        extractor: Some("BiliBiliBangumi".to_owned()),
        extractor_key: Some("BiliBiliBangumi".to_owned()),
        duration: json_f64(video_info, "timelength").map(|ms| ms / 1000.0),
        timestamp,
        upload_date: timestamp.and_then(timestamp_to_upload_date),
        formats,
        ..InfoDict::default()
    };
    if let Some(url) = thumbnail {
        info.thumbnails.push(Thumbnail {
            url,
            ..Thumbnail::default()
        });
    }
    info.http_headers.insert(
        "Referer".to_owned(),
        format!("https://www.bilibili.com/bangumi/play/ep{episode_id}"),
    );
    Ok(info)
}

/// Parse Bilibili Space `arc/search` JSON into a playlist `InfoDict` with `extra["entries"]`.
pub fn parse_bilibili_space_videos(
    json_str_input: &str,
    mid: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_str_input, "BilibiliSpaceVideo")?;
    let code = json_i64(&root, "code").unwrap_or(0);
    if code != 0 {
        let msg = json_str(&root, "message").unwrap_or("Unknown error");
        return Err(ExtractorError::extractor(
            format!("Bilibili space API error ({code}): {msg}"),
            matches!(code, -401 | -352),
        ));
    }
    let data = root.get("data").unwrap_or(&root);
    let vlist = data
        .get("list")
        .and_then(|l| l.get("vlist"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let entries: Vec<Value> = vlist
        .iter()
        .filter_map(|item| {
            let bvid = json_str(item, "bvid")?;
            Some(json!({
                "id": bvid,
                "title": json_str(item, "title").unwrap_or(bvid),
                "url": format!("https://www.bilibili.com/video/{bvid}"),
                "ie_key": "BiliBili",
            }))
        })
        .collect();

    let uploader = vlist
        .first()
        .and_then(|v| json_str(v, "author"))
        .map(str::to_owned);

    let mut info = InfoDict {
        id: mid.to_owned(),
        title: uploader
            .as_deref()
            .map(|u| format!("{u} - Videos"))
            .unwrap_or_else(|| format!("Bilibili Space {mid}")),
        webpage_url: Some(format!("https://space.bilibili.com/{mid}/video")),
        extractor: Some("BilibiliSpaceVideo".to_owned()),
        extractor_key: Some("BilibiliSpaceVideo".to_owned()),
        uploader,
        uploader_id: Some(mid.to_owned()),
        ..InfoDict::default()
    };
    info.extra
        .insert("_type".to_owned(), Value::String("playlist".to_owned()));
    info.extra
        .insert("entries".to_owned(), Value::Array(entries));
    Ok(info)
}

/// Parse Bilibili Live room & `getRoomPlayInfo` JSON into `InfoDict`.
pub fn parse_bilibili_live(
    json_str_input: &str,
    room_id: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_str_input, "BiliLive")?;
    let room_data = root
        .get("room_info")
        .or_else(|| root.get("data"))
        .unwrap_or(&root);
    if json_i64(room_data, "live_status") == Some(0) {
        return Err(ExtractorError::extractor("Streamer is not live", true));
    }

    let stream_data = root
        .get("stream_info")
        .or_else(|| root.get("data"))
        .unwrap_or(&root);

    let mut formats = Vec::new();
    if let Some(streams) = stream_data
        .get("playurl_info")
        .and_then(|p| p.get("playurl"))
        .and_then(|p| p.get("stream"))
        .and_then(Value::as_array)
    {
        for stream in streams {
            let Some(fmts) = stream.get("format").and_then(Value::as_array) else {
                continue;
            };
            for fmt_obj in fmts {
                let ext = json_str(fmt_obj, "format_name").unwrap_or("flv");
                let Some(codecs) = fmt_obj.get("codec").and_then(Value::as_array) else {
                    continue;
                };
                for codec in codecs {
                    let base_url = json_str(codec, "base_url").unwrap_or("");
                    let vcodec = json_str(codec, "codec_name").map(str::to_owned);
                    let qn = json_i64(codec, "current_qn").unwrap_or(10000);
                    let (format_id, format_note) = match qn {
                        80 => ("low", "流畅"),
                        150 => ("high_res", "高清"),
                        250 => ("ultra_high_res", "超清"),
                        400 => ("blue_ray", "蓝光"),
                        10000 => ("source", "原画"),
                        20000 => ("4K", "4K"),
                        30000 => ("dolby", "杜比"),
                        _ => ("live", "live"),
                    };
                    if let Some(url_infos) = codec.get("url_info").and_then(Value::as_array) {
                        for ui in url_infos {
                            let host = json_str(ui, "host").unwrap_or("");
                            let extra = json_str(ui, "extra").unwrap_or("");
                            let full_url = format!("{host}{base_url}{extra}");
                            if full_url.is_empty() {
                                continue;
                            }
                            let mut fmt = make_format(format_id, full_url, ext);
                            fmt.format_note = Some(format_note.to_owned());
                            fmt.vcodec = vcodec.clone();
                            formats.push(fmt);
                        }
                    }
                }
            }
        }
    }

    let mut info = InfoDict {
        id: room_id.to_owned(),
        title: json_str(room_data, "title")
            .unwrap_or("Bilibili Live")
            .to_owned(),
        webpage_url: Some(format!("https://live.bilibili.com/{room_id}")),
        extractor: Some("BiliLive".to_owned()),
        extractor_key: Some("BiliLive".to_owned()),
        description: json_str(room_data, "description").map(str::to_owned),
        timestamp: json_i64(stream_data, "live_time"),
        is_live: Some(true),
        live_status: Some("is_live".to_owned()),
        formats,
        ..InfoDict::default()
    };
    if let Some(cover) = json_str(room_data, "user_cover") {
        info.thumbnails.push(Thumbnail {
            url: cover.to_owned(),
            ..Thumbnail::default()
        });
    }
    info.http_headers.insert(
        "Referer".to_owned(),
        format!("https://live.bilibili.com/{room_id}"),
    );
    Ok(info)
}

/// Extractor for Bilibili videos (`bilibili.com/video/BV...`).
#[derive(Debug, Default, Clone, Copy)]
pub struct BiliBiliIE;

impl InfoExtractor for BiliBiliIE {
    fn ie_key(&self) -> &'static str {
        "BiliBili"
    }

    fn suitable(&self, url: &str) -> bool {
        bilibili_valid_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (prefix, id) = extract_bilibili_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let full_id = format!("{prefix}{id}");
        if let Some(json) = ctx.player_response_json.as_deref() {
            return parse_bilibili_initial_state(json, Some(&full_id));
        }
        if let Some(webpage) = ctx.webpage.as_deref() {
            return parse_bilibili_initial_state(webpage, Some(&full_id));
        }
        Err(ExtractorError::MissingField(
            "webpage or player_response_json required for BiliBiliIE::extract".to_owned(),
        ))
    }
}

/// Extractor for Bilibili Bangumi episodes (`bilibili.com/bangumi/play/ep...`).
#[derive(Debug, Default, Clone, Copy)]
pub struct BiliBiliBangumiIE;

impl InfoExtractor for BiliBiliBangumiIE {
    fn ie_key(&self) -> &'static str {
        "BiliBiliBangumi"
    }

    fn suitable(&self, url: &str) -> bool {
        bangumi_valid_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let ep_id = extract_bangumi_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let payload = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "player_response_json or webpage required for BiliBiliBangumiIE::extract"
                        .to_owned(),
                )
            })?;
        parse_bilibili_bangumi(payload, &ep_id)
    }
}

/// Extractor for Bilibili user space videos (`space.bilibili.com/<mid>/video`).
#[derive(Debug, Default, Clone, Copy)]
pub struct BilibiliSpaceVideoIE;

impl InfoExtractor for BilibiliSpaceVideoIE {
    fn ie_key(&self) -> &'static str {
        "BilibiliSpaceVideo"
    }

    fn suitable(&self, url: &str) -> bool {
        space_video_valid_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let mid = extract_space_video_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let payload = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "player_response_json or webpage required for BilibiliSpaceVideoIE::extract"
                        .to_owned(),
                )
            })?;
        parse_bilibili_space_videos(payload, &mid)
    }
}

/// Extractor for Bilibili Live rooms (`live.bilibili.com/<room_id>`).
#[derive(Debug, Default, Clone, Copy)]
pub struct BiliLiveIE;

impl InfoExtractor for BiliLiveIE {
    fn ie_key(&self) -> &'static str {
        "BiliLive"
    }

    fn suitable(&self, url: &str) -> bool {
        live_valid_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let room_id =
            extract_live_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let payload = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "player_response_json or webpage required for BiliLiveIE::extract".to_owned(),
                )
            })?;
        parse_bilibili_live(payload, &room_id)
    }
}
