//! Floatplane extractors (`FloatplaneIE`, `FloatplaneChannelIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    build_playlist_info, clean_html, dig, dig_bool, dig_f64, dig_id, dig_str, dig_u32, dig_u64,
    dig_url, make_subtitle, parse_json_value, require_json_from_ctx, set_iso8601_timestamp,
    simple_thumbnail,
};

static FLOATPLANE_POST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:(?:www|beta)\.)?floatplane\.com/post/(?P<id>\w+)")
        .expect("valid FloatplaneIE regex")
});

static FLOATPLANE_CHANNEL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:(?:www|beta)\.)?floatplane\.com/channel/(?P<id>[\w-]+)/home(?:/(?P<channel>[\w-]+))?",
    )
    .expect("valid FloatplaneChannelIE regex")
});

/// Floatplane post extractor (`floatplane`).
#[derive(Debug, Default, Clone, Copy)]
pub struct FloatplaneIE;

/// Floatplane channel/creator extractor (`floatplane:channel`).
#[derive(Debug, Default, Clone, Copy)]
pub struct FloatplaneChannelIE;

impl FloatplaneIE {
    pub fn extract_id(url: &str) -> Option<String> {
        FLOATPLANE_POST_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl FloatplaneChannelIE {
    pub fn extract_id(url: &str) -> Option<String> {
        let caps = FLOATPLANE_CHANNEL_RE.captures(url)?;
        let creator = caps.name("id")?.as_str();
        if let Some(ch) = caps.name("channel").map(|m| m.as_str()) {
            Some(format!("{creator}/{ch}"))
        } else {
            Some(creator.to_owned())
        }
    }
}

/// Parse Floatplane `/api/v3/content/post?id=<post_id>` JSON (optionally with `delivery` / `variants`) into an `InfoDict`.
pub fn parse_floatplane_post(
    raw_json: &str,
    post_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let data = parse_json_value(raw_json, "Floatplane post JSON")?;

    let has_video = dig_bool(&data, &["metadata", "hasVideo"]).unwrap_or(false);
    let has_audio = dig_bool(&data, &["metadata", "hasAudio"]).unwrap_or(false);
    if dig(&data, &["metadata"]).is_some() && !has_video && !has_audio {
        return Err(ExtractorError::extractor(
            "Post does not contain a video or audio track",
            true,
        ));
    }

    let id = dig_id(&data, &["id"]).unwrap_or_else(|| post_id.to_owned());
    let title = dig_str(&data, &["title"])
        .map(str::to_owned)
        .ok_or_else(|| ExtractorError::MissingField("title".to_owned()))?;

    let creator_urlname = dig_str(&data, &["creator", "urlname"]);
    let uploader_url =
        creator_urlname.map(|u| format!("https://www.floatplane.com/channel/{u}/home"));
    let channel_urlname = dig_str(&data, &["channel", "urlname"]);
    let channel_url = uploader_url
        .as_ref()
        .and_then(|base| channel_urlname.map(|c| format!("{base}/{c}")));

    let mut thumbnails = Vec::new();
    if let Some(t_url) = dig_url(&data, &["thumbnail", "path"]) {
        thumbnails.push(simple_thumbnail(t_url));
    }

    let mut formats = Vec::new();
    let cdn_base = dig_url(&data, &["delivery", "groups", "0", "origins", "0", "url"])
        .or_else(|| {
            data.get("delivery")
                .and_then(|d| d.get("groups"))
                .and_then(|g| g.get(0))
                .and_then(|g0| g0.get("origins"))
                .and_then(|o| o.get(0))
                .and_then(|o0| dig_url(o0, &["url"]))
        })
        .unwrap_or_default();

    if let Some(variants) = data
        .get("delivery")
        .and_then(|d| d.get("groups"))
        .and_then(|g| g.get(0))
        .and_then(|g0| g0.get("variants"))
        .and_then(Value::as_array)
    {
        for variant in variants {
            let Some(v_path) = dig_str(variant, &["url"]) else {
                continue;
            };
            let full_url = if v_path.starts_with("http") {
                v_path.to_owned()
            } else if !cdn_base.is_empty() {
                format!("{}{}", cdn_base.trim_end_matches('/'), v_path)
            } else {
                continue;
            };
            formats.push(Format {
                format_id: dig_str(variant, &["name"]).unwrap_or("hls").to_owned(),
                format_note: dig_str(variant, &["label"]).map(str::to_owned),
                url: full_url,
                ext: "mp4".to_owned(),
                width: dig_u32(variant, &["meta", "video", "width"]),
                height: dig_u32(variant, &["meta", "video", "height"]),
                vcodec: dig_str(variant, &["meta", "video", "codec"]).map(str::to_owned),
                acodec: dig_str(variant, &["meta", "audio", "codec"]).map(str::to_owned),
                vbr: dig_f64(variant, &["meta", "video", "bitrate", "average"]).map(|b| b / 1000.0),
                abr: dig_f64(variant, &["meta", "audio", "bitrate", "average"]).map(|b| b / 1000.0),
                fps: dig_f64(variant, &["meta", "video", "fps"]),
                protocol: Some("m3u8_native".to_owned()),
                ..Format::default()
            });
        }
    }

    let mut info = InfoDict {
        id: id.clone(),
        title,
        webpage_url: Some(
            url.map(str::to_owned)
                .unwrap_or_else(|| format!("https://www.floatplane.com/post/{id}")),
        ),
        extractor: Some("floatplane".to_owned()),
        extractor_key: Some("Floatplane".to_owned()),
        description: dig_str(&data, &["text"]).and_then(clean_html),
        uploader: dig_str(&data, &["creator", "title"]).map(str::to_owned),
        uploader_id: dig_id(&data, &["creator", "id"]),
        uploader_url,
        channel: dig_str(&data, &["channel", "title"]).map(str::to_owned),
        channel_id: dig_id(&data, &["channel", "id"]),
        channel_url,
        like_count: dig_u64(&data, &["likes"]),
        duration: dig_f64(&data, &["duration"]),
        ext: Some("mp4".to_owned()),
        formats,
        thumbnails,
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut info, dig_str(&data, &["releaseDate"]));

    if let Some(tracks) = dig(&data, &["textTracks"]).and_then(Value::as_array) {
        for track in tracks {
            if let Some(src) = dig_url(track, &["src"]) {
                let lang = dig_str(track, &["language"]).unwrap_or("en").to_owned();
                let sub = make_subtitle(src, "vtt", None);
                if dig_bool(track, &["generated"]) == Some(true) {
                    info.automatic_captions.entry(lang).or_default().push(sub);
                } else {
                    info.subtitles.entry(lang).or_default().push(sub);
                }
            }
        }
    }

    Ok(info)
}

/// Parse Floatplane `/api/v3/content/creator` JSON array into a channel playlist `InfoDict`.
pub fn parse_floatplane_channel(
    raw_json: &str,
    display_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Floatplane channel JSON")?;
    let posts = root
        .as_array()
        .or_else(|| dig(&root, &["posts"]).and_then(Value::as_array))
        .ok_or_else(|| ExtractorError::MissingField("posts array".to_owned()))?;

    let mut entries = Vec::new();
    for post in posts {
        let Some(pid) = dig_id(post, &["id"]) else {
            continue;
        };
        let title = dig_str(post, &["title"])
            .map(str::to_owned)
            .unwrap_or_else(|| pid.clone());
        let post_url = format!("https://www.floatplane.com/post/{pid}");
        let mut entry = InfoDict {
            id: pid,
            title,
            url: Some(post_url.clone()),
            webpage_url: Some(post_url),
            extractor: Some("floatplane".to_owned()),
            extractor_key: Some("Floatplane".to_owned()),
            ..InfoDict::default()
        };
        set_iso8601_timestamp(&mut entry, dig_str(post, &["releaseDate"]));
        entries.push(entry);
    }

    let webpage_url = url
        .map(str::to_owned)
        .unwrap_or_else(|| format!("https://www.floatplane.com/channel/{display_id}/home"));
    let mut info = build_playlist_info(
        display_id.to_owned(),
        display_id.to_owned(),
        "FloatplaneChannel",
        &webpage_url,
        entries,
    );
    info.extractor = Some("floatplane:channel".to_owned());
    Ok(info)
}

impl InfoExtractor for FloatplaneIE {
    fn ie_key(&self) -> &'static str {
        "floatplane"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let post_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "FloatplaneIE")?;
        parse_floatplane_post(raw, &post_id, Some(url))
    }
}

impl InfoExtractor for FloatplaneChannelIE {
    fn ie_key(&self) -> &'static str {
        "floatplane:channel"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let display_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "FloatplaneChannelIE")?;
        parse_floatplane_channel(raw, &display_id, Some(url))
    }
}
