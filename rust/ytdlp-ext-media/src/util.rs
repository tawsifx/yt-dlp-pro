//! Shared parsing and normalization helpers for `ytdlp-ext-media`.

use regex::Regex;
use serde_json::Value;
use std::sync::OnceLock;
use ytdlp_extractors::{ExtractorError, Format};

/// Common media file extensions recognized by `ArchiveOrgIE` and media parsers.
pub const KNOWN_MEDIA_EXTENSIONS: &[&str] = &[
    "mp4", "m4v", "m4a", "mp3", "ogg", "ogv", "oga", "webm", "flv", "avi", "mkv", "mov", "wmv",
    "mpg", "mpeg", "flac", "wav", "opus", "aac", "ts", "m3u8", "mpd", "3gp", "vob",
];

/// Map a MIME type (e.g. `"video/mp4"`, `"audio/mp4"`) to a file extension.
pub fn mimetype_to_ext(mime: Option<&str>) -> String {
    let Some(mime) = mime else {
        return "mp4".to_owned();
    };
    let base = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match base.as_str() {
        "video/mp4" | "video/x-m4v" => "mp4".to_owned(),
        "audio/mp4" => "m4a".to_owned(),
        "video/webm" => "webm".to_owned(),
        "audio/webm" => "webm".to_owned(),
        "video/x-flv" => "flv".to_owned(),
        "audio/mpeg" => "mp3".to_owned(),
        "audio/ogg" | "application/ogg" => "ogg".to_owned(),
        "video/ogg" => "ogv".to_owned(),
        "audio/flac" | "audio/x-flac" => "flac".to_owned(),
        "application/x-mpegurl" | "application/vnd.apple.mpegurl" => "m3u8".to_owned(),
        "application/dash+xml" => "mpd".to_owned(),
        other => other
            .split('/')
            .nth(1)
            .unwrap_or("mp4")
            .trim_start_matches("x-")
            .to_owned(),
    }
}

/// Extract the file extension from a filename or URL path.
pub fn determine_ext(name_or_url: &str) -> Option<String> {
    let path = name_or_url.split(['?', '#']).next().unwrap_or(name_or_url);
    let file = path.rsplit('/').next().unwrap_or(path);
    let (_, ext) = file.rsplit_once('.')?;
    let ext_lower = ext.to_ascii_lowercase();
    if ext_lower.is_empty() || ext_lower.len() > 8 {
        None
    } else {
        Some(ext_lower)
    }
}

/// Extract a balanced JSON object or array assigned to a JS pattern (e.g. `window.__INITIAL_STATE__ = `).
pub fn extract_json_after_marker<'a>(text: &'a str, marker_re: &Regex) -> Option<&'a str> {
    let m = marker_re.find(text)?;
    let rest = text[m.end()..].trim_start();
    let first = rest.as_bytes().first().copied()?;
    let (open, close) = match first {
        b'{' => (b'{', b'}'),
        b'[' => (b'[', b']'),
        _ => return None,
    };

    let bytes = rest.as_bytes();
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    for (i, &b) in bytes.iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            c if c == open => depth += 1,
            c if c == close => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(&rest[..=i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Parse a JSON string with a contextual `ExtractorError::Parse` on failure.
pub fn parse_json_value(json_str: &str, context: &str) -> Result<Value, ExtractorError> {
    serde_json::from_str(json_str).map_err(|e| ExtractorError::parse(context, e.to_string()))
}

/// Extract `<meta property="og:<name>" content="...">` or `<meta name="<name>" content="...">`.
pub fn extract_html_meta(html: &str, name: &str) -> Option<String> {
    let pattern = format!(
        r#"(?is)<meta\b[^>]*\b(?:property|name)=["'](?:og:)?{}["'][^>]*\bcontent=["']([^"']*)["']"#,
        regex::escape(name)
    );
    if let Ok(re) = Regex::new(&pattern)
        && let Some(caps) = re.captures(html)
    {
        return Some(html_unescape(caps.get(1)?.as_str().trim()));
    }
    let rev_pattern = format!(
        r#"(?is)<meta\b[^>]*\bcontent=["']([^"']*)["'][^>]*\b(?:property|name)=["'](?:og:)?{}["']"#,
        regex::escape(name)
    );
    if let Ok(re) = Regex::new(&rev_pattern)
        && let Some(caps) = re.captures(html)
    {
        return Some(html_unescape(caps.get(1)?.as_str().trim()));
    }
    None
}

/// Strip simple HTML tags and decode common HTML entities.
pub fn clean_html(raw: &str) -> String {
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let tag_re = TAG_RE.get_or_init(|| Regex::new(r"<[^>]+>").expect("valid tag regex"));
    let stripped = tag_re.replace_all(raw, "");
    html_unescape(stripped.trim())
}

/// Decode common HTML character entities.
pub fn html_unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
}

/// Parse a duration string like `"120"`, `"2:05"`, or `"1:02:03.5"` into seconds.
pub fn parse_duration(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(secs) = trimmed.parse::<f64>() {
        return Some(secs);
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    match parts.as_slice() {
        [m, s] => {
            let mins: f64 = m.parse().ok()?;
            let secs: f64 = s.parse().ok()?;
            Some(mins * 60.0 + secs)
        }
        [h, m, s] => {
            let hrs: f64 = h.parse().ok()?;
            let mins: f64 = m.parse().ok()?;
            let secs: f64 = s.parse().ok()?;
            Some(hrs * 3600.0 + mins * 60.0 + secs)
        }
        _ => None,
    }
}

/// Parse resolution strings such as `"1920x1080"` or `"1080p"` into `(width, height)`.
pub fn parse_resolution(raw: &str) -> (Option<u32>, Option<u32>) {
    static WH_RE: OnceLock<Regex> = OnceLock::new();
    static P_RE: OnceLock<Regex> = OnceLock::new();
    let wh_re = WH_RE.get_or_init(|| Regex::new(r"(\d+)\s*[xX]\s*(\d+)").expect("valid wh regex"));
    if let Some(caps) = wh_re.captures(raw) {
        let w = caps.get(1).and_then(|m| m.as_str().parse().ok());
        let h = caps.get(2).and_then(|m| m.as_str().parse().ok());
        return (w, h);
    }
    let p_re = P_RE.get_or_init(|| Regex::new(r"(\d{3,4})[pP]").expect("valid p regex"));
    if let Some(caps) = p_re.captures(raw) {
        let h = caps.get(1).and_then(|m| m.as_str().parse().ok());
        return (None, h);
    }
    (None, None)
}

/// Format a Unix timestamp (seconds) into `YYYYMMDD` (UTC, civil-from-days).
pub fn timestamp_to_upload_date(ts: i64) -> Option<String> {
    if ts < 0 {
        return None;
    }
    let days = ts.div_euclid(86_400) + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + i64::from(m <= 2);
    Some(format!("{year:04}{m:02}{d:02}"))
}

/// Build a `Format` with default fields and required `format_id`, `url`, `ext`.
pub fn make_format(
    format_id: impl Into<String>,
    url: impl Into<String>,
    ext: impl Into<String>,
) -> Format {
    Format {
        format_id: format_id.into(),
        url: url.into(),
        ext: ext.into(),
        ..Format::default()
    }
}

/// Helper to read a non-empty string at a JSON pointer or key.
pub fn json_str<'a>(val: &'a Value, key: &str) -> Option<&'a str> {
    val.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

/// Helper to read an integer or numeric string as `u64`.
pub fn json_u64(val: &Value, key: &str) -> Option<u64> {
    let v = val.get(key)?;
    v.as_u64()
        .or_else(|| v.as_i64().and_then(|n| u64::try_from(n).ok()))
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

/// Helper to read an integer or numeric string as `i64`.
pub fn json_i64(val: &Value, key: &str) -> Option<i64> {
    let v = val.get(key)?;
    v.as_i64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}

/// Helper to read a float or numeric string as `f64`.
pub fn json_f64(val: &Value, key: &str) -> Option<f64> {
    let v = val.get(key)?;
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
}
