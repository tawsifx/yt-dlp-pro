//! Shared parsing utilities for `ytdlp-ext-tier1-social2` extractors.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use url::Url;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, Thumbnail};

static META_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?is)<meta\b[^>]*>"#).expect("valid meta tag regex"));
static ATTR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)\b([a-zA-Z0-9_:.-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))"#)
        .expect("valid attribute regex")
});
static TITLE_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<title\b[^>]*>(.*?)</title>").expect("valid title regex"));
static HTML_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<[^>]+>").expect("valid html tag regex"));
static ISO8601_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(\d{4})-(\d{2})-(\d{2})[T ](\d{2}):(\d{2}):(\d{2})(?:\.\d+)?(?:Z|([+-]\d{2}):?(\d{2}))?",
    )
    .expect("valid iso8601 regex")
});

/// Unescape common HTML entities in URLs and text.
pub fn unescape_html(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&#x2F;", "/")
        .replace("&#xb7;", "\u{00b7}")
        .replace("&#x201c;", "\u{201c}")
        .replace("&#x201d;", "\u{201d}")
        .replace("&nbsp;", " ")
}

/// Strip HTML tags and unescape entities, trimming whitespace.
pub fn clean_html(input: &str) -> Option<String> {
    let stripped = HTML_TAG_RE.replace_all(input, " ");
    let unescaped = unescape_html(&stripped);
    let collapsed: Vec<&str> = unescaped.split_whitespace().collect();
    if collapsed.is_empty() {
        None
    } else {
        Some(collapsed.join(" "))
    }
}

/// Normalize protocol-relative URLs (`//example.com/...`) to `https://...`.
pub fn proto_relative_url(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else {
        trimmed.to_owned()
    }
}

/// Return `Some(String)` if `val` is a non-empty string or integer/number.
pub fn value_as_str(val: Option<&Value>) -> Option<String> {
    match val? {
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(s.clone())
            }
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Return `Some(u64)` if `val` is a non-negative integer or numeric string.
pub fn value_as_u64(val: Option<&Value>) -> Option<u64> {
    match val? {
        Value::Number(n) => n.as_u64().or_else(|| {
            n.as_f64()
                .filter(|f| f.is_finite() && *f >= 0.0)
                .map(|f| f as u64)
        }),
        Value::String(s) => s.trim().parse::<u64>().ok(),
        _ => None,
    }
}

/// Return `Some(i64)` if `val` is an integer or numeric string.
pub fn value_as_i64(val: Option<&Value>) -> Option<i64> {
    match val? {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_f64().filter(|f| f.is_finite()).map(|f| f as i64)),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

/// Return `Some(f64)` if `val` is a finite number or numeric string, optionally divided by `scale`.
pub fn value_as_f64(val: Option<&Value>, scale: f64) -> Option<f64> {
    let raw = match val? {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.trim().parse::<f64>().ok()?,
        _ => return None,
    };
    if raw.is_finite() && scale != 0.0 {
        Some(raw / scale)
    } else {
        None
    }
}

/// Return `Some(u32)` if `val` fits in `u32`.
pub fn value_as_u32(val: Option<&Value>) -> Option<u32> {
    value_as_u64(val).and_then(|v| u32::try_from(v).ok())
}

/// Truncate a string to at most `max_chars` characters, appending `...` if truncated.
pub fn truncate_string(s: &str, max_chars: usize) -> String {
    if max_chars <= 3 {
        return s.chars().take(max_chars).collect();
    }
    let count = s.chars().count();
    if count <= max_chars {
        s.to_owned()
    } else {
        let mut out: String = s.chars().take(max_chars - 3).collect();
        out.push_str("...");
        out
    }
}

/// Infer file extension from a URL path, defaulting to `default_ext`.
pub fn determine_ext(url: &str, default_ext: &str) -> String {
    let path = Url::parse(url)
        .map(|u| u.path().to_owned())
        .unwrap_or_else(|_| url.split(['?', '#']).next().unwrap_or("").to_owned());
    if let Some((_stem, ext)) = path.rsplit_once('.') {
        let lower = ext.to_ascii_lowercase();
        if (2..=5).contains(&lower.len()) && lower.chars().all(|c| c.is_ascii_alphanumeric()) {
            return lower;
        }
    }
    default_ext.to_owned()
}

/// Map a MIME type string (e.g. `"video/mp4"`) to a file extension.
pub fn mimetype_to_ext(mime: Option<&str>) -> Option<String> {
    let raw = mime?.split(';').next()?.trim().to_ascii_lowercase();
    let ext = match raw.as_str() {
        "video/mp4" | "video/x-m4v" => "mp4",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        "video/x-flv" => "flv",
        "video/ogg" => "ogv",
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/mp4" | "audio/x-m4a" | "audio/aac" => "m4a",
        "audio/ogg" => "ogg",
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/flac" => "flac",
        "image/gif" => "gif",
        "application/x-mpegurl" | "application/vnd.apple.mpegurl" => "m3u8",
        "application/dash+xml" => "mpd",
        "text/vtt" => "vtt",
        "application/x-subrip" | "text/srt" => "srt",
        _ => {
            let sub = raw.split('/').nth(1)?;
            if sub.is_empty() {
                return None;
            }
            return Some(sub.to_owned());
        }
    };
    Some(ext.to_owned())
}

/// Update or add a query parameter on a URL string.
pub fn update_url_query(raw_url: &str, key: &str, val: &str) -> String {
    if let Ok(mut parsed) = Url::parse(raw_url) {
        let pairs: Vec<(String, String)> = parsed
            .query_pairs()
            .filter(|(k, _)| k != key)
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        {
            let mut qp = parsed.query_pairs_mut();
            qp.clear();
            for (k, v) in pairs {
                qp.append_pair(&k, &v);
            }
            qp.append_pair(key, val);
        }
        parsed.into()
    } else {
        let sep = if raw_url.contains('?') { '&' } else { '?' };
        format!("{raw_url}{sep}{key}={val}")
    }
}

/// Parse HTML element attributes into an `IndexMap` with lowercase keys.
pub fn extract_attributes(tag: &str) -> IndexMap<String, String> {
    let mut attrs = IndexMap::new();
    for caps in ATTR_RE.captures_iter(tag) {
        let name = caps[1].to_ascii_lowercase();
        let val = caps
            .get(2)
            .or_else(|| caps.get(3))
            .or_else(|| caps.get(4))
            .map(|m| unescape_html(m.as_str()))
            .unwrap_or_default();
        attrs.insert(name, val);
    }
    attrs
}

/// Search `<meta ...>` tags in HTML for a matching `property` or `name` attribute.
pub fn html_search_meta(html: &str, names: &[&str]) -> Option<String> {
    for mat in META_TAG_RE.find_iter(html) {
        let attrs = extract_attributes(mat.as_str());
        let key = attrs.get("property").or_else(|| attrs.get("name"));
        let content = attrs.get("content");
        if let (Some(k), Some(c)) = (key, content)
            && !c.is_empty()
            && names.iter().any(|n| n.eq_ignore_ascii_case(k))
        {
            return Some(c.clone());
        }
    }
    None
}

/// Extract the `<title>` text from HTML.
pub fn extract_html_title(html: &str) -> Option<String> {
    let caps = TITLE_TAG_RE.captures(html)?;
    let title = unescape_html(caps.get(1)?.as_str()).trim().to_owned();
    if title.is_empty() { None } else { Some(title) }
}

/// Extract a JSON payload from `ctx` (`player_response_json` first, then `webpage`).
pub fn extract_context_json(ctx: &ExtractionContext) -> Result<Value, ExtractorError> {
    let raw = ctx
        .player_response_json
        .as_deref()
        .or(ctx.webpage.as_deref())
        .ok_or_else(|| {
            ExtractorError::extractor("No webpage or JSON payload provided in context", true)
        })?;
    serde_json::from_str::<Value>(raw)
        .map_err(|e| ExtractorError::parse("JSON payload", e.to_string()))
}

/// Extract a JSON object embedded in a `<script id="...">...</script>` tag.
pub fn extract_script_json(html: &str, script_id: &str) -> Option<Value> {
    let escaped = regex::escape(script_id);
    let pattern = format!(r#"(?is)<script\b[^>]*\bid=["']{escaped}["'][^>]*>(.*?)</script>"#);
    let re = Regex::new(&pattern).ok()?;
    let caps = re.captures(html)?;
    let body = caps.get(1)?.as_str().trim();
    serde_json::from_str::<Value>(body).ok()
}

/// Build a fallback `InfoDict` from OpenGraph / Twitter meta tags in HTML.
pub fn extract_og_info(
    html: &str,
    id: &str,
    url: &str,
    ie_key: &str,
    default_title: &str,
) -> Option<InfoDict> {
    let video_url = html_search_meta(
        html,
        &[
            "og:video:secure_url",
            "og:video:url",
            "og:video",
            "twitter:player:stream",
        ],
    )?;
    let title = html_search_meta(html, &["og:title", "twitter:title"])
        .or_else(|| extract_html_title(html))
        .unwrap_or_else(|| default_title.to_owned());
    let description = html_search_meta(html, &["og:description", "twitter:description"]);
    let normalized_url = proto_relative_url(&video_url);
    let ext = determine_ext(&normalized_url, "mp4");
    let protocol = if ext == "m3u8" {
        Some("m3u8_native".to_owned())
    } else {
        Some("https".to_owned())
    };
    let width = html_search_meta(html, &["og:video:width", "twitter:player:width"])
        .and_then(|s| s.parse::<u32>().ok());
    let height = html_search_meta(html, &["og:video:height", "twitter:player:height"])
        .and_then(|s| s.parse::<u32>().ok());

    let mut thumbnails = Vec::new();
    if let Some(thumb) = html_search_meta(html, &["og:image", "twitter:image", "twitter:image:src"])
    {
        thumbnails.push(Thumbnail {
            url: proto_relative_url(&thumb),
            ..Default::default()
        });
    }

    Some(InfoDict {
        id: id.to_owned(),
        title,
        url: Some(normalized_url.clone()),
        webpage_url: Some(url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        description,
        ext: Some(ext.clone()),
        formats: vec![Format {
            format_id: "og".to_owned(),
            url: normalized_url,
            ext,
            width,
            height,
            protocol,
            ..Default::default()
        }],
        thumbnails,
        ..Default::default()
    })
}

/// Convert a Unix timestamp (seconds) into `YYYYMMDD` UTC upload date string.
pub fn timestamp_to_upload_date(ts: i64) -> Option<String> {
    if ts < 0 {
        return None;
    }
    let days = ts.div_euclid(86_400) + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    Some(format!("{year:04}{m:02}{d:02}"))
}

/// Parse an ISO-8601 timestamp string (e.g. `"2024-09-21T16:23:25Z"`) into Unix seconds.
pub fn parse_iso8601_timestamp(input: &str) -> Option<i64> {
    let caps = ISO8601_RE.captures(input.trim())?;
    let year: i64 = caps[1].parse().ok()?;
    let month: i64 = caps[2].parse().ok()?;
    let day: i64 = caps[3].parse().ok()?;
    let hour: i64 = caps[4].parse().ok()?;
    let minute: i64 = caps[5].parse().ok()?;
    let second: i64 = caps[6].parse().ok()?;

    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Days from civil (Howard Hinnant).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m_adj = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * m_adj + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;

    let mut ts = days * 86_400 + hour * 3_600 + minute * 60 + second;
    if let (Some(tz_h), Some(tz_m)) = (caps.get(7), caps.get(8)) {
        let off_h: i64 = tz_h.as_str().parse().ok()?;
        let off_m: i64 = tz_m.as_str().parse().ok()?;
        let sign = if off_h < 0 { -1 } else { 1 };
        let offset = off_h * 3_600 + sign * off_m * 60;
        ts -= offset;
    }
    Some(ts)
}

/// Populate `extra` with `_type: "playlist"` and `entries` for playlist `InfoDict`s.
pub fn make_playlist_info(
    id: impl Into<String>,
    title: impl Into<String>,
    webpage_url: Option<String>,
    ie_key: &str,
    entries: Vec<Value>,
) -> InfoDict {
    let mut extra = IndexMap::new();
    extra.insert("_type".to_owned(), Value::String("playlist".to_owned()));
    extra.insert("entries".to_owned(), Value::Array(entries));
    InfoDict {
        id: id.into(),
        title: title.into(),
        webpage_url,
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        extra,
        ..Default::default()
    }
}
