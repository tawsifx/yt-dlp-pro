//! Akamai Adaptive Media Player (AMP) feed base extractor (`AMPIE`).
//!
//! Mirrors `yt_dlp/extractor/amp.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::helpers::{
    determine_ext, finalize_info, json_f64, json_str, json_u32, json_u64, mimetype2ext,
    parse_context_json, parse_iso8601, proto_relative_url, url_or_none,
};

static AMP_FEED_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:amp:|https?://[^/]+/.*(?:amp|media).*\.json(?:\?.*)?$)")
        .expect("valid AMPIE regex")
});

fn get_media_node<'a>(item: &'a Value, name: &str) -> Option<&'a Value> {
    let media_name = format!("media-{name}");
    let media_group = item.get("media-group").unwrap_or(item);
    media_group
        .get(&media_name)
        .or_else(|| item.get(&media_name))
        .or_else(|| item.get(name))
}

fn value_as_slice(v: &Value) -> Vec<&Value> {
    if let Some(arr) = v.as_array() {
        arr.iter().collect()
    } else if v.is_object() {
        vec![v]
    } else {
        Vec::new()
    }
}

/// Parse an Akamai AMP JSON/JSONP feed (`AMPIE._extract_feed_info`).
pub fn parse_amp_feed(feed: &Value) -> Result<InfoDict, ExtractorError> {
    let item = feed
        .get("channel")
        .and_then(|c| c.get("item"))
        .ok_or_else(|| {
            let err_msg = feed
                .get("error")
                .and_then(json_str)
                .unwrap_or_else(|| "Missing channel.item in AMP feed".to_owned());
            ExtractorError::extractor(err_msg, true)
        })?;

    let video_id = item
        .get("guid")
        .and_then(json_str)
        .ok_or_else(|| ExtractorError::MissingField("guid".to_owned()))?;

    let mut thumbnails = Vec::new();
    if let Some(thumb_node) = get_media_node(item, "thumbnail") {
        for t in value_as_slice(thumb_node) {
            let attrs = t.get("@attributes").unwrap_or(t);
            let Some(raw_url) = attrs
                .get("url")
                .and_then(json_str)
                .and_then(|s| url_or_none(Some(&s)))
            else {
                continue;
            };
            thumbnails.push(Thumbnail {
                url: proto_relative_url(&raw_url, "http:"),
                width: attrs.get("width").and_then(json_u32),
                height: attrs.get("height").and_then(json_u32),
                ..Thumbnail::default()
            });
        }
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(sub_node) = get_media_node(item, "subTitle") {
        for s in value_as_slice(sub_node) {
            let attrs = s.get("@attributes").unwrap_or(s);
            let Some(href) = attrs
                .get("href")
                .and_then(json_str)
                .and_then(|u| url_or_none(Some(&u)))
            else {
                continue;
            };
            let lang = attrs
                .get("lang")
                .and_then(json_str)
                .unwrap_or_else(|| "en".to_owned());
            let ext = mimetype2ext(attrs.get("type").and_then(json_str).as_deref())
                .unwrap_or_else(|| determine_ext(&href));
            subtitles.entry(lang).or_default().push(Subtitle {
                url: Some(href),
                ext,
                ..Subtitle::default()
            });
        }
    }

    let mut formats = Vec::new();
    let mut duration: Option<f64> = None;
    if let Some(content_node) = get_media_node(item, "content") {
        for c in value_as_slice(content_node) {
            let attrs = c.get("@attributes").unwrap_or(c);
            if duration.is_none() {
                duration = attrs.get("duration").and_then(json_f64);
            }
            let Some(media_url) = attrs
                .get("url")
                .and_then(json_str)
                .and_then(|u| url_or_none(Some(&u)))
            else {
                continue;
            };
            let ext = mimetype2ext(attrs.get("type").and_then(json_str).as_deref())
                .unwrap_or_else(|| determine_ext(&media_url));
            match ext.as_str() {
                "f4m" => formats.push(Format {
                    format_id: "hds".to_owned(),
                    url: format!("{media_url}?hdcore=3.4.0&plugin=aasp-3.4.0.132.124"),
                    ext: "flv".to_owned(),
                    protocol: Some("f4m".to_owned()),
                    ..Format::default()
                }),
                "m3u8" => formats.push(Format {
                    format_id: "hls".to_owned(),
                    url: media_url,
                    ext: "mp4".to_owned(),
                    protocol: Some("m3u8_native".to_owned()),
                    ..Format::default()
                }),
                _ => {
                    let label = c
                        .get("media-category")
                        .and_then(|mc| mc.get("@attributes"))
                        .and_then(|a| a.get("label"))
                        .and_then(json_str);
                    formats.push(Format {
                        format_id: label.unwrap_or_else(|| ext.clone()),
                        url: media_url,
                        ext,
                        tbr: attrs.get("bitrate").and_then(json_f64),
                        filesize: attrs.get("fileSize").and_then(json_u64),
                        ..Format::default()
                    });
                }
            }
        }
    }

    let timestamp = item
        .get("dc-date")
        .and_then(json_str)
        .and_then(|s| parse_iso8601(&s));

    Ok(InfoDict {
        id: video_id.clone(),
        title: get_media_node(item, "title")
            .and_then(json_str)
            .unwrap_or(video_id),
        description: get_media_node(item, "description").and_then(json_str),
        thumbnails,
        timestamp,
        duration,
        subtitles,
        formats,
        ..InfoDict::default()
    })
}

/// Base extractor for Akamai Adaptive Media Player (`AMPIE`).
#[derive(Debug, Default, Clone, Copy)]
pub struct AmpIe;

impl AmpIe {
    pub fn new() -> Self {
        Self
    }
}

impl InfoExtractor for AmpIe {
    fn ie_key(&self) -> &'static str {
        "AMP"
    }

    fn suitable(&self, url: &str) -> bool {
        AMP_FEED_URL_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        if !self.suitable(url) {
            return Err(ExtractorError::UnsupportedUrl(url.to_owned()));
        }
        let feed = parse_context_json(ctx, "Akamai AMP feed")?;
        let info = parse_amp_feed(&feed)?;
        Ok(finalize_info(info, self.ie_key(), url))
    }
}
