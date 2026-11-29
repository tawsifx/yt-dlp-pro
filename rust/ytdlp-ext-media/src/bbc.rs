//! BBC extractors (`bbc.py`):
//! - `BBCCoUkIE`
//! - `BBCIE`
//! - `BBCCoUkArticleIE`
//! - `BBCCoUkIPlayerGroupIE`

use std::sync::OnceLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::util::{
    extract_html_meta, extract_json_after_marker, json_str, json_u64, make_format, parse_json_value,
};

const BBC_ID_REGEX: &str = r"(?:[pbml][\da-z]{7}|w[\da-z]{7,14})";

fn bbc_couk_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"^https?://(?:www\.)?bbc\.co\.uk/(?P<section>programmes/|iplayer(?:/[^/]+)?/(?:episode/|playlist/)|music/(?:clips|audiovideo/popular)[/#]|radio/player/|events/[^/]+/play/[^/]+/)(?P<id>{BBC_ID_REGEX})(?P<tail>.*)$"
        ))
        .expect("valid BBCCoUkIE regex")
    })
}

fn bbc_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^https?://(?:www\.)?(?:bbc\.(?:com|co\.uk)|bbcnewsd73hkzno2ini43t4gblxvycyac5aw4gnv7t2rccijh7745uqd\.onion|bbcweb3hytmzhn5d532owbu6oqadra5z3ar726vq5kgwwn6aucdccrad\.onion)/(?:[^/]+/)+(?P<id>[^/#?]+)",
        )
        .expect("valid BBCIE regex")
    })
}

fn bbc_article_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^https?://(?:www\.)?bbc\.co\.uk/programmes/articles/(?P<id>[a-zA-Z0-9]+)")
            .expect("valid BBCCoUkArticleIE regex")
    })
}

fn bbc_iplayer_group_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"^https?://(?:www\.)?bbc\.co\.uk/iplayer/group/(?P<id>{BBC_ID_REGEX})"
        ))
        .expect("valid BBCCoUkIPlayerGroupIE regex")
    })
}

/// Extract programme/episode ID from a `BBCCoUkIE` URL, enforcing negative lookahead exclusions.
pub fn extract_bbc_couk_id(url: &str) -> Option<String> {
    let caps = bbc_couk_re().captures(url)?;
    let section = caps.name("section")?.as_str();
    let id = caps.name("id")?.as_str();
    let tail = caps.name("tail").map(|m| m.as_str()).unwrap_or("");
    if section == "programmes/" && tail.starts_with("articles/") {
        return None;
    }
    if tail.starts_with("/episodes")
        || tail.starts_with("/broadcasts")
        || tail.starts_with("/clips")
    {
        return None;
    }
    Some(id.to_owned())
}

/// Extract article/page ID from a `BBCIE` URL.
pub fn extract_bbc_id(url: &str) -> Option<String> {
    bbc_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract article ID from a `BBCCoUkArticleIE` URL.
pub fn extract_bbc_article_id(url: &str) -> Option<String> {
    bbc_article_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract group ID from a `BBCCoUkIPlayerGroupIE` URL.
pub fn extract_bbc_iplayer_group_id(url: &str) -> Option<String> {
    bbc_iplayer_group_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Parsed BBC media selector output: `(formats, subtitles)`.
pub type MediaSelectorResult = (Vec<Format>, IndexMap<String, Vec<Subtitle>>);

/// Parse BBC `mediaselector/6/select/...` JSON into `(formats, subtitles)`.
pub fn parse_bbc_mediaselector(
    json_str_input: &str,
) -> Result<MediaSelectorResult, ExtractorError> {
    let root = parse_json_value(json_str_input, "BBC mediaselector")?;
    if let Some(err) = json_str(&root, "result") {
        return Err(ExtractorError::extractor(
            format!("bbc.co.uk returned error: {err}"),
            true,
        ));
    }

    let mut formats = Vec::new();
    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    let mut seen_urls: Vec<String> = Vec::new();

    let Some(medias) = root.get("media").and_then(Value::as_array) else {
        return Ok((formats, subtitles));
    };

    for media in medias {
        let kind = json_str(media, "kind").unwrap_or("");
        let Some(connections) = media.get("connection").and_then(Value::as_array) else {
            continue;
        };

        if kind == "captions" {
            for conn in connections {
                if let Some(href) = json_str(conn, "href") {
                    subtitles
                        .entry("en".to_owned())
                        .or_default()
                        .push(Subtitle {
                            url: Some(href.to_owned()),
                            ext: "ttml".to_owned(),
                            ..Subtitle::default()
                        });
                    break;
                }
            }
            continue;
        }

        if kind != "video" && kind != "audio" {
            continue;
        }

        let bitrate = json_u64(media, "bitrate").map(|b| b as f64);
        let encoding = json_str(media, "encoding").map(str::to_owned);
        let width = json_u64(media, "width").and_then(|w| u32::try_from(w).ok());
        let height = json_u64(media, "height").and_then(|h| u32::try_from(h).ok());
        let file_size = json_u64(media, "media_file_size");

        for conn in connections {
            let Some(href) = json_str(conn, "href") else {
                continue;
            };
            if seen_urls.iter().any(|u| u == href) {
                continue;
            }
            seen_urls.push(href.to_owned());

            let supplier = json_str(conn, "supplier");
            let conn_kind = json_str(conn, "kind");
            let protocol = json_str(conn, "protocol").unwrap_or("https");
            let transfer_format = json_str(conn, "transferFormat");

            let mut format_id = supplier.or(conn_kind).unwrap_or(protocol).to_owned();
            if supplier.is_none()
                && let Some(br) = bitrate
            {
                format_id.push_str(&format!("-{}", br as u64));
            }

            let ext = match transfer_format {
                Some("hls") => "mp4",
                Some("dash") => "mpd",
                _ if kind == "audio" => "m4a",
                _ => "mp4",
            };

            let mut fmt = make_format(format_id, href, ext);
            fmt.filesize = file_size;
            fmt.protocol = Some(
                match transfer_format {
                    Some("hls") => "m3u8_native",
                    Some("dash") => "http_dash_segments",
                    _ => protocol,
                }
                .to_owned(),
            );
            if kind == "video" {
                fmt.width = width;
                fmt.height = height;
                fmt.tbr = bitrate;
                fmt.vcodec = encoding.clone();
            } else {
                fmt.abr = bitrate;
                fmt.acodec = encoding.clone();
                fmt.vcodec = Some("none".to_owned());
            }
            formats.push(fmt);
        }
    }

    Ok((formats, subtitles))
}

/// Parse BBC iPlayer / BBC.co.uk webpage HTML (or `mediator.bind` JSON) into `InfoDict`.
pub fn parse_bbc_webpage(
    webpage: &str,
    group_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    static MEDIATOR_RE: OnceLock<Regex> = OnceLock::new();
    static VPID_RE: OnceLock<Regex> = OnceLock::new();
    static ERROR_RE: OnceLock<Regex> = OnceLock::new();

    let error_re = ERROR_RE.get_or_init(|| {
        Regex::new(
            r#"(?s)<div\b[^>]+\bclass=["'](?:smp|playout)__message delta["'][^>]*>\s*([^<]+?)\s*<"#,
        )
        .expect("valid BBC error regex")
    });
    if let Some(caps) = error_re.captures(webpage)
        && let Some(msg) = caps.get(1)
    {
        return Err(ExtractorError::extractor(msg.as_str().trim(), true));
    }

    let mediator_re = MEDIATOR_RE
        .get_or_init(|| Regex::new(r"mediator\.bind\(").expect("valid mediator.bind regex"));
    let vpid_re = VPID_RE.get_or_init(|| {
        Regex::new(&format!(r#""vpid"\s*:\s*"({BBC_ID_REGEX})""#)).expect("valid vpid regex")
    });

    let mut programme_id: Option<String> = None;
    let mut duration: Option<f64> = None;

    if let Some(json_slice) = extract_json_after_marker(webpage, mediator_re)
        && let Ok(val) = parse_json_value(json_slice, "BBC mediator.bind")
        && let Some(player) = val.get("player")
    {
        programme_id = json_str(player, "vpid").map(str::to_owned);
        duration = json_u64(player, "duration").map(|d| d as f64);
    }

    if programme_id.is_none()
        && let Some(caps) = vpid_re.captures(webpage)
    {
        programme_id = caps.get(1).map(|m| m.as_str().to_owned());
    }

    let id = programme_id.unwrap_or_else(|| group_id.to_owned());
    let title = extract_html_meta(webpage, "title").unwrap_or_else(|| format!("BBC {id}"));
    let description = extract_html_meta(webpage, "description");
    let thumbnail = extract_html_meta(webpage, "image");

    let mut info = InfoDict {
        id,
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("BBCCoUk".to_owned()),
        extractor_key: Some("BBCCoUk".to_owned()),
        description,
        duration,
        ..InfoDict::default()
    };
    if let Some(thumb) = thumbnail {
        info.thumbnails.push(Thumbnail {
            url: thumb,
            ..Thumbnail::default()
        });
    }
    Ok(info)
}

/// Parse BBC article page HTML (`bbc.co.uk/programmes/articles/<id>`) into playlist `InfoDict`.
pub fn parse_bbc_article(
    webpage: &str,
    article_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    static CLIP_RE: OnceLock<Regex> = OnceLock::new();
    let clip_re = CLIP_RE.get_or_init(|| {
        Regex::new(r#"<div[^>]+typeof="Clip"[^>]+resource="([^"]+)""#)
            .expect("valid BBC article clip regex")
    });

    let title =
        extract_html_meta(webpage, "title").unwrap_or_else(|| format!("BBC Article {article_id}"));
    let description = extract_html_meta(webpage, "description");

    let entries: Vec<Value> = clip_re
        .captures_iter(webpage)
        .filter_map(|c| {
            c.get(1)
                .map(|m| json!({ "url": m.as_str(), "ie_key": "BBCCoUk" }))
        })
        .collect();

    let mut info = InfoDict {
        id: article_id.to_owned(),
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("BBCCoUkArticle".to_owned()),
        extractor_key: Some("BBCCoUkArticle".to_owned()),
        description,
        ..InfoDict::default()
    };
    info.extra
        .insert("_type".to_owned(), Value::String("playlist".to_owned()));
    info.extra
        .insert("entries".to_owned(), Value::Array(entries));
    Ok(info)
}

/// Parse BBC iPlayer Group GraphQL JSON (`graph.ibl.api.bbc.co.uk`) into playlist `InfoDict`.
pub fn parse_bbc_iplayer_group(
    json_str_input: &str,
    group_id: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_str_input, "BBCCoUkIPlayerGroup")?;
    let programme = root
        .get("data")
        .and_then(|d| d.get("programme"))
        .unwrap_or(&root);

    let title = programme
        .get("title")
        .and_then(|t| json_str(t, "default"))
        .unwrap_or(group_id)
        .to_owned();
    let description = programme
        .get("synopses")
        .or_else(|| programme.get("synopsis"))
        .and_then(|s| {
            json_str(s, "large")
                .or_else(|| json_str(s, "medium"))
                .or_else(|| json_str(s, "small"))
        })
        .map(str::to_owned);

    let mut entries = Vec::new();
    if let Some(results) = programme
        .get("entities")
        .and_then(|e| e.get("results"))
        .and_then(Value::as_array)
    {
        for el in results {
            let ep = el.get("episode").unwrap_or(el);
            let Some(ep_id) = json_str(ep, "id") else {
                continue;
            };
            let ep_title = ep
                .get("subtitle")
                .and_then(|s| json_str(s, "default"))
                .or_else(|| ep.get("title").and_then(|t| json_str(t, "default")))
                .unwrap_or(ep_id);
            entries.push(json!({
                "id": ep_id,
                "title": ep_title,
                "url": format!("https://www.bbc.co.uk/iplayer/episode/{ep_id}"),
                "ie_key": "BBCCoUk",
            }));
        }
    }

    let mut info = InfoDict {
        id: group_id.to_owned(),
        title,
        webpage_url: Some(format!("https://www.bbc.co.uk/iplayer/group/{group_id}")),
        extractor: Some("BBCCoUkIPlayerGroup".to_owned()),
        extractor_key: Some("BBCCoUkIPlayerGroup".to_owned()),
        description,
        ..InfoDict::default()
    };
    info.extra
        .insert("_type".to_owned(), Value::String("playlist".to_owned()));
    info.extra
        .insert("entries".to_owned(), Value::Array(entries));
    Ok(info)
}

/// Extractor for BBC iPlayer / `bbc.co.uk/programmes` & `/iplayer/episode/...`.
#[derive(Debug, Default, Clone, Copy)]
pub struct BBCCoUkIE;

impl InfoExtractor for BBCCoUkIE {
    fn ie_key(&self) -> &'static str {
        "BBCCoUk"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_bbc_couk_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let group_id = extract_bbc_couk_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        if let Some(json) = ctx.player_response_json.as_deref() {
            let (formats, subtitles) = parse_bbc_mediaselector(json)?;
            let mut info = InfoDict {
                id: group_id.clone(),
                title: format!("BBC {group_id}"),
                webpage_url: Some(url.to_owned()),
                extractor: Some("BBCCoUk".to_owned()),
                extractor_key: Some("BBCCoUk".to_owned()),
                formats,
                subtitles,
                ..InfoDict::default()
            };
            if let Some(webpage) = ctx.webpage.as_deref() {
                let web_info = parse_bbc_webpage(webpage, &group_id, Some(url))?;
                info.id = web_info.id;
                info.title = web_info.title;
                info.description = web_info.description;
                info.duration = web_info.duration;
                info.thumbnails = web_info.thumbnails;
            }
            return Ok(info);
        }
        if let Some(webpage) = ctx.webpage.as_deref() {
            return parse_bbc_webpage(webpage, &group_id, Some(url));
        }
        Err(ExtractorError::MissingField(
            "webpage or player_response_json required for BBCCoUkIE::extract".to_owned(),
        ))
    }
}

/// Extractor for general `bbc.com` / `bbc.co.uk` pages (`BBCIE`).
#[derive(Debug, Default, Clone, Copy)]
pub struct BBCIE;

impl InfoExtractor for BBCIE {
    fn ie_key(&self) -> &'static str {
        "BBC"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_bbc_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            extract_bbc_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        if let Some(json) = ctx.player_response_json.as_deref() {
            let (formats, subtitles) = parse_bbc_mediaselector(json)?;
            return Ok(InfoDict {
                id: id.clone(),
                title: format!("BBC {id}"),
                webpage_url: Some(url.to_owned()),
                extractor: Some("BBC".to_owned()),
                extractor_key: Some("BBC".to_owned()),
                formats,
                subtitles,
                ..InfoDict::default()
            });
        }
        if let Some(webpage) = ctx.webpage.as_deref() {
            let mut info = parse_bbc_webpage(webpage, &id, Some(url))?;
            info.extractor = Some("BBC".to_owned());
            info.extractor_key = Some("BBC".to_owned());
            return Ok(info);
        }
        Err(ExtractorError::MissingField(
            "webpage or player_response_json required for BBCIE::extract".to_owned(),
        ))
    }
}

/// Extractor for BBC programme articles (`bbc.co.uk/programmes/articles/<id>`).
#[derive(Debug, Default, Clone, Copy)]
pub struct BBCCoUkArticleIE;

impl InfoExtractor for BBCCoUkArticleIE {
    fn ie_key(&self) -> &'static str {
        "BBCCoUkArticle"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_bbc_article_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id = extract_bbc_article_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let webpage = ctx.webpage.as_deref().ok_or_else(|| {
            ExtractorError::MissingField(
                "webpage required for BBCCoUkArticleIE::extract".to_owned(),
            )
        })?;
        parse_bbc_article(webpage, &id, Some(url))
    }
}

/// Extractor for BBC iPlayer groups (`bbc.co.uk/iplayer/group/<id>`).
#[derive(Debug, Default, Clone, Copy)]
pub struct BBCCoUkIPlayerGroupIE;

impl InfoExtractor for BBCCoUkIPlayerGroupIE {
    fn ie_key(&self) -> &'static str {
        "BBCCoUkIPlayerGroup"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_bbc_iplayer_group_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id = extract_bbc_iplayer_group_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let payload = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "player_response_json or webpage required for BBCCoUkIPlayerGroupIE::extract"
                        .to_owned(),
                )
            })?;
        parse_bbc_iplayer_group(payload, &id)
    }
}
