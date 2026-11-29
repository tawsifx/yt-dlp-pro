//! Shared parsing utilities for social media extractors.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use url::Url;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict};

static META_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?is)<meta\b[^>]*>"#).expect("valid meta tag regex"));
static ATTR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)\b([a-zA-Z_:.-]+)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+))"#)
        .expect("valid attribute regex")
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
        Value::String(s) if !s.is_empty() => Some(s.clone()),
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
    if let Some(ext) = path.rsplit('.').next() {
        let lower = ext.to_ascii_lowercase();
        if (2..=5).contains(&lower.len()) && lower.chars().all(|c| c.is_ascii_alphanumeric()) {
            return lower;
        }
    }
    default_ext.to_owned()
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

/// Percent-decode a URL component (lossy UTF-8).
pub fn url_decode(s: &str) -> String {
    url::form_urlencoded::parse(s.as_bytes())
        .map(|(k, v)| {
            if v.is_empty() {
                k.into_owned()
            } else {
                format!("{k}={v}")
            }
        })
        .collect::<Vec<_>>()
        .join("&")
}

/// Search `<meta ...>` tags in HTML for a matching `property` or `name` attribute.
pub fn html_search_meta(html: &str, names: &[&str]) -> Option<String> {
    for mat in META_TAG_RE.find_iter(html) {
        let tag = mat.as_str();
        let mut key: Option<String> = None;
        let mut content: Option<String> = None;
        for caps in ATTR_RE.captures_iter(tag) {
            let attr_name = caps[1].to_ascii_lowercase();
            let attr_val = caps
                .get(2)
                .or_else(|| caps.get(3))
                .or_else(|| caps.get(4))
                .map(|m| m.as_str())
                .unwrap_or("");
            if attr_name == "property" || attr_name == "name" {
                key = Some(attr_val.to_ascii_lowercase());
            } else if attr_name == "content" {
                content = Some(unescape_html(attr_val));
            }
        }
        if let (Some(k), Some(c)) = (key, content)
            && !c.is_empty()
            && names.iter().any(|n| n.eq_ignore_ascii_case(&k))
        {
            return Some(c);
        }
    }
    None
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
        .unwrap_or_else(|| default_title.to_owned());
    let description = html_search_meta(html, &["og:description", "twitter:description"]);
    let ext = determine_ext(&video_url, "mp4");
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
        thumbnails.push(ytdlp_extractors::Thumbnail {
            url: proto_relative_url(&thumb),
            ..Default::default()
        });
    }

    Some(InfoDict {
        id: id.to_owned(),
        title,
        url: Some(proto_relative_url(&video_url)),
        webpage_url: Some(url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        description,
        ext: Some(ext.clone()),
        formats: vec![Format {
            format_id: "og".to_owned(),
            url: proto_relative_url(&video_url),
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
    // Civil-from-days algorithm (Howard Hinnant), avoiding extra chrono dependency.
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
