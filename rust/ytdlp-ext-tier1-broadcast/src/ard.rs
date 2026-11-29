//! ARD / ARD Mediathek extractors (`ard.py`):
//! - `ARDBetaMediathekIE`
//! - `ARDIE`
//! - `ARDMediathekIE`

use std::sync::OnceLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    Chapter, ExtractionContext, ExtractorError, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::util::{
    determine_ext, json_bool, json_f64, json_i64, json_str, json_u64, make_format, parse_iso8601,
    parse_json_value, push_subtitle,
};

fn ard_beta_mediathek_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^https?://(?:(?:beta|www)\.)?ardmediathek\.de/(?:[^/]+/)?(?:player|live|video)/(?:[^?#]+/)?(?P<id>[a-zA-Z0-9]+)/?(?:[?#]|$)",
        )
        .expect("valid ARDBetaMediathekIE regex")
    })
}

fn ard_mediathek_collection_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^https?://(?:(?:beta|www)\.)?ardmediathek\.de/(?:[^/?#]+/)?(?P<playlist>sendung|serie|sammlung)/(?:(?P<display_id>[^?#]+?)/)?(?P<id>[a-zA-Z0-9]+)(?:/(?P<season>\d+)(?:/(?P<version>OV|AD))?)?/?(?:[?#]|$)",
        )
        .expect("valid ARDMediathekIE regex")
    })
}

fn ard_legacy_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^https?://(?:www\.)?(?:ardmediathek\.de|mediathek\.daserste\.de)/(?:[^?#]+/)?(?:Video|Audio)?\?.*?\bdocumentId=(?P<id>\d+)",
        )
        .expect("valid ARDIE legacy regex")
    })
}

/// Extract display/video ID from an `ARDBetaMediathekIE` URL.
pub fn extract_ard_beta_id(url: &str) -> Option<String> {
    ard_beta_mediathek_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract collection ID from an `ARDMediathekIE` URL.
pub fn extract_ard_collection_id(url: &str) -> Option<String> {
    ard_mediathek_collection_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract legacy `documentId` from an `ARDIE` URL.
pub fn extract_ard_legacy_id(url: &str) -> Option<String> {
    ard_legacy_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Parse ARD Mediathek `page-gateway/pages/ard/item/{id}` JSON into [`InfoDict`].
pub fn parse_ard_page_gateway(
    json_input: &str,
    display_id: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_input, "ARD Mediathek page-gateway")?;

    let video_id = root
        .pointer("/tracking/atiCustomVars/contentId")
        .and_then(|v| {
            v.as_i64()
                .map(|n| n.to_string())
                .or_else(|| v.as_str().map(str::to_owned))
        })
        .unwrap_or_else(|| display_id.to_owned());

    let player_data = root
        .get("widgets")
        .and_then(Value::as_array)
        .and_then(|widgets| {
            widgets.iter().find(|w| {
                matches!(
                    json_str(w, "type"),
                    Some("player_ondemand") | Some("player_live")
                )
            })
        })
        .ok_or_else(|| ExtractorError::MissingField("player widget".to_owned()))?;

    if json_bool(player_data, "blockedByFsk") == Some(true) {
        return Err(ExtractorError::extractor(
            "This video is only available for age verified users or after 22:00",
            true,
        ));
    }

    let is_live = json_str(player_data, "type") == Some("player_live");
    let media_data = player_data
        .pointer("/mediaCollection/embedded")
        .unwrap_or(&Value::Null);

    let mut formats = Vec::new();
    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();

    if let Some(streams) = media_data.get("streams").and_then(Value::as_array) {
        for stream in streams {
            let kind = json_str(stream, "kind").unwrap_or("main");
            let preference = if kind == "main" { Some(1) } else { None };
            if let Some(media_arr) = stream.get("media").and_then(Value::as_array) {
                for (m_idx, media) in media_arr.iter().enumerate() {
                    let Some(media_url) = json_str(media, "url") else {
                        continue;
                    };
                    let ext = determine_ext(media_url).unwrap_or_else(|| "mp4".to_owned());
                    let is_hls = ext == "m3u8";
                    let lang = media
                        .pointer("/audios/0/languageCode")
                        .and_then(Value::as_str)
                        .unwrap_or("deu");
                    let fmt_id = if is_hls {
                        format!("hls-{kind}-{m_idx}")
                    } else {
                        format!("http-{kind}-{m_idx}")
                    };
                    let mut fmt = make_format(fmt_id, media_url, ext);
                    fmt.preference = preference;
                    fmt.language = Some(lang.to_owned());
                    fmt.language_preference = Some(if lang == "deu" { 10 } else { -10 });
                    fmt.format_note = json_str(media, "forcedLabel").map(str::to_owned);
                    fmt.width =
                        json_u64(media, "maxHResolutionPx").and_then(|v| u32::try_from(v).ok());
                    fmt.height =
                        json_u64(media, "maxVResolutionPx").and_then(|v| u32::try_from(v).ok());
                    fmt.vcodec = json_str(media, "videoCodec").map(str::to_owned);
                    if is_hls {
                        fmt.protocol =
                            Some(if is_live { "m3u8" } else { "m3u8_native" }.to_owned());
                    }
                    formats.push(fmt);
                }
            }
        }
    }

    if let Some(subs_arr) = media_data.get("subtitles").and_then(Value::as_array) {
        for sub in subs_arr {
            let lang = json_str(sub, "languageCode").unwrap_or("deu");
            if let Some(sources) = sub.get("sources").and_then(Value::as_array) {
                for src in sources {
                    if let Some(sub_url) = json_str(src, "url") {
                        let ext = match json_str(src, "kind") {
                            Some("webvtt") => "vtt",
                            Some("ebutt") => "ttml",
                            _ => "vtt",
                        };
                        push_subtitle(
                            &mut subtitles,
                            lang,
                            Subtitle {
                                url: Some(sub_url.to_owned()),
                                ext: ext.to_owned(),
                                ..Subtitle::default()
                            },
                        );
                    }
                }
            }
        }
    }

    let meta = media_data.get("meta").unwrap_or(&Value::Null);
    let title = json_str(meta, "title")
        .or_else(|| json_str(&root, "title"))
        .unwrap_or(&video_id)
        .to_owned();

    let mut thumbnails = Vec::new();
    if let Some(images) = meta.get("images").and_then(Value::as_array) {
        for img in images {
            if let Some(u) = json_str(img, "url") {
                thumbnails.push(Thumbnail {
                    url: u.to_owned(),
                    ..Thumbnail::default()
                });
            }
        }
    }

    let mut chapters = Vec::new();
    if let Some(ch_arr) = media_data
        .pointer("/pluginData/jumpmarks@all/chapterArray")
        .and_then(Value::as_array)
    {
        for ch in ch_arr {
            if let Some(start) = json_f64(ch, "chapterTime") {
                chapters.push(Chapter {
                    start_time: start,
                    end_time: start,
                    title: json_str(ch, "chapterTitle").map(str::to_owned),
                });
            }
        }
    }

    let mut extra = IndexMap::new();
    extra.insert("display_id".to_owned(), json!(display_id));
    if let Some(series) = json_str(meta, "seriesTitle") {
        extra.insert("series".to_owned(), json!(series));
    }
    if let Some(fsk) = json_str(&root, "fskRating")
        && let Ok(age) = fsk.trim_start_matches("FSK").parse::<u64>()
    {
        extra.insert("age_limit".to_owned(), json!(age));
    }

    Ok(InfoDict {
        id: video_id,
        title,
        extractor: Some("ARDMediathek".to_owned()),
        extractor_key: Some("ARDMediathek".to_owned()),
        description: json_str(meta, "synopsis").map(str::to_owned),
        channel: json_str(meta, "clipSourceName").map(str::to_owned),
        duration: json_f64(meta, "durationSeconds"),
        timestamp: json_str(meta, "broadcastedOnDateTime").and_then(parse_iso8601),
        is_live: Some(is_live),
        live_status: Some(if is_live { "is_live" } else { "not_live" }.to_owned()),
        formats,
        subtitles,
        thumbnails,
        chapters,
        extra,
        ..InfoDict::default()
    })
}

/// Parse legacy ARD `mediaInfo` JSON (`_mediaArray`, `_duration`, `_previewImage`).
pub fn parse_ard_legacy_media_info(
    json_input: &str,
    video_id: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_input, "ARD legacy mediaInfo")?;
    if json_bool(&root, "_geoblocked") == Some(true) {
        return Err(ExtractorError::extractor(
            "This video is not available due to geoblocking",
            true,
        ));
    }

    let is_audio = json_str(&root, "_type") == Some("audio");
    let mut formats = Vec::new();
    if let Some(media_array) = root.get("_mediaArray").and_then(Value::as_array) {
        for (num, media) in media_array.iter().enumerate() {
            if let Some(streams) = media.get("_mediaStreamArray").and_then(Value::as_array) {
                for stream in streams {
                    let quality = stream
                        .get("_quality")
                        .and_then(|q| {
                            q.as_str()
                                .map(str::to_owned)
                                .or_else(|| q.as_i64().map(|n| n.to_string()))
                        })
                        .unwrap_or_else(|| "0".to_owned());
                    let urls: Vec<&str> = match stream.get("_stream") {
                        Some(Value::String(s)) => vec![s.as_str()],
                        Some(Value::Array(arr)) => arr.iter().filter_map(Value::as_str).collect(),
                        _ => Vec::new(),
                    };
                    for stream_url in urls {
                        let ext = determine_ext(stream_url).unwrap_or_else(|| "mp4".to_owned());
                        let mut fmt =
                            make_format(format!("a{num}-{ext}-{quality}"), stream_url, ext);
                        if is_audio {
                            fmt.vcodec = Some("none".to_owned());
                        }
                        formats.push(fmt);
                    }
                }
            }
        }
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(sub_url) = json_str(&root, "_subtitleUrl") {
        push_subtitle(
            &mut subtitles,
            "de",
            Subtitle {
                url: Some(sub_url.to_owned()),
                ext: "ttml".to_owned(),
                ..Subtitle::default()
            },
        );
    }

    let mut thumbnails = Vec::new();
    if let Some(img) = json_str(&root, "_previewImage") {
        thumbnails.push(Thumbnail {
            url: img.to_owned(),
            ..Thumbnail::default()
        });
    }

    let is_live = json_bool(&root, "_isLive").unwrap_or(false);
    Ok(InfoDict {
        id: video_id.to_owned(),
        title: json_str(&root, "_title").unwrap_or(video_id).to_owned(),
        extractor: Some("ARD".to_owned()),
        extractor_key: Some("ARD".to_owned()),
        duration: json_i64(&root, "_duration").map(|d| d as f64),
        is_live: Some(is_live),
        live_status: Some(if is_live { "is_live" } else { "not_live" }.to_owned()),
        formats,
        subtitles,
        thumbnails,
        ..InfoDict::default()
    })
}

/// ARD Mediathek video/live extractor (`ARDBetaMediathekIE`, `IE_NAME = "ARDMediathek"`).
pub struct ARDBetaMediathekIE;

impl InfoExtractor for ARDBetaMediathekIE {
    fn ie_key(&self) -> &'static str {
        "ARDMediathek"
    }

    fn suitable(&self, url: &str) -> bool {
        ard_beta_mediathek_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let display_id = extract_ard_beta_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "ARDBetaMediathekIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_ard_page_gateway(json_body, &display_id)?;
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}

/// Legacy ARD extractor (`ARDIE`).
pub struct ARDIE;

impl InfoExtractor for ARDIE {
    fn ie_key(&self) -> &'static str {
        "ARD"
    }

    fn suitable(&self, url: &str) -> bool {
        ard_legacy_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id = extract_ard_legacy_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "ARDIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_ard_legacy_media_info(json_body, &video_id)?;
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}

/// ARD Mediathek collection/series extractor (`ARDMediathekIE`).
pub struct ARDMediathekIE;

impl InfoExtractor for ARDMediathekIE {
    fn ie_key(&self) -> &'static str {
        "ARDMediathekCollection"
    }

    fn suitable(&self, url: &str) -> bool {
        ard_mediathek_collection_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let collection_id = extract_ard_collection_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "ARDMediathekIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let root = parse_json_value(json_body, "ARD Mediathek collection")?;
        let title = json_str(&root, "title")
            .unwrap_or(&collection_id)
            .to_owned();
        let mut entries = Vec::new();
        if let Some(teasers) = root.pointer("/widgets/0/teasers").and_then(Value::as_array) {
            for t in teasers {
                if let Some(id) = json_str(t, "id") {
                    entries.push(json!({
                        "id": id,
                        "title": json_str(t, "shortTitle").or_else(|| json_str(t, "longTitle")),
                    }));
                }
            }
        }
        let mut extra = IndexMap::new();
        extra.insert("_type".to_owned(), json!("playlist"));
        extra.insert("entries".to_owned(), Value::Array(entries));

        Ok(InfoDict {
            id: collection_id,
            title,
            webpage_url: Some(url.to_owned()),
            extractor: Some(self.ie_key().to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            extra,
            ..InfoDict::default()
        })
    }
}
