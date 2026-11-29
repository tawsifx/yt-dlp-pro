//! Shared parsing and normalization helpers for `ytdlp-ext-tier1-broadcast`.

use std::sync::OnceLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractorError, Format, Subtitle};

/// Parse a JSON string with contextual error reporting.
pub fn parse_json_value(input: &str, context: &str) -> Result<Value, ExtractorError> {
    serde_json::from_str(input).map_err(|e| ExtractorError::parse(context, e.to_string()))
}

/// Extract a non-empty string field from a JSON object.
pub fn json_str<'a>(val: &'a Value, key: &str) -> Option<&'a str> {
    val.get(key)?.as_str().filter(|s| !s.is_empty())
}

/// Extract an `i64` from a JSON number or numeric string.
pub fn json_i64(val: &Value, key: &str) -> Option<i64> {
    let field = val.get(key)?;
    field
        .as_i64()
        .or_else(|| field.as_f64().map(|n| n as i64))
        .or_else(|| field.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
}

/// Extract a `u64` from a JSON number or numeric string.
pub fn json_u64(val: &Value, key: &str) -> Option<u64> {
    let field = val.get(key)?;
    field
        .as_u64()
        .or_else(|| field.as_i64().and_then(|n| u64::try_from(n).ok()))
        .or_else(|| field.as_f64().filter(|&n| n >= 0.0).map(|n| n as u64))
        .or_else(|| field.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
}

/// Extract an `f64` from a JSON number or numeric string.
pub fn json_f64(val: &Value, key: &str) -> Option<f64> {
    let field = val.get(key)?;
    field
        .as_f64()
        .or_else(|| field.as_str().and_then(|s| s.trim().parse::<f64>().ok()))
}

/// Extract a `bool` from a JSON boolean.
pub fn json_bool(val: &Value, key: &str) -> Option<bool> {
    val.get(key)?.as_bool()
}

/// Construct a [`Format`] with required fields and sensible defaults.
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

/// Extract the lowercase file extension from a URL or path (up to 8 chars).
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

/// Map a MIME type string to a file extension.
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
        "video/webm" | "audio/webm" => "webm".to_owned(),
        "audio/mpeg" => "mp3".to_owned(),
        "application/x-mpegurl" | "application/vnd.apple.mpegurl" => "m3u8".to_owned(),
        "application/dash+xml" => "mpd".to_owned(),
        "text/vtt" => "vtt".to_owned(),
        "application/ttml+xml" => "ttml".to_owned(),
        other => other
            .split('/')
            .nth(1)
            .unwrap_or("mp4")
            .trim_start_matches("x-")
            .to_owned(),
    }
}

/// Extract a balanced JSON object or array immediately following `marker_re`.
pub fn extract_json_after_marker<'a>(text: &'a str, marker_re: &Regex) -> Option<&'a str> {
    let m = marker_re.find(text)?;
    let rest = text[m.end()..].trim_start();
    let first = rest.as_bytes().first().copied()?;
    let (open, close) = match first {
        b'{' => (b'{', b'}'),
        b'[' => (b'[', b']'),
        _ => return None,
    };

    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    for (i, &b) in rest.as_bytes().iter().enumerate() {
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

/// Extract `<script id="__NEXT_DATA__" type="application/json">...</script>` JSON.
pub fn extract_nextjs_data(html: &str) -> Option<Value> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r#"(?is)<script[^>]+id=["']__NEXT_DATA__["'][^>]*>(?P<json>.*?)</script>"#)
            .expect("valid __NEXT_DATA__ regex")
    });
    let caps = re.captures(html)?;
    let json_text = caps.name("json")?.as_str().trim();
    serde_json::from_str(json_text).ok()
}

/// Extract an HTML `<meta property="..." content="...">` or `<meta name="..." content="...">` value.
pub fn extract_html_meta(html: &str, name: &str) -> Option<String> {
    let escaped = regex::escape(name);
    let pat1 = format!(
        r#"(?is)<meta[^>]+(?:property|name)=["']{escaped}["'][^>]+content=["'](?P<val>[^"']*)["']"#
    );
    if let Ok(re) = Regex::new(&pat1)
        && let Some(caps) = re.captures(html)
        && let Some(m) = caps.name("val")
    {
        return Some(html_unescape(m.as_str()));
    }
    let pat2 = format!(
        r#"(?is)<meta[^>]+content=["'](?P<val>[^"']*)["'][^>]+(?:property|name)=["']{escaped}["']"#
    );
    if let Ok(re) = Regex::new(&pat2)
        && let Some(caps) = re.captures(html)
        && let Some(m) = caps.name("val")
    {
        return Some(html_unescape(m.as_str()));
    }
    None
}

/// Extract `<title>...</title>` text from HTML.
pub fn extract_html_title(html: &str) -> Option<String> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?is)<title[^>]*>(?P<title>.*?)</title>").expect("valid title regex")
    });
    let raw = re.captures(html)?.name("title")?.as_str();
    let cleaned = html_unescape(raw).trim().to_owned();
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

/// Minimal HTML entity unescape for attributes and text snippets.
pub fn html_unescape(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

/// Parse a duration string like `"01:42:40"` or `"42:10"` or `"123"` into seconds.
pub fn parse_duration_str(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(secs) = trimmed.parse::<f64>() {
        return Some(secs);
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    match parts.len() {
        2 => {
            let m = parts[0].parse::<f64>().ok()?;
            let s = parts[1].parse::<f64>().ok()?;
            Some(m * 60.0 + s)
        }
        3 => {
            let h = parts[0].parse::<f64>().ok()?;
            let m = parts[1].parse::<f64>().ok()?;
            let s = parts[2].parse::<f64>().ok()?;
            Some(h * 3600.0 + m * 60.0 + s)
        }
        _ => None,
    }
}

/// Parse an ISO-8601 date/datetime string (e.g. `"2024-04-24T04:20:00Z"`) into Unix epoch seconds.
pub fn parse_iso8601(s: &str) -> Option<i64> {
    let trimmed = s.trim();
    if trimmed.len() < 10 {
        return None;
    }
    let date_part = &trimmed[..10];
    let mut d_parts = date_part.split('-');
    let year = d_parts.next()?.parse::<i64>().ok()?;
    let month = d_parts.next()?.parse::<i64>().ok()?;
    let day = d_parts.next()?.parse::<i64>().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let (hour, min, sec) = if trimmed.len() >= 19
        && (trimmed.as_bytes()[10] == b'T' || trimmed.as_bytes()[10] == b' ')
    {
        let t = &trimmed[11..19];
        let mut t_parts = t.split(':');
        let h = t_parts.next()?.parse::<i64>().ok()?;
        let m = t_parts.next()?.parse::<i64>().ok()?;
        let sc = t_parts.next()?.parse::<i64>().ok()?;
        (h, m, sc)
    } else {
        (0, 0, 0)
    };

    // Howard Hinnant's civil-from-days inverse for UTC epoch seconds.
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = month;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;

    let mut ts = days * 86_400 + hour * 3_600 + min * 60 + sec;

    // Handle trailing timezone offset (+HH:MM / -HH:MM / +HHMM / -HHMM).
    if trimmed.len() > 19 {
        let rest = &trimmed[19..];
        if let Some(pos) = rest.find(['+', '-']) {
            let sign = if rest.as_bytes()[pos] == b'+' { 1 } else { -1 };
            let off = rest[pos + 1..].replace(':', "");
            if off.len() >= 4
                && let (Ok(oh), Ok(om)) = (off[..2].parse::<i64>(), off[2..4].parse::<i64>())
            {
                ts -= sign * (oh * 3_600 + om * 60);
            }
        }
    }

    Some(ts)
}

/// Merge a subtitle entry into `target` under `lang`, avoiding duplicate URLs.
pub fn push_subtitle(target: &mut IndexMap<String, Vec<Subtitle>>, lang: &str, sub: Subtitle) {
    let list = target.entry(lang.to_owned()).or_default();
    if let Some(ref u) = sub.url
        && list
            .iter()
            .any(|existing| existing.url.as_deref() == Some(u.as_str()))
    {
        return;
    }
    list.push(sub);
}

/// Extract a query parameter value from a URL using `url::Url`.
pub fn query_param(raw_url: &str, key: &str) -> Option<String> {
    let parsed = url::Url::parse(raw_url).ok()?;
    parsed
        .query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}
