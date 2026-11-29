//! CNN extractors (`cnn.py`):
//! - `CNNIE`
//! - `CNNIndonesiaIE`

use std::sync::OnceLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::util::{
    clean_html, extract_html_meta, html_unescape, json_str, json_u64, make_format, parse_duration,
    parse_json_value, parse_resolution, timestamp_to_upload_date,
};

fn cnn_valid_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^https?://(?:(?:edition|www|money|cnnespanol)\.)?cnn\.com/(?P<display_id>[^?#]+?)(?:/index\.html)?(?:[?#]|$)",
        )
        .expect("valid CNNIE regex")
    })
}

fn cnn_indonesia_valid_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^https?://www\.cnnindonesia\.com/[\w-]+/(?P<upload_date>\d{8})\d+-\d+-(?P<id>\d+)/(?P<display_id>[\w-]+)",
        )
        .expect("valid CNNIndonesiaIE regex")
    })
}

/// Extract `display_id` from a `CNNIE` URL, excluding `audio/` paths.
pub fn extract_cnn_display_id(url: &str) -> Option<String> {
    let caps = cnn_valid_re().captures(url)?;
    let display_id = caps.name("display_id")?.as_str();
    if display_id == "audio" || display_id.starts_with("audio/") {
        return None;
    }
    Some(display_id.to_owned())
}

/// Extract `(upload_date, id, display_id)` from a `CNNIndonesiaIE` URL.
pub fn extract_cnn_indonesia_id(url: &str) -> Option<(String, String, String)> {
    let caps = cnn_indonesia_valid_re().captures(url)?;
    Some((
        caps.name("upload_date")?.as_str().to_owned(),
        caps.name("id")?.as_str().to_owned(),
        caps.name("display_id")?.as_str().to_owned(),
    ))
}

fn extract_attr(tag: &str, attr: &str) -> Option<String> {
    let pattern = format!(r#"(?is)\b{}=["']([^"']*)["']"#, regex::escape(attr));
    let re = Regex::new(&pattern).ok()?;
    re.captures(tag)
        .and_then(|c| c.get(1))
        .map(|m| html_unescape(m.as_str()))
}

/// Parsed CNN `fave.api.cnn.io` output: `(formats, subtitles, info)`.
pub type CnnVideoApiResult = (Vec<Format>, IndexMap<String, Vec<Subtitle>>, InfoDict);

/// Parse `fave.api.cnn.io/v1/video` JSON into `(formats, subtitles, metadata)`.
pub fn parse_cnn_video_api(
    json_str_input: &str,
    media_id: &str,
) -> Result<CnnVideoApiResult, ExtractorError> {
    static RES_TBR_RE: OnceLock<Regex> = OnceLock::new();
    let res_tbr_re = RES_TBR_RE.get_or_init(|| {
        Regex::new(r"-(\d+x\d+)_(\d+)k\.mp4").expect("valid CNN resolution/tbr regex")
    });

    let root = parse_json_value(json_str_input, "CNN fave API")?;
    let mut formats = Vec::new();
    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();

    if let Some(files) = root.get("files").and_then(Value::as_array) {
        for f in files {
            let Some(file_uri) = json_str(f, "fileUri") else {
                continue;
            };
            let mut fmt = make_format("direct", file_uri, "mp4");
            fmt.quality = Some(1.0);
            if let Some(caps) = res_tbr_re.captures(file_uri) {
                if let Some(res) = caps.get(1) {
                    let (w, h) = parse_resolution(res.as_str());
                    fmt.width = w;
                    fmt.height = h;
                }
                if let Some(tbr) = caps.get(2).and_then(|m| m.as_str().parse::<f64>().ok()) {
                    fmt.tbr = Some(tbr);
                }
            }
            formats.push(fmt);
        }
    }

    if let Some(types) = root
        .get("closedCaptions")
        .and_then(|c| c.get("types"))
        .and_then(Value::as_array)
    {
        for t in types {
            if let Some(track) = t.get("track")
                && let Some(sub_url) = json_str(track, "url")
            {
                let lang = json_str(track, "lang").unwrap_or("en").to_owned();
                let name = json_str(track, "label").map(str::to_owned);
                subtitles.entry(lang).or_default().push(Subtitle {
                    url: Some(sub_url.to_owned()),
                    ext: "vtt".to_owned(),
                    name,
                    ..Subtitle::default()
                });
            }
        }
    }

    let ts = root
        .get("dateCreated")
        .and_then(|d| json_u64(d, "uts"))
        .and_then(|ms| i64::try_from(ms / 1000).ok());
    let info = InfoDict {
        id: media_id.to_owned(),
        title: json_str(&root, "headline").unwrap_or(media_id).to_owned(),
        description: json_str(&root, "description").map(clean_html),
        duration: json_u64(&root, "trt").map(|d| d as f64),
        timestamp: ts,
        upload_date: ts.and_then(timestamp_to_upload_date),
        formats: formats.clone(),
        subtitles: subtitles.clone(),
        ..InfoDict::default()
    };

    Ok((formats, subtitles, info))
}

/// Parse CNN webpage HTML (`div[data-component-name="video-player"]`) into `InfoDict`.
pub fn parse_cnn_webpage(
    webpage: &str,
    display_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    static PLAYER_DIV_RE: OnceLock<Regex> = OnceLock::new();
    let player_div_re = PLAYER_DIV_RE.get_or_init(|| {
        Regex::new(r#"(?is)<div\b[^>]*\bdata-component-name=["']video-player["'][^>]*>"#)
            .expect("valid CNN video-player regex")
    });

    let mut entries = Vec::new();
    for m in player_div_re.find_iter(webpage) {
        let tag = m.as_str();
        let Some(media_id) = extract_attr(tag, "data-media-id") else {
            continue;
        };
        let title = extract_attr(tag, "data-headline")
            .map(|s| clean_html(&s))
            .unwrap_or_else(|| media_id.clone());
        let description = extract_attr(tag, "data-description").map(|s| clean_html(&s));
        let duration = extract_attr(tag, "data-duration").and_then(|d| parse_duration(&d));
        let mut thumbnails = Vec::new();
        if let Some(poster_raw) = extract_attr(tag, "data-poster-image-override")
            && let Ok(poster_val) = parse_json_value(&poster_raw, "CNN poster")
            && let Some(uri) = poster_val.get("big").and_then(|b| json_str(b, "uri"))
        {
            thumbnails.push(Thumbnail {
                url: uri.to_owned(),
                ..Thumbnail::default()
            });
        }
        entries.push(InfoDict {
            id: media_id,
            title,
            webpage_url: url.map(str::to_owned),
            extractor: Some("CNN".to_owned()),
            extractor_key: Some("CNN".to_owned()),
            description,
            duration,
            thumbnails,
            ..InfoDict::default()
        });
    }

    if entries.is_empty() {
        return Err(ExtractorError::parse(
            "CNN",
            "No video-player elements found in CNN webpage",
        ));
    }

    if entries.len() == 1 {
        let mut single = entries.remove(0);
        single.extra.insert(
            "display_id".to_owned(),
            Value::String(display_id.to_owned()),
        );
        return Ok(single);
    }

    let playlist_entries: Vec<Value> = entries
        .iter()
        .map(|e| {
            json!({
                "id": e.id,
                "title": e.title,
                "description": e.description,
                "duration": e.duration,
            })
        })
        .collect();

    let mut playlist = InfoDict {
        id: display_id.to_owned(),
        title: extract_html_meta(webpage, "title").unwrap_or_else(|| display_id.to_owned()),
        webpage_url: url.map(str::to_owned),
        extractor: Some("CNN".to_owned()),
        extractor_key: Some("CNN".to_owned()),
        ..InfoDict::default()
    };
    playlist
        .extra
        .insert("_type".to_owned(), Value::String("playlist".to_owned()));
    playlist
        .extra
        .insert("entries".to_owned(), Value::Array(playlist_entries));
    Ok(playlist)
}

/// Parse CNN Indonesia webpage HTML (JSON-LD `VideoObject` + meta keywords) into `InfoDict`.
pub fn parse_cnn_indonesia_webpage(
    webpage: &str,
    video_id: &str,
    upload_date: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    static JSON_LD_RE: OnceLock<Regex> = OnceLock::new();
    let json_ld_re = JSON_LD_RE.get_or_init(|| {
        Regex::new(r#"(?is)<script\b[^>]*type=["']application/ld\+json["'][^>]*>(.*?)</script>"#)
            .expect("valid JSON-LD regex")
    });

    let mut video_ld: Option<Value> = None;
    for caps in json_ld_re.captures_iter(webpage) {
        let Some(raw) = caps.get(1).map(|m| m.as_str().trim()) else {
            continue;
        };
        if let Ok(val) = parse_json_value(raw, "CNNIndonesia JSON-LD")
            && json_str(&val, "@type") == Some("VideoObject")
        {
            video_ld = Some(val);
            break;
        }
    }

    let ld = video_ld.ok_or_else(|| {
        ExtractorError::parse("CNNIndonesia", "No VideoObject JSON-LD found in webpage")
    })?;

    let title = json_str(&ld, "name")
        .or_else(|| extract_html_meta(webpage, "title").as_deref().map(|_| ""))
        .unwrap_or(video_id)
        .to_owned();
    let description = json_str(&ld, "description").map(clean_html);
    let embed_url = json_str(&ld, "embedUrl").map(str::to_owned);
    let duration = json_str(&ld, "duration").and_then(parse_duration);

    let mut info = InfoDict {
        id: video_id.to_owned(),
        title,
        url: embed_url,
        webpage_url: url.map(str::to_owned),
        extractor: Some("CNNIndonesia".to_owned()),
        extractor_key: Some("CNNIndonesia".to_owned()),
        description,
        duration,
        upload_date: Some(upload_date.to_owned()),
        ..InfoDict::default()
    };

    if let Some(thumb) = json_str(&ld, "thumbnailUrl") {
        info.thumbnails.push(Thumbnail {
            url: thumb.to_owned(),
            ..Thumbnail::default()
        });
    }
    if let Some(keywords) = extract_html_meta(webpage, "keywords") {
        info.tags = keywords
            .split(", ")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
    }

    Ok(info)
}

/// Extractor for CNN (`cnn.com`).
#[derive(Debug, Default, Clone, Copy)]
pub struct CNNIE;

impl InfoExtractor for CNNIE {
    fn ie_key(&self) -> &'static str {
        "CNN"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_cnn_display_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let display_id = extract_cnn_display_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        if let Some(json) = ctx.player_response_json.as_deref() {
            let (_, _, mut info) = parse_cnn_video_api(json, &display_id)?;
            info.extractor = Some("CNN".to_owned());
            info.extractor_key = Some("CNN".to_owned());
            info.webpage_url = Some(url.to_owned());
            return Ok(info);
        }
        if let Some(webpage) = ctx.webpage.as_deref() {
            return parse_cnn_webpage(webpage, &display_id, Some(url));
        }
        Err(ExtractorError::MissingField(
            "webpage or player_response_json required for CNNIE::extract".to_owned(),
        ))
    }
}

/// Extractor for CNN Indonesia (`cnnindonesia.com`).
#[derive(Debug, Default, Clone, Copy)]
pub struct CNNIndonesiaIE;

impl InfoExtractor for CNNIndonesiaIE {
    fn ie_key(&self) -> &'static str {
        "CNNIndonesia"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_cnn_indonesia_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (upload_date, video_id, _) = extract_cnn_indonesia_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let webpage = ctx.webpage.as_deref().ok_or_else(|| {
            ExtractorError::MissingField("webpage required for CNNIndonesiaIE::extract".to_owned())
        })?;
        parse_cnn_indonesia_webpage(webpage, &video_id, &upload_date, Some(url))
    }
}
