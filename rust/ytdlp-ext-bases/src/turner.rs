//! Turner Broadcasting base extractor (`TurnerBaseIE`).
//!
//! Mirrors `yt_dlp/extractor/turner.py`, providing CVP XML and NGTV JSON parsers.

use std::sync::LazyLock;

use indexmap::IndexMap;
use quick_xml::Reader;
use quick_xml::events::Event;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    Chapter, ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle,
    Thumbnail,
};

use crate::helpers::{
    context_payload, determine_ext, finalize_info, json_f64, parse_context_json,
    parse_duration_str, url_or_none,
};

static TURNER_CVP_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:turner:(?P<id>[^/?#]+)|https?://(?:[^/]+\.)?(?:turner|cnn|tbs|tntdrama|adultswim|cartoonnetwork|trutv)\.com/.+?(?P<vid>[a-z0-9_-]{6,}))")
        .expect("valid TurnerBaseIE regex")
});

static FILE_DIM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?P<width>[0-9]+)x(?P<height>[0-9]+)(?:_(?P<bitrate>[0-9]+))?")
        .expect("valid file dim regex")
});

static IOS_BITRATE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^ios_(audio|[0-9]+)$").expect("valid ios bitrate regex"));

/// Parse a Turner CVP XML document (`TurnerBaseIE._extract_cvp_info`).
pub fn parse_cvp_xml(
    xml: &str,
    path_data: &IndexMap<String, String>,
) -> Result<InfoDict, ExtractorError> {
    let mut reader = Reader::from_str(xml.trim());
    reader.config_mut().trim_text(true);

    let mut video_id = String::new();
    let mut title = String::new();
    let mut description: Option<String> = None;
    let mut duration: Option<f64> = None;
    let mut timestamp: Option<i64> = None;
    let mut upload_date: Option<String> = None;
    let mut series: Option<String> = None;
    let mut season_number: Option<i64> = None;
    let mut episode_number: Option<i64> = None;
    let mut poster: Option<String> = None;
    let mut is_live: Option<bool> = None;

    let mut formats = Vec::new();
    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    let mut thumbnails = Vec::new();
    let mut seen_urls = Vec::new();

    let mut stack: Vec<String> = Vec::new();
    let mut current_attrs: IndexMap<String, String> = IndexMap::new();
    let mut current_cc_format: Option<String> = None;
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) => {
                let name = e.local_name().as_ref().to_owned();
                let mut attrs = IndexMap::new();
                for attr in e.attributes().flatten() {
                    let k = attr.key.local_name().as_ref().to_owned();
                    let v = attr.value.into_owned();
                    attrs.insert(k, v);
                }

                if name == "video"
                    && video_id.is_empty()
                    && let Some(id) = attrs.get("id")
                {
                    video_id = id.clone();
                } else if name == "dateCreated"
                    && let Some(uts) = attrs.get("uts").and_then(|s| s.parse::<i64>().ok())
                {
                    timestamp = Some(uts);
                } else if name == "metas"
                    && let Some(ver) = attrs.get("version")
                {
                    upload_date = Some(ver.clone());
                } else if name == "source"
                    && stack.last().map(String::as_str) == Some("closedCaptions")
                {
                    current_cc_format = attrs.get("format").cloned();
                }

                current_attrs = attrs;
                stack.push(name);
            }
            Ok(Event::Empty(ref e)) => {
                let name = e.local_name().as_ref().to_owned();
                let mut attrs = IndexMap::new();
                for attr in e.attributes().flatten() {
                    let k = attr.key.local_name().as_ref().to_owned();
                    let v = attr.value.into_owned();
                    attrs.insert(k, v);
                }
                if name == "dateCreated"
                    && let Some(uts) = attrs.get("uts").and_then(|s| s.parse::<i64>().ok())
                {
                    timestamp = Some(uts);
                } else if name == "metas"
                    && let Some(ver) = attrs.get("version")
                {
                    upload_date = Some(ver.clone());
                } else if name == "track"
                    && let Some(track_url) = attrs.get("url").and_then(|s| url_or_none(Some(s)))
                    && !track_url.ends_with("/big")
                {
                    let lang = attrs
                        .get("lang")
                        .or_else(|| attrs.get("label"))
                        .cloned()
                        .unwrap_or_else(|| "en".to_owned());
                    let ext = match current_cc_format.as_deref() {
                        Some("scc") => "scc",
                        Some("webvtt") => "vtt",
                        Some("smptett") => "tt",
                        _ => "vtt",
                    }
                    .to_owned();
                    subtitles.entry(lang).or_default().push(Subtitle {
                        url: Some(track_url),
                        ext,
                        ..Subtitle::default()
                    });
                }
            }
            Ok(Event::Text(ref e)) => {
                let text = e
                    .xml_content(quick_xml::XmlVersion::Implicit1_0)
                    .trim()
                    .to_owned();
                if text.is_empty() {
                    buf.clear();
                    continue;
                }
                let tag = stack.last().map(String::as_str).unwrap_or("");
                match tag {
                    "headline" => title = text,
                    "description" => description = Some(text),
                    "length" | "trt" => {
                        if duration.is_none() {
                            duration = parse_duration_str(&text);
                        }
                    }
                    "showTitle" => series = Some(text),
                    "seasonNumber" => season_number = text.parse().ok(),
                    "episodeNumber" => episode_number = text.parse().ok(),
                    "poster" => poster = url_or_none(Some(&text)),
                    "isLive" => is_live = Some(text == "true"),
                    "image" => {
                        if let Some(img_url) = url_or_none(Some(&text)) {
                            thumbnails.push(Thumbnail {
                                id: current_attrs
                                    .get("cut")
                                    .or_else(|| current_attrs.get("name"))
                                    .cloned(),
                                url: img_url,
                                width: current_attrs.get("width").and_then(|s| s.parse().ok()),
                                height: current_attrs.get("height").and_then(|s| s.parse().ok()),
                                ..Thumbnail::default()
                            });
                        }
                    }
                    "file" => {
                        if text.starts_with("/mp4:protected/") {
                            buf.clear();
                            continue;
                        }
                        let ext = determine_ext(&text);
                        let mut video_url =
                            if text.starts_with("http://") || text.starts_with("https://") {
                                text
                            } else if let Some(base) =
                                path_data.get(&ext).or_else(|| path_data.get("default"))
                            {
                                format!("{base}{text}")
                            } else {
                                buf.clear();
                                continue;
                            };
                        if seen_urls.contains(&video_url) {
                            buf.clear();
                            continue;
                        }
                        seen_urls.push(video_url.clone());

                        let format_id = current_attrs.get("bitrate").cloned();
                        if matches!(ext.as_str(), "scc" | "srt" | "vtt") {
                            subtitles
                                .entry("en".to_owned())
                                .or_default()
                                .push(Subtitle {
                                    url: Some(video_url),
                                    ext,
                                    ..Subtitle::default()
                                });
                        } else if ext == "png" {
                            thumbnails.push(Thumbnail {
                                id: format_id,
                                url: video_url,
                                ..Thumbnail::default()
                            });
                        } else {
                            let protocol = match ext.as_str() {
                                "m3u8" => Some("m3u8_native".to_owned()),
                                "f4m" => {
                                    video_url = format!("{video_url}?hdcore=3.7.0");
                                    Some("f4m".to_owned())
                                }
                                _ => None,
                            };
                            let mut fmt = Format {
                                format_id: format_id.clone().unwrap_or_else(|| ext.clone()),
                                url: video_url.clone(),
                                ext: if ext == "m3u8" { "mp4".to_owned() } else { ext },
                                protocol,
                                ..Format::default()
                            };
                            if let Some(caps) = FILE_DIM_RE.captures(&video_url) {
                                fmt.width = caps["width"].parse().ok();
                                fmt.height = caps["height"].parse().ok();
                                fmt.tbr =
                                    caps.name("bitrate").and_then(|m| m.as_str().parse().ok());
                            } else if let Some(fid) = &format_id {
                                if let Ok(b) = fid.parse::<f64>() {
                                    fmt.tbr = Some(b);
                                } else if let Some(caps) = IOS_BITRATE_RE.captures(fid) {
                                    if &caps[1] == "audio" {
                                        fmt.vcodec = Some("none".to_owned());
                                        fmt.ext = "m4a".to_owned();
                                    } else {
                                        fmt.tbr = caps[1].parse().ok();
                                    }
                                }
                            }
                            formats.push(fmt);
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::End(ref e)) => {
                let name = e.local_name().as_ref().to_owned();
                if name == "source" {
                    current_cc_format = None;
                }
                stack.pop();
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(ExtractorError::parse("Turner CVP XML", e.to_string())),
            _ => {}
        }
        buf.clear();
    }

    if title.is_empty() {
        return Err(ExtractorError::MissingField("headline".to_owned()));
    }
    if let Some(p) = poster {
        thumbnails.push(Thumbnail {
            id: Some("poster".to_owned()),
            url: p,
            ..Thumbnail::default()
        });
    }

    let mut extra = IndexMap::new();
    if let Some(s) = series {
        extra.insert("series".to_owned(), Value::String(s));
    }
    if let Some(sn) = season_number {
        extra.insert("season_number".to_owned(), Value::from(sn));
    }
    if let Some(en) = episode_number {
        extra.insert("episode_number".to_owned(), Value::from(en));
    }

    Ok(InfoDict {
        id: video_id,
        title,
        description,
        duration,
        timestamp,
        upload_date,
        is_live,
        formats,
        subtitles,
        thumbnails,
        extra,
        ..InfoDict::default()
    })
}

/// Parse Turner NGTV JSON (`TurnerBaseIE._extract_ngtv_info`).
pub fn parse_ngtv_json(json_data: &Value, media_id: &str) -> Result<InfoDict, ExtractorError> {
    let tv = json_data
        .get("media")
        .and_then(|m| m.get("tv"))
        .unwrap_or(json_data);

    let mut formats = Vec::new();
    let mut chapters = Vec::new();
    let mut duration: Option<f64> = None;

    for stream_type in ["unprotected", "bulkaes"] {
        let Some(stream_data) = tv.get(stream_type) else {
            continue;
        };
        let m3u8_url = stream_data
            .get("secureUrl")
            .or_else(|| stream_data.get("url"))
            .and_then(|v| v.as_str())
            .and_then(|s| url_or_none(Some(s)));
        if let Some(u) = m3u8_url {
            formats.push(Format {
                format_id: format!("hls-{stream_type}"),
                url: u,
                ext: "mp4".to_owned(),
                protocol: Some("m3u8_native".to_owned()),
                ..Format::default()
            });
        }
        if duration.is_none() {
            duration = stream_data.get("totalRuntime").and_then(json_f64);
        }
        if chapters.is_empty()
            && let Some(segs) = stream_data
                .get("contentSegments")
                .and_then(|v| v.as_array())
        {
            for seg in segs {
                if let (Some(start), Some(dur)) = (
                    seg.get("start").and_then(json_f64),
                    seg.get("duration").and_then(json_f64),
                ) {
                    chapters.push(Chapter {
                        start_time: start,
                        end_time: start + dur,
                        title: None,
                    });
                }
            }
        }
    }

    Ok(InfoDict {
        id: media_id.to_owned(),
        title: media_id.to_owned(),
        duration,
        formats,
        chapters,
        ..InfoDict::default()
    })
}

/// Base extractor for Turner Broadcasting sites (`TurnerBaseIE`).
#[derive(Debug, Default, Clone, Copy)]
pub struct TurnerBaseIe;

impl TurnerBaseIe {
    pub fn new() -> Self {
        Self
    }

    pub fn match_id(url: &str) -> Option<String> {
        let caps = TURNER_CVP_URL_RE.captures(url)?;
        caps.name("id")
            .or_else(|| caps.name("vid"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for TurnerBaseIe {
    fn ie_key(&self) -> &'static str {
        "TurnerBase"
    }

    fn suitable(&self, url: &str) -> bool {
        TURNER_CVP_URL_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let media_id =
            Self::match_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let payload = context_payload(ctx)?;
        let trimmed = payload.trim();

        let mut info = if trimmed.starts_with('<') {
            parse_cvp_xml(trimmed, &IndexMap::new())?
        } else {
            let json_val = parse_context_json(ctx, "Turner NGTV JSON")?;
            parse_ngtv_json(&json_val, &media_id)?
        };
        if info.id.is_empty() {
            info.id = media_id;
        }
        Ok(finalize_info(info, self.ie_key(), url))
    }
}
