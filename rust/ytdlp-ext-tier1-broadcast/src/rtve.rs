//! RTVE extractors (`rtve.py`):
//! - `RTVEALaCartaIE`
//! - `RTVEAudioIE`
//! - `RTVELiveIE`
//! - `RTVEInfantilIE`

use std::sync::OnceLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::util::{
    determine_ext, extract_html_title, json_f64, json_str, make_format, parse_json_value,
    push_subtitle,
};

fn rtve_alacarta_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^https?://(?:www\.)?rtve\.es/(?:m/)?(?P<kind>(?:alacarta|play)/videos|filmoteca)/(?P<rest>(?:[^/?#]+/){2})(?P<id>\d+)",
        )
        .expect("valid RTVEALaCartaIE regex")
    })
}

fn rtve_infantil_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^https?://(?:www\.)?rtve\.es/infantil/serie/[^/?#]+/video/[^/?#]+/(?P<id>\d+)")
            .expect("valid RTVEInfantilIE regex")
    })
}

fn rtve_audio_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^https?://(?:www\.)?rtve\.es/(?:alacarta|play)/audios/(?:[^/?#]+/){2}(?P<id>\d+)",
        )
        .expect("valid RTVEAudioIE regex")
    })
}

fn rtve_live_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^https?://(?:www\.)?rtve\.es/(?:directo|play/videos/directo/[^/?#]+)/(?P<id>[a-zA-Z0-9-]+)",
        )
        .expect("valid RTVELiveIE regex")
    })
}

/// Extract video ID from an `RTVEALaCartaIE` URL (excluding `/directo/`).
pub fn extract_rtve_alacarta_id(url: &str) -> Option<String> {
    if let Some(caps) = rtve_alacarta_re().captures(url) {
        let rest = caps.name("rest")?.as_str();
        if rest.starts_with("directo") {
            return None;
        }
        return caps.name("id").map(|m| m.as_str().to_owned());
    }
    extract_rtve_infantil_id(url)
}

/// Extract video ID from an `RTVEInfantilIE` URL.
pub fn extract_rtve_infantil_id(url: &str) -> Option<String> {
    rtve_infantil_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract audio ID from an `RTVEAudioIE` URL.
pub fn extract_rtve_audio_id(url: &str) -> Option<String> {
    rtve_audio_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract live stream ID from an `RTVELiveIE` URL.
pub fn extract_rtve_live_id(url: &str) -> Option<String> {
    rtve_live_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Parse RTVE `/api/videos/{id}/config/alacarta_videos.json` (or `audios`) metadata JSON.
pub fn parse_rtve_metadata_json(
    json_input: &str,
    video_id: &str,
    is_audio: bool,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_input, "RTVE metadata JSON")?;
    let item = root.pointer("/page/items/0").unwrap_or(&root);

    if json_str(item, "state") == Some("DESPU") {
        return Err(ExtractorError::extractor(
            "The video is no longer available",
            true,
        ));
    }

    let title = json_str(item, "title")
        .or_else(|| json_str(item, "longTitle"))
        .unwrap_or(video_id)
        .to_owned();
    let duration = json_f64(item, "duration").map(|ms| ms / 1000.0);

    let mut thumbnails = Vec::new();
    if let Some(img) = json_str(item, "thumbnail") {
        thumbnails.push(Thumbnail {
            url: img.to_owned(),
            ..Thumbnail::default()
        });
    }

    let mut formats = Vec::new();
    if let Some(qualities) = item.get("qualities").and_then(Value::as_array) {
        for q in qualities {
            if let Some(file_url) = json_str(q, "filePath") {
                let ext = determine_ext(file_url)
                    .unwrap_or_else(|| if is_audio { "mp3" } else { "mp4" }.to_owned());
                let preset = json_str(q, "preset").unwrap_or("default");
                let mut fmt = make_format(preset, file_url, ext);
                if is_audio {
                    fmt.vcodec = Some("none".to_owned());
                }
                formats.push(fmt);
            }
        }
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(subs) = item.get("subtitles").and_then(Value::as_array) {
        for sub in subs {
            if let Some(sub_url) = json_str(sub, "src") {
                let lang = json_str(sub, "lang").unwrap_or("es");
                let ext = determine_ext(sub_url).unwrap_or_else(|| "vtt".to_owned());
                push_subtitle(
                    &mut subtitles,
                    lang,
                    Subtitle {
                        url: Some(sub_url.to_owned()),
                        ext,
                        ..Subtitle::default()
                    },
                );
            }
        }
    }

    let is_live = json_str(item, "consumption") == Some("DIRECTO");
    Ok(InfoDict {
        id: video_id.to_owned(),
        title,
        extractor: Some(
            if is_audio {
                "RTVEAudio"
            } else {
                "RTVEALaCarta"
            }
            .to_owned(),
        ),
        extractor_key: Some(
            if is_audio {
                "RTVEAudio"
            } else {
                "RTVEALaCarta"
            }
            .to_owned(),
        ),
        description: json_str(item, "description").map(str::to_owned),
        duration,
        is_live: Some(is_live),
        live_status: Some(if is_live { "is_live" } else { "not_live" }.to_owned()),
        formats,
        subtitles,
        thumbnails,
        ..InfoDict::default()
    })
}

/// `RTVEALaCartaIE` (`rtve.es:alacarta`).
pub struct RTVEALaCartaIE;

impl InfoExtractor for RTVEALaCartaIE {
    fn ie_key(&self) -> &'static str {
        "RTVEALaCarta"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_rtve_alacarta_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id = extract_rtve_alacarta_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "RTVEALaCartaIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_rtve_metadata_json(json_body, &video_id, false)?;
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}

/// `RTVEAudioIE` (`rtve.es:audio`).
pub struct RTVEAudioIE;

impl InfoExtractor for RTVEAudioIE {
    fn ie_key(&self) -> &'static str {
        "RTVEAudio"
    }

    fn suitable(&self, url: &str) -> bool {
        rtve_audio_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let audio_id = extract_rtve_audio_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "RTVEAudioIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_rtve_metadata_json(json_body, &audio_id, true)?;
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}

/// `RTVELiveIE` (`rtve.es:live`).
pub struct RTVELiveIE;

impl InfoExtractor for RTVELiveIE {
    fn ie_key(&self) -> &'static str {
        "RTVELive"
    }

    fn suitable(&self, url: &str) -> bool {
        rtve_live_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let live_id = extract_rtve_live_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let html = ctx.webpage.as_deref().ok_or_else(|| {
            ExtractorError::MissingField("RTVELiveIE requires webpage".to_owned())
        })?;
        let title = extract_html_title(html).unwrap_or_else(|| live_id.clone());

        static SETUP_RE: OnceLock<Regex> = OnceLock::new();
        let re = SETUP_RE.get_or_init(|| {
            Regex::new(r#"(?is)data-setup='(?P<json>[^']+)'"#).expect("valid data-setup regex")
        });
        let mut extra = IndexMap::new();
        if let Some(caps) = re.captures(html)
            && let Some(json_m) = caps.name("json")
            && let Ok(val) = parse_json_value(json_m.as_str(), "RTVE data-setup")
            && let Some(asset) = json_str(&val, "idAsset")
        {
            extra.insert("asset_id".to_owned(), Value::String(asset.to_owned()));
        }

        Ok(InfoDict {
            id: live_id,
            title,
            webpage_url: Some(url.to_owned()),
            extractor: Some(self.ie_key().to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            is_live: Some(true),
            live_status: Some("is_live".to_owned()),
            extra,
            ..InfoDict::default()
        })
    }
}

/// `RTVEInfantilIE` (`rtve.es/infantil/...`).
pub struct RTVEInfantilIE;

impl InfoExtractor for RTVEInfantilIE {
    fn ie_key(&self) -> &'static str {
        "RTVEInfantil"
    }

    fn suitable(&self, url: &str) -> bool {
        rtve_infantil_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id = extract_rtve_infantil_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "RTVEInfantilIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_rtve_metadata_json(json_body, &video_id, false)?;
        info.extractor = Some(self.ie_key().to_owned());
        info.extractor_key = Some(self.ie_key().to_owned());
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}
