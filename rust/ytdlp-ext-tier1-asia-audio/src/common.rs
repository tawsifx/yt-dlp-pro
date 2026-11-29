//! Shared parsing, JSON traversal, timestamp, and HTML helpers for `ytdlp-ext-tier1-asia-audio`.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use url::Url;
use ytdlp_extractors::{ExtractionContext, ExtractorError, InfoDict, Subtitle, Thumbnail};

static HTML_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<[^>]+>").expect("valid HTML tag regex"));

static NEXT_DATA_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)<script[^>]+id=["']__NEXT_DATA__["'][^>]*>(.*?)</script>"#)
        .expect("valid __NEXT_DATA__ regex")
});

/// Parse JSON from `ExtractionContext::player_response_json` or `ExtractionContext::webpage`.
pub(crate) fn require_json_from_ctx<'a>(
    ctx: &'a ExtractionContext,
    context: &str,
) -> Result<&'a str, ExtractorError> {
    ctx.player_response_json
        .as_deref()
        .or(ctx.webpage.as_deref())
        .ok_or_else(|| {
            ExtractorError::MissingField(format!(
                "{context}: expected player_response_json or webpage in ExtractionContext"
            ))
        })
}

/// Require webpage HTML from `ExtractionContext::webpage`.
pub(crate) fn require_webpage<'a>(
    ctx: &'a ExtractionContext,
    context: &str,
) -> Result<&'a str, ExtractorError> {
    ctx.webpage.as_deref().ok_or_else(|| {
        ExtractorError::MissingField(format!("{context}: expected webpage in ExtractionContext"))
    })
}

/// Parse a JSON string into `serde_json::Value` with contextual error reporting.
pub(crate) fn parse_json_value(raw: &str, context: &str) -> Result<Value, ExtractorError> {
    serde_json::from_str(raw).map_err(|e| ExtractorError::parse(context, e.to_string()))
}

/// Extract and parse `<script id="__NEXT_DATA__">...</script>` from HTML.
pub(crate) fn extract_next_data(html: &str, context: &str) -> Result<Value, ExtractorError> {
    let caps = NEXT_DATA_RE
        .captures(html)
        .ok_or_else(|| ExtractorError::MissingField(format!("{context}: __NEXT_DATA__")))?;
    let raw = caps.get(1).map(|m| m.as_str()).unwrap_or("");
    parse_json_value(raw, context)
}

/// Traverse a nested JSON object by key path, returning `None` if any step is missing.
pub(crate) fn dig<'a>(val: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut cur = val;
    for &key in path {
        cur = cur.get(key)?;
    }
    Some(cur)
}

/// Extract a non-empty string at `path`.
pub(crate) fn dig_str<'a>(val: &'a Value, path: &[&str]) -> Option<&'a str> {
    dig(val, path)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

/// Extract a string or integer converted to `String` at `path`.
pub(crate) fn dig_id(val: &Value, path: &[&str]) -> Option<String> {
    let v = dig(val, path)?;
    if let Some(s) = v.as_str() {
        (!s.is_empty()).then(|| s.to_owned())
    } else if let Some(n) = v.as_i64() {
        Some(n.to_string())
    } else {
        v.as_u64().map(|n| n.to_string())
    }
}

/// Extract an integer (`i64`) from a JSON number or numeric string.
pub(crate) fn dig_i64(val: &Value, path: &[&str]) -> Option<i64> {
    let v = dig(val, path)?;
    v.as_i64()
        .or_else(|| v.as_u64().and_then(|u| i64::try_from(u).ok()))
        .or_else(|| v.as_f64().map(|f| f as i64))
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
}

/// Extract an unsigned integer (`u64`) from a JSON number or numeric string.
pub(crate) fn dig_u64(val: &Value, path: &[&str]) -> Option<u64> {
    let v = dig(val, path)?;
    v.as_u64()
        .or_else(|| v.as_i64().and_then(|i| u64::try_from(i).ok()))
        .or_else(|| v.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
}

/// Extract a `u32` from a JSON number or numeric string.
pub(crate) fn dig_u32(val: &Value, path: &[&str]) -> Option<u32> {
    dig_u64(val, path).and_then(|u| u32::try_from(u).ok())
}

/// Extract an `f64` from a JSON number or numeric string.
pub(crate) fn dig_f64(val: &Value, path: &[&str]) -> Option<f64> {
    let v = dig(val, path)?;
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
}

/// Extract a `bool` at `path`.
pub(crate) fn dig_bool(val: &Value, path: &[&str]) -> Option<bool> {
    dig(val, path).and_then(Value::as_bool)
}

/// Validate that a string is an HTTP(S) or protocol-relative URL and normalize `//` -> `https://`.
pub(crate) fn clean_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        Some(trimmed.to_owned())
    } else if trimmed.starts_with("//") {
        Some(format!("https:{trimmed}"))
    } else {
        None
    }
}

/// Extract a clean URL at `path`.
pub(crate) fn dig_url(val: &Value, path: &[&str]) -> Option<String> {
    dig_str(val, path).and_then(clean_url)
}

/// Determine lowercase file extension from a URL path, if present.
pub(crate) fn url_ext(raw_url: &str) -> Option<String> {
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

/// Unescape common HTML entities.
pub(crate) fn unescape_html(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
}

/// Strip HTML tags and unescape entities, returning `None` if empty after trimming.
pub(crate) fn clean_html(input: &str) -> Option<String> {
    let stripped = HTML_TAG_RE.replace_all(input, "");
    let unescaped = unescape_html(&stripped);
    let trimmed = unescaped.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// Parse `HH:MM:SS` or `MM:SS` or numeric seconds into `f64`.
pub(crate) fn parse_duration(raw: &str) -> Option<f64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(secs) = s.parse::<f64>() {
        return Some(secs);
    }
    let parts: Vec<&str> = s.split(':').collect();
    match parts.len() {
        2 => {
            let m: f64 = parts[0].parse().ok()?;
            let sec: f64 = parts[1].parse().ok()?;
            Some(m * 60.0 + sec)
        }
        3 => {
            let h: f64 = parts[0].parse().ok()?;
            let m: f64 = parts[1].parse().ok()?;
            let sec: f64 = parts[2].parse().ok()?;
            Some(h * 3600.0 + m * 60.0 + sec)
        }
        _ => None,
    }
}

/// Parse an ISO-8601 date/time string (e.g. `2024-03-22T14:30:00Z`) into `(unix_timestamp, YYYYMMDD)`.
pub(crate) fn parse_iso8601_parts(raw: &str) -> Option<(i64, String)> {
    let s = raw.trim();
    if s.len() < 10 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let year: i64 = s[0..4].parse().ok()?;
    let month: u32 = s[5..7].parse().ok()?;
    let day: u32 = s[8..10].parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let (hour, min, sec) = if s.len() >= 19 && (bytes[10] == b'T' || bytes[10] == b' ') {
        let h: i64 = s[11..13].parse().ok()?;
        let m: i64 = s[14..16].parse().ok()?;
        let sec: i64 = s[17..19].parse().ok()?;
        (h, m, sec)
    } else {
        (0, 0, 0)
    };

    let days = days_from_civil(year, month, day);
    let ts = days * 86_400 + hour * 3_600 + min * 60 + sec;
    let upload_date = format!("{year:04}{month:02}{day:02}");
    Some((ts, upload_date))
}

/// Format a unix timestamp as `YYYYMMDD` in UTC.
pub(crate) fn format_utc_date(ts: i64) -> String {
    let days = ts.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}{m:02}{d:02}")
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m_i = i64::from(m);
    let doy = (153 * (m_i + if m_i > 2 { -3 } else { 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + i64::from(m <= 2);
    (y, m as u32, d as u32)
}

/// Build a simple `Thumbnail` with just a URL.
pub(crate) fn simple_thumbnail(url: impl Into<String>) -> Thumbnail {
    Thumbnail {
        url: url.into(),
        ..Thumbnail::default()
    }
}

/// Build a `Subtitle` entry.
pub(crate) fn make_subtitle(
    url: impl Into<String>,
    ext: impl Into<String>,
    name: Option<String>,
) -> Subtitle {
    Subtitle {
        url: Some(url.into()),
        ext: ext.into(),
        name,
        ..Subtitle::default()
    }
}

/// Set `timestamp` and `upload_date` on an `InfoDict` from an ISO-8601 string.
pub(crate) fn set_iso8601_timestamp(info: &mut InfoDict, raw: Option<&str>) {
    if let Some((ts, date)) = raw.and_then(parse_iso8601_parts) {
        info.timestamp = Some(ts);
        info.upload_date = Some(date);
    }
}

/// Set `timestamp` and `upload_date` on an `InfoDict` from a unix timestamp.
pub(crate) fn set_unix_timestamp(info: &mut InfoDict, ts: Option<i64>) {
    if let Some(t) = ts {
        info.timestamp = Some(t);
        info.upload_date = Some(format_utc_date(t));
    }
}

/// Helper to build a playlist/collection `InfoDict` with entries stored in `extra["entries"]`.
pub(crate) fn build_playlist_info(
    id: String,
    title: String,
    extractor_key: &str,
    webpage_url: &str,
    entries: Vec<InfoDict>,
) -> InfoDict {
    let mut info = InfoDict {
        id,
        title,
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(extractor_key.to_owned()),
        extractor_key: Some(extractor_key.to_owned()),
        ..InfoDict::default()
    };
    info.extra
        .insert("_type".to_owned(), Value::String("playlist".to_owned()));
    info.extra.insert(
        "entries".to_owned(),
        serde_json::to_value(entries).unwrap_or(Value::Array(Vec::new())),
    );
    info
}
