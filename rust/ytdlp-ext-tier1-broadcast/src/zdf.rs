//! ZDF extractors (`zdf.py`):
//! - `ZDFIE`
//! - `ZDFChannelIE`

use std::sync::OnceLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    Chapter, ExtractionContext, ExtractorError, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::util::{
    determine_ext, json_f64, json_str, json_u64, make_format, parse_iso8601, parse_json_value,
    push_subtitle,
};

fn zdf_video_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^https?://(?:www\.)?zdf\.de/(?:video|play)/(?:[^/?#]+/)*(?P<id>[^/?#]+)")
            .expect("valid ZDFIE video/play regex")
    })
}

fn zdf_html_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^https?://(?:www\.)?(?:zdf|zdfheute|logo)\.de/(?:[^/?#]+/)*(?P<id>[^/?#]+)\.html",
        )
        .expect("valid ZDFIE html regex")
    })
}

fn zdf_channel_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^https?://www\.zdf\.de/(?:[^/?#]+/)*(?P<id>[^/?#]+)")
            .expect("valid ZDFChannelIE regex")
    })
}

/// Extract canonical video/document ID from a `ZDFIE` URL.
pub fn extract_zdf_id(url: &str) -> Option<String> {
    if let Some(caps) = zdf_video_re().captures(url) {
        return caps.name("id").map(|m| m.as_str().to_owned());
    }
    if let Some(caps) = zdf_html_re().captures(url) {
        return caps.name("id").map(|m| m.as_str().to_owned());
    }
    None
}

/// Extract channel/collection ID from a `ZDFChannelIE` URL (excluding `ZDFIE` URLs).
pub fn extract_zdf_channel_id(url: &str) -> Option<String> {
    if extract_zdf_id(url).is_some() {
        return None;
    }
    zdf_channel_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Parse ZDF PTMD JSON (`priorityList` -> `formitaeten` -> `qualities` -> `audio.tracks`) into [`InfoDict`].
pub fn parse_zdf_ptmd(json_input: &str, video_id: &str) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_input, "ZDF PTMD")?;
    let duration = root
        .pointer("/attributes/duration/value")
        .and_then(Value::as_f64)
        .map(|ms| ms / 1000.0);

    let mut formats = Vec::new();
    let mut seen_urls = Vec::new();

    if let Some(priority_list) = root.get("priorityList").and_then(Value::as_array) {
        for prio in priority_list {
            if let Some(formitaeten) = prio.get("formitaeten").and_then(Value::as_array) {
                for stream in formitaeten {
                    let stream_type = json_str(stream, "type").unwrap_or("unknown");
                    if let Some(qualities) = stream.get("qualities").and_then(Value::as_array) {
                        for quality in qualities {
                            let height = json_u64(quality, "highestVerticalResolution")
                                .and_then(|h| u32::try_from(h).ok());
                            let mime_codec = json_str(quality, "mimeCodec");
                            if let Some(tracks) =
                                quality.pointer("/audio/tracks").and_then(Value::as_array)
                            {
                                for track in tracks {
                                    let Some(uri) = json_str(track, "uri") else {
                                        continue;
                                    };
                                    if seen_urls.iter().any(|u| u == uri) {
                                        continue;
                                    }
                                    seen_urls.push(uri.to_owned());
                                    let ext =
                                        determine_ext(uri).unwrap_or_else(|| "mp4".to_owned());
                                    let is_hls = ext == "m3u8";
                                    let fmt_id = if is_hls {
                                        format!("hls-{stream_type}")
                                    } else {
                                        format!("http-{stream_type}")
                                    };
                                    let mut fmt = make_format(fmt_id, uri, ext);
                                    fmt.height = height;
                                    fmt.filesize = json_u64(track, "filesize");
                                    fmt.language = json_str(track, "language").map(str::to_owned);
                                    fmt.format_note = json_str(track, "class").map(str::to_owned);
                                    if let Some(mc) = mime_codec {
                                        fmt.format = Some(mc.to_owned());
                                    }
                                    if is_hls {
                                        fmt.protocol = Some("m3u8_native".to_owned());
                                    }
                                    formats.push(fmt);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(captions) = root.get("captions").and_then(Value::as_array) {
        for cap in captions {
            if let Some(uri) = json_str(cap, "uri") {
                let lang = json_str(cap, "language").unwrap_or("deu");
                let ext = determine_ext(uri).unwrap_or_else(|| "vtt".to_owned());
                push_subtitle(
                    &mut subtitles,
                    lang,
                    Subtitle {
                        url: Some(uri.to_owned()),
                        ext,
                        ..Subtitle::default()
                    },
                );
            }
        }
    }

    Ok(InfoDict {
        id: video_id.to_owned(),
        title: json_str(&root, "basename").unwrap_or(video_id).to_owned(),
        extractor: Some("ZDF".to_owned()),
        extractor_key: Some("ZDF".to_owned()),
        duration,
        formats,
        subtitles,
        ..InfoDict::default()
    })
}

/// Parse ZDF GraphQL `VideoByCanonical` JSON combined with optional PTMD JSON.
pub fn parse_zdf_graphql(json_input: &str, video_id: &str) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_input, "ZDF GraphQL")?;
    let video_data = root.pointer("/data/videoByCanonical").unwrap_or(&root);

    let title = json_str(video_data, "title").unwrap_or(video_id).to_owned();
    let description = json_str(video_data, "leadParagraph")
        .or_else(|| {
            video_data
                .pointer("/teaser/description")
                .and_then(Value::as_str)
        })
        .map(str::to_owned);
    let timestamp = json_str(video_data, "editorialDate").and_then(parse_iso8601);

    let mut thumbnails = Vec::new();
    if let Some(img_list) = video_data
        .pointer("/teaser/image/list")
        .and_then(Value::as_object)
    {
        for (res, url_val) in img_list {
            if let Some(u) = url_val.as_str() {
                thumbnails.push(Thumbnail {
                    url: u.to_owned(),
                    id: Some(res.clone()),
                    ..Thumbnail::default()
                });
            }
        }
    }

    let mut chapters = Vec::new();
    if let Some(nodes) = video_data
        .pointer("/currentMedia/nodes/0/streamAnchorTags/nodes")
        .and_then(Value::as_array)
    {
        for ch in nodes {
            if let Some(start) = json_f64(ch, "anchorOffset") {
                chapters.push(Chapter {
                    start_time: start,
                    end_time: start,
                    title: json_str(ch, "anchorLabel").map(str::to_owned),
                });
            }
        }
    }

    let is_live = video_data
        .pointer("/currentMedia/nodes/0/liveMediaType")
        .is_some_and(|v| !v.is_null());

    let mut info = if let Some(ptmd_val) = root.get("ptmd") {
        let ptmd_str = serde_json::to_string(ptmd_val)
            .map_err(|e| ExtractorError::parse("ZDF embedded ptmd", e.to_string()))?;
        parse_zdf_ptmd(&ptmd_str, video_id)?
    } else {
        InfoDict {
            id: video_id.to_owned(),
            ..InfoDict::default()
        }
    };

    info.title = title;
    info.description = description;
    info.timestamp = timestamp;
    info.thumbnails = thumbnails;
    info.chapters = chapters;
    info.is_live = Some(is_live);
    info.live_status = Some(if is_live { "is_live" } else { "not_live" }.to_owned());
    info.extractor = Some("ZDF".to_owned());
    info.extractor_key = Some("ZDF".to_owned());

    if let Some(series) = video_data
        .pointer("/smartCollection/title")
        .and_then(Value::as_str)
    {
        info.extra.insert("series".to_owned(), json!(series));
    }

    Ok(info)
}

/// ZDF video extractor.
pub struct ZDFIE;

impl InfoExtractor for ZDFIE {
    fn ie_key(&self) -> &'static str {
        "ZDF"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_zdf_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            extract_zdf_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "ZDFIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let val = parse_json_value(json_body, "ZDF")?;
        let mut info = if val.get("priorityList").is_some() {
            parse_zdf_ptmd(json_body, &video_id)?
        } else {
            parse_zdf_graphql(json_body, &video_id)?
        };
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}

/// ZDF channel/collection extractor (`ZDFChannelIE`).
pub struct ZDFChannelIE;

impl InfoExtractor for ZDFChannelIE {
    fn ie_key(&self) -> &'static str {
        "ZDFChannel"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_zdf_channel_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let channel_id = extract_zdf_channel_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "ZDFChannelIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let root = parse_json_value(json_body, "ZDF channel")?;
        let col = root
            .pointer("/data/smartCollectionByCanonical")
            .unwrap_or(&root);
        let title = json_str(col, "title").unwrap_or(&channel_id).to_owned();
        let description = json_str(col, "leadParagraph").map(str::to_owned);
        let mut entries = Vec::new();
        if let Some(items) = col.pointer("/items/nodes").and_then(Value::as_array) {
            for item in items {
                if let Some(cid) = json_str(item, "canonical") {
                    entries.push(json!({
                        "id": cid,
                        "title": json_str(item, "title"),
                    }));
                }
            }
        }
        let mut extra = IndexMap::new();
        extra.insert("_type".to_owned(), json!("playlist"));
        extra.insert("entries".to_owned(), Value::Array(entries));

        Ok(InfoDict {
            id: channel_id,
            title,
            description,
            webpage_url: Some(url.to_owned()),
            extractor: Some(self.ie_key().to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            extra,
            ..InfoDict::default()
        })
    }
}
