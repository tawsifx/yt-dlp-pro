//! `GenericIe` implementing `yt_dlp/extractor/generic.py` behavior.
//!
//! Handles:
//! - Direct media URL detection (Content-Type, URL extension, `#EXTM3U` / `<MPD` magic)
//! - HTML `<video>`, `<audio>`, and `<source>` tag extraction
//! - OpenGraph (`og:video*`, `og:audio`, `og:title`, `og:description`, `og:image`)
//! - Twitter card (`twitter:player:stream`, `twitter:player`, `twitter:title`, `twitter:image`)
//! - JSON-LD (`<script type="application/ld+json">`) `VideoObject` / `AudioObject`
//! - M3U8 / MPD manifest link discovery in HTML

use std::collections::HashSet;

use regex::Regex;
use serde_json::Value;
use url::Url;

use crate::model::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Thumbnail};

const DIRECT_MEDIA_EXTS: &[&str] = &[
    "mp4", "m4v", "mov", "webm", "mkv", "flv", "avi", "wmv", "3gp", "ts", "mp3", "m4a", "aac",
    "ogg", "oga", "opus", "flac", "wav", "m3u8", "mpd", "f4m",
];

const AUDIO_EXTS: &[&str] = &["mp3", "m4a", "aac", "ogg", "oga", "opus", "flac", "wav"];

/// Generic fallback extractor matching `yt_dlp/extractor/generic.py`.
#[derive(Debug, Default, Clone, Copy)]
pub struct GenericIe;

impl GenericIe {
    pub fn new() -> Self {
        Self
    }

    /// Detect if a URL or Content-Type points directly to a media stream.
    pub fn detect_direct_media(&self, url: &str, content_type: Option<&str>) -> Option<Format> {
        if let Some(ct) = content_type {
            let ct_lower = ct
                .split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            let re = Regex::new(r"^(?P<type>audio|video|application)/(?P<subtype>[^;\s]+)$").ok();
            if let Some(re) = re
                && let Some(caps) = re.captures(&ct_lower)
            {
                let media_type = &caps["type"];
                let subtype = &caps["subtype"];
                let is_supported_app = media_type != "application"
                    || matches!(
                        subtype,
                        "ogg" | "mpegurl" | "x-mpegurl" | "vnd.apple.mpegurl" | "dash+xml"
                    );
                if is_supported_app {
                    let ext = url_ext(url).unwrap_or_else(|| mime_subtype_to_ext(subtype));
                    let protocol = if subtype.contains("mpegurl") || ext == "m3u8" {
                        Some("m3u8_native".to_owned())
                    } else if subtype == "dash+xml" || ext == "mpd" {
                        Some("http_dash_segments".to_owned())
                    } else {
                        Some(url_scheme_protocol(url))
                    };
                    return Some(Format {
                        format_id: subtype.to_owned(),
                        url: url.to_owned(),
                        ext,
                        vcodec: if media_type == "audio" {
                            Some("none".to_owned())
                        } else {
                            None
                        },
                        protocol,
                        ..Format::default()
                    });
                }
            }
        }

        // Fall back to URL extension check
        if let Some(ext) = url_ext(url)
            && DIRECT_MEDIA_EXTS.contains(&ext.as_str())
        {
            let is_audio = AUDIO_EXTS.contains(&ext.as_str());
            let protocol = match ext.as_str() {
                "m3u8" => "m3u8_native".to_owned(),
                "mpd" => "http_dash_segments".to_owned(),
                _ => url_scheme_protocol(url),
            };
            return Some(Format {
                format_id: ext.clone(),
                url: url.to_owned(),
                ext,
                vcodec: if is_audio {
                    Some("none".to_owned())
                } else {
                    None
                },
                protocol: Some(protocol),
                ..Format::default()
            });
        }

        None
    }

    /// Extract media formats and metadata from an HTML document.
    pub fn extract_from_html(
        &self,
        base_url: &str,
        html: &str,
    ) -> Result<InfoDict, ExtractorError> {
        let base = Url::parse(base_url)
            .map_err(|e| ExtractorError::InvalidUrl(format!("{base_url}: {e}")))?;

        let mut info = InfoDict {
            id: generic_id(base_url),
            title: extract_html_title(html).unwrap_or_else(|| generic_title(base_url)),
            webpage_url: Some(base_url.to_owned()),
            extractor: Some("generic".to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            ..InfoDict::default()
        };

        // 1. Check manifest magic bytes (#EXTM3U / <MPD)
        let trimmed = html.trim_start();
        if trimmed.starts_with("#EXTM3U") {
            info.formats.push(Format {
                format_id: "hls".to_owned(),
                url: base_url.to_owned(),
                ext: "mp4".to_owned(),
                protocol: Some("m3u8_native".to_owned()),
                ..Format::default()
            });
            return Ok(info);
        }
        if trimmed.starts_with("<MPD") || trimmed.starts_with("<?xml") && html.contains("<MPD") {
            info.formats.push(Format {
                format_id: "dash".to_owned(),
                url: base_url.to_owned(),
                ext: "mp4".to_owned(),
                protocol: Some("http_dash_segments".to_owned()),
                ..Format::default()
            });
            return Ok(info);
        }

        let mut seen_urls = HashSet::new();

        // 2. JSON-LD metadata
        extract_json_ld(&base, html, &mut info, &mut seen_urls);

        // 3. OpenGraph metadata
        extract_opengraph(&base, html, &mut info, &mut seen_urls);

        // 4. Twitter card metadata
        extract_twitter_cards(&base, html, &mut info, &mut seen_urls);

        // 5. HTML5 <video> / <audio> / <source> tags
        extract_html5_media(&base, html, &mut info, &mut seen_urls);

        // 6. M3U8 / MPD links in HTML/scripts
        extract_manifest_links(&base, html, &mut info, &mut seen_urls);

        if info.formats.is_empty() && info.url.is_none() {
            return Err(ExtractorError::extractor(
                format!("Unsupported URL: {base_url}"),
                true,
            ));
        }

        if let Some(first) = info.formats.first() {
            info.ext = Some(first.ext.clone());
        }

        Ok(info)
    }
}

impl InfoExtractor for GenericIe {
    fn ie_key(&self) -> &'static str {
        "Generic"
    }

    fn suitable(&self, url: &str) -> bool {
        url.starts_with("http://") || url.starts_with("https://") || url.starts_with("//")
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let normalized_url = if url.starts_with("//") {
            format!("https:{url}")
        } else {
            url.to_owned()
        };

        if !self.suitable(&normalized_url) {
            return Err(ExtractorError::InvalidUrl(format!(
                "'{url}' is not a valid URL"
            )));
        }

        let content_type = ctx.content_type.as_deref().or_else(|| {
            ctx.response_headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
                .map(|(_, v)| v.as_str())
        });

        if let Some(fmt) = self.detect_direct_media(&normalized_url, content_type) {
            let ext = fmt.ext.clone();
            return Ok(InfoDict {
                id: generic_id(&normalized_url),
                title: generic_title(&normalized_url),
                url: Some(normalized_url.clone()),
                webpage_url: Some(normalized_url),
                extractor: Some("generic".to_owned()),
                extractor_key: Some(self.ie_key().to_owned()),
                ext: Some(ext),
                direct: true,
                formats: vec![fmt],
                ..InfoDict::default()
            });
        }

        if let Some(webpage) = ctx.webpage.as_deref() {
            return self.extract_from_html(&normalized_url, webpage);
        }

        Err(ExtractorError::MissingField(
            "webpage HTML or direct media Content-Type required for GenericIe".to_owned(),
        ))
    }
}

fn push_format(
    info: &mut InfoDict,
    seen_urls: &mut HashSet<String>,
    resolved_url: String,
    mime_type: Option<&str>,
    is_audio_only: bool,
    format_id_hint: Option<&str>,
) {
    if !seen_urls.insert(resolved_url.clone()) {
        return;
    }
    let ext = url_ext(&resolved_url)
        .or_else(|| {
            mime_type.and_then(|m| {
                m.split('/')
                    .nth(1)
                    .map(|s| mime_subtype_to_ext(s.split(';').next().unwrap_or("")))
            })
        })
        .unwrap_or_else(|| "mp4".to_owned());

    let protocol = match ext.as_str() {
        "m3u8" => "m3u8_native".to_owned(),
        "mpd" => "http_dash_segments".to_owned(),
        _ => url_scheme_protocol(&resolved_url),
    };

    let format_id = format_id_hint
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{ext}-{}", info.formats.len()));

    info.formats.push(Format {
        format_id,
        url: resolved_url,
        ext,
        vcodec: if is_audio_only {
            Some("none".to_owned())
        } else {
            None
        },
        protocol: Some(protocol),
        ..Format::default()
    });
}

fn extract_html5_media(
    base: &Url,
    html: &str,
    info: &mut InfoDict,
    seen_urls: &mut HashSet<String>,
) {
    let video_tag_re = Regex::new(r"(?is)<video\b(?P<attrs>[^>]*)>(?P<body>.*?)</video>").ok();
    let audio_tag_re = Regex::new(r"(?is)<audio\b(?P<attrs>[^>]*)>(?P<body>.*?)</audio>").ok();
    let self_closing_re = Regex::new(r"(?is)<(?P<tag>video|audio)\b(?P<attrs>[^>]*)/?>").ok();
    let source_re = Regex::new(r"(?is)<source\b(?P<attrs>[^>]*)/?>").ok();

    for (is_audio, tag_re) in [(false, video_tag_re), (true, audio_tag_re)] {
        if let Some(re) = tag_re {
            for caps in re.captures_iter(html) {
                let attrs = &caps["attrs"];
                let body = &caps["body"];

                if let Some(src) = extract_attr(attrs, "src")
                    && let Some(resolved) = resolve_url(base, &src)
                {
                    let mime = extract_attr(attrs, "type");
                    push_format(
                        info,
                        seen_urls,
                        resolved,
                        mime.as_deref(),
                        is_audio,
                        Some(if is_audio {
                            "html5-audio"
                        } else {
                            "html5-video"
                        }),
                    );
                }

                if let Some(ref sre) = source_re {
                    for scaps in sre.captures_iter(body) {
                        let sattrs = &scaps["attrs"];
                        if let Some(src) = extract_attr(sattrs, "src")
                            && let Some(resolved) = resolve_url(base, &src)
                        {
                            let mime = extract_attr(sattrs, "type");
                            let audio_source = is_audio
                                || mime
                                    .as_deref()
                                    .is_some_and(|m| m.to_ascii_lowercase().starts_with("audio/"));
                            push_format(
                                info,
                                seen_urls,
                                resolved,
                                mime.as_deref(),
                                audio_source,
                                None,
                            );
                        }
                    }
                }
            }
        }
    }

    // Also catch self-closing <video src="..."> / <audio src="..."> without closing tag
    if let Some(re) = self_closing_re {
        for caps in re.captures_iter(html) {
            let is_audio = caps["tag"].eq_ignore_ascii_case("audio");
            let attrs = &caps["attrs"];
            if let Some(src) = extract_attr(attrs, "src")
                && let Some(resolved) = resolve_url(base, &src)
            {
                let mime = extract_attr(attrs, "type");
                push_format(info, seen_urls, resolved, mime.as_deref(), is_audio, None);
            }
        }
    }
}

fn extract_opengraph(base: &Url, html: &str, info: &mut InfoDict, seen_urls: &mut HashSet<String>) {
    if let Some(title) = extract_meta_content(html, "og:title") {
        info.title = title;
    }
    if info.description.is_none() {
        info.description = extract_meta_content(html, "og:description");
    }
    if let Some(thumb) = extract_meta_content(html, "og:image")
        && let Some(resolved) = resolve_url(base, &thumb)
    {
        info.thumbnails.push(Thumbnail {
            url: resolved,
            ..Thumbnail::default()
        });
    }

    let og_type = extract_meta_content(html, "og:video:type");
    let is_flash = og_type
        .as_deref()
        .is_some_and(|t| t.to_ascii_lowercase().contains("shockwave-flash"));

    if !is_flash {
        for prop in &["og:video:secure_url", "og:video:url", "og:video"] {
            if let Some(val) = extract_meta_content(html, prop)
                && let Some(resolved) = resolve_url(base, &val)
            {
                push_format(
                    info,
                    seen_urls,
                    resolved,
                    og_type.as_deref(),
                    false,
                    Some("og-video"),
                );
            }
        }
    }

    if let Some(val) = extract_meta_content(html, "og:audio")
        && let Some(resolved) = resolve_url(base, &val)
    {
        let audio_type = extract_meta_content(html, "og:audio:type");
        push_format(
            info,
            seen_urls,
            resolved,
            audio_type.as_deref(),
            true,
            Some("og-audio"),
        );
    }
}

fn extract_twitter_cards(
    base: &Url,
    html: &str,
    info: &mut InfoDict,
    seen_urls: &mut HashSet<String>,
) {
    if let Some(stream) = extract_meta_content(html, "twitter:player:stream")
        && let Some(resolved) = resolve_url(base, &stream)
    {
        let content_type = extract_meta_content(html, "twitter:player:stream:content_type");
        push_format(
            info,
            seen_urls,
            resolved,
            content_type.as_deref(),
            false,
            Some("twitter-stream"),
        );
    }

    if info.thumbnails.is_empty()
        && let Some(img) = extract_meta_content(html, "twitter:image")
        && let Some(resolved) = resolve_url(base, &img)
    {
        info.thumbnails.push(Thumbnail {
            url: resolved,
            ..Thumbnail::default()
        });
    }
}

fn extract_json_ld(base: &Url, html: &str, info: &mut InfoDict, seen_urls: &mut HashSet<String>) {
    let re = Regex::new(
        r#"(?is)<script[^>]+type=["']application/ld\+json["'][^>]*>(?P<json>.*?)</script>"#,
    )
    .ok();
    let Some(re) = re else {
        return;
    };

    for caps in re.captures_iter(html) {
        let raw_json = caps["json"].trim();
        let Ok(val) = serde_json::from_str::<Value>(raw_json) else {
            continue;
        };
        process_json_ld_value(base, &val, info, seen_urls);
    }
}

fn process_json_ld_value(
    base: &Url,
    val: &Value,
    info: &mut InfoDict,
    seen_urls: &mut HashSet<String>,
) {
    match val {
        Value::Array(arr) => {
            for item in arr {
                process_json_ld_value(base, item, info, seen_urls);
            }
        }
        Value::Object(map) => {
            if let Some(graph) = map.get("@graph") {
                process_json_ld_value(base, graph, info, seen_urls);
            }
            let obj_type = map.get("@type").and_then(Value::as_str).unwrap_or("");
            if obj_type == "VideoObject" || obj_type == "AudioObject" {
                let is_audio = obj_type == "AudioObject";
                if let Some(name) = map.get("name").and_then(Value::as_str) {
                    info.title = unescape_html(name);
                }
                if info.description.is_none()
                    && let Some(desc) = map.get("description").and_then(Value::as_str)
                {
                    info.description = Some(unescape_html(desc));
                }
                if info.duration.is_none()
                    && let Some(dur) = map.get("duration").and_then(Value::as_str)
                {
                    info.duration = parse_iso8601_duration(dur);
                }
                if let Some(thumb) = map.get("thumbnailUrl").and_then(Value::as_str)
                    && let Some(resolved) = resolve_url(base, thumb)
                {
                    info.thumbnails.push(Thumbnail {
                        url: resolved,
                        ..Thumbnail::default()
                    });
                }
                if let Some(content_url) = map.get("contentUrl").and_then(Value::as_str)
                    && let Some(resolved) = resolve_url(base, content_url)
                {
                    let mime = map.get("encodingFormat").and_then(Value::as_str);
                    push_format(info, seen_urls, resolved, mime, is_audio, Some("json-ld"));
                }
            }
        }
        _ => {}
    }
}

fn extract_manifest_links(
    base: &Url,
    html: &str,
    info: &mut InfoDict,
    seen_urls: &mut HashSet<String>,
) {
    let re =
        Regex::new(r#"["'](?P<url>(?:https?:)?//[^"'\s<>]+\.(?:m3u8|mpd)(?:\?[^"'\s<>]*)?)["']"#)
            .ok();
    let Some(re) = re else {
        return;
    };

    for caps in re.captures_iter(html) {
        let raw = caps["url"].replace("\\/", "/");
        if let Some(resolved) = resolve_url(base, &raw) {
            let is_mpd = resolved.contains(".mpd");
            push_format(
                info,
                seen_urls,
                resolved,
                None,
                false,
                Some(if is_mpd { "mpd" } else { "hls" }),
            );
        }
    }
}

fn extract_html_title(html: &str) -> Option<String> {
    let re = Regex::new(r"(?is)<title[^>]*>(?P<t>.*?)</title>").ok()?;
    let caps = re.captures(html)?;
    let title = unescape_html(caps["t"].trim());
    if title.is_empty() { None } else { Some(title) }
}

fn extract_meta_content(html: &str, name: &str) -> Option<String> {
    let meta_re = Regex::new(r"(?is)<meta\b(?P<attrs>[^>]+)>").ok()?;
    for caps in meta_re.captures_iter(html) {
        let attrs = &caps["attrs"];
        let prop = extract_attr(attrs, "property").or_else(|| extract_attr(attrs, "name"));
        if prop
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case(name))
            && let Some(content) =
                extract_attr(attrs, "content").or_else(|| extract_attr(attrs, "value"))
        {
            return Some(unescape_html(&content));
        }
    }
    None
}

fn extract_attr(attrs: &str, name: &str) -> Option<String> {
    let pattern = format!(
        r#"(?is)\b{}\s*=\s*(?:"(?P<dq>[^"]*)"|'(?P<sq>[^']*)'|(?P<uq>[^\s>]+))"#,
        regex::escape(name)
    );
    let re = Regex::new(&pattern).ok()?;
    let caps = re.captures(attrs)?;
    let val = caps
        .name("dq")
        .or_else(|| caps.name("sq"))
        .or_else(|| caps.name("uq"))?
        .as_str();
    Some(unescape_html(val))
}

fn resolve_url(base: &Url, raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    base.join(trimmed).ok().map(|u| u.to_string())
}

fn url_ext(raw_url: &str) -> Option<String> {
    let parsed = Url::parse(raw_url).ok()?;
    let path = parsed.path();
    let filename = path.rsplit('/').next()?;
    let (_, ext) = filename.rsplit_once('.')?;
    let ext_lower = ext.to_ascii_lowercase();
    if ext_lower.is_empty() || ext_lower.len() > 8 {
        None
    } else {
        Some(ext_lower)
    }
}

fn url_scheme_protocol(raw_url: &str) -> String {
    Url::parse(raw_url)
        .map(|u| u.scheme().to_owned())
        .unwrap_or_else(|_| "https".to_owned())
}

fn mime_subtype_to_ext(subtype: &str) -> String {
    match subtype {
        "mpeg" => "mp3".to_owned(),
        "x-mpegurl" | "vnd.apple.mpegurl" => "m3u8".to_owned(),
        "dash+xml" => "mpd".to_owned(),
        "quicktime" => "mov".to_owned(),
        "x-matroska" => "mkv".to_owned(),
        "x-flv" => "flv".to_owned(),
        other => other.to_owned(),
    }
}

fn generic_id(raw_url: &str) -> String {
    if let Ok(parsed) = Url::parse(raw_url)
        && let Some(seg) = parsed
            .path_segments()
            .and_then(|mut s| s.rfind(|p| !p.is_empty()))
    {
        let stem = seg.split('.').next().unwrap_or(seg);
        if !stem.is_empty() {
            return stem.to_owned();
        }
    }
    "video".to_owned()
}

fn generic_title(raw_url: &str) -> String {
    generic_id(raw_url)
}

fn unescape_html(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

/// Parse ISO-8601 duration strings like `"PT1H2M30S"` or `"PT45S"`.
pub fn parse_iso8601_duration(s: &str) -> Option<f64> {
    let re = Regex::new(
        r"^P(?:(?P<days>\d+)D)?(?:T(?:(?P<hours>\d+)H)?(?:(?P<mins>\d+)M)?(?:(?P<secs>\d+(?:\.\d+)?)S)?)?$",
    )
    .ok()?;
    let caps = re.captures(s.trim())?;
    let days: f64 = caps
        .name("days")
        .and_then(|m| m.as_str().parse().ok())
        .unwrap_or(0.0);
    let hours: f64 = caps
        .name("hours")
        .and_then(|m| m.as_str().parse().ok())
        .unwrap_or(0.0);
    let mins: f64 = caps
        .name("mins")
        .and_then(|m| m.as_str().parse().ok())
        .unwrap_or(0.0);
    let secs: f64 = caps
        .name("secs")
        .and_then(|m| m.as_str().parse().ok())
        .unwrap_or(0.0);
    let total = days * 86400.0 + hours * 3600.0 + mins * 60.0 + secs;
    if total > 0.0 || s.contains('0') {
        Some(total)
    } else {
        None
    }
}
