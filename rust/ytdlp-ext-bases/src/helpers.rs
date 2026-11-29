//! Shared parsing, URL, JSON, XML, and metadata helpers for `ytdlp-ext-bases`.

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use url::Url;
use ytdlp_extractors::{ExtractionContext, ExtractorError, InfoDict, Subtitle};

/// Return the primary payload string from an [`ExtractionContext`], preferring
/// `player_response_json` and falling back to `webpage`.
pub fn context_payload(ctx: &ExtractionContext) -> Result<&str, ExtractorError> {
    ctx.player_response_json
        .as_deref()
        .or(ctx.webpage.as_deref())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| {
            ExtractorError::MissingField(
                "ExtractionContext requires webpage or player_response_json".to_owned(),
            )
        })
}

/// Parse a JSON value from an [`ExtractionContext`], stripping JSONP wrapper if present.
pub fn parse_context_json(ctx: &ExtractionContext, context: &str) -> Result<Value, ExtractorError> {
    let raw = context_payload(ctx)?;
    let stripped = strip_jsonp(raw);
    serde_json::from_str(stripped).map_err(|e| ExtractorError::parse(context, e.to_string()))
}

/// Strip a JSONP callback wrapper like `callback({...});` if present.
pub fn strip_jsonp(s: &str) -> &str {
    let trimmed = s.trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return trimmed;
    }
    if let Some(open) = trimmed.find('(') {
        let after_open = &trimmed[open + 1..];
        let without_semi = after_open.trim_end().trim_end_matches(';').trim_end();
        if let Some(inner) = without_semi.strip_suffix(')') {
            let inner_trimmed = inner.trim();
            if inner_trimmed.starts_with('{') || inner_trimmed.starts_with('[') {
                return inner_trimmed;
            }
        }
    }
    trimmed
}

/// Extract a non-empty trimmed string from a JSON `Value`.
pub fn json_str(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_owned())
            }
        }
        _ => None,
    }
}

/// Extract an `i64` from a JSON number or numeric string.
pub fn json_i64(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse::<i64>().ok(),
        _ => None,
    }
}

/// Extract a `u64` from a JSON number or numeric string.
pub fn json_u64(v: &Value) -> Option<u64> {
    match v {
        Value::Number(n) => n.as_u64().or_else(|| {
            n.as_f64()
                .and_then(|f| if f >= 0.0 { Some(f as u64) } else { None })
        }),
        Value::String(s) => s.trim().parse::<u64>().ok(),
        _ => None,
    }
}

/// Extract a `u32` from a JSON number or numeric string.
pub fn json_u32(v: &Value) -> Option<u32> {
    json_u64(v).and_then(|n| u32::try_from(n).ok())
}

/// Extract an `f64` from a JSON number or numeric string.
pub fn json_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
}

/// Extract an `f64` scaled down by `scale` (e.g. milliseconds -> seconds with `1000.0`).
pub fn json_f64_scaled(v: &Value, scale: f64) -> Option<f64> {
    json_f64(v).map(|n| n / scale)
}

/// Validate and normalize a URL string (accepting `http://`, `https://`, or `//`).
pub fn url_or_none(s: Option<&str>) -> Option<String> {
    let trimmed = s?.trim();
    if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("//")
    {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

/// Prefix protocol-relative URLs (`//...`) with `scheme` (e.g. `"https:"`).
pub fn proto_relative_url(url: &str, scheme: &str) -> String {
    let trimmed = url.trim();
    if trimmed.starts_with("//") {
        format!("{scheme}{trimmed}")
    } else {
        trimmed.to_owned()
    }
}

/// Determine file extension from a URL path, defaulting to `"mp4"` if unknown.
pub fn determine_ext(raw_url: &str) -> String {
    let path = raw_url
        .split(['?', '#'])
        .next()
        .unwrap_or(raw_url)
        .trim_end_matches('/');
    if let Some(last_seg) = path.rsplit('/').next()
        && let Some((_, ext)) = last_seg.rsplit_once('.')
    {
        let lower = ext.to_ascii_lowercase();
        if !lower.is_empty() && lower.len() <= 5 && lower.chars().all(|c| c.is_ascii_alphanumeric())
        {
            return lower;
        }
    }
    "mp4".to_owned()
}

/// Map common media and subtitle MIME types to file extensions.
pub fn mimetype2ext(mime: Option<&str>) -> Option<String> {
    let m = mime?.split(';').next()?.trim().to_ascii_lowercase();
    let ext = match m.as_str() {
        "video/mp4" | "audio/mp4" => "mp4",
        "video/webm" | "audio/webm" => "webm",
        "video/x-flv" => "flv",
        "video/quicktime" => "mov",
        "video/3gpp" => "3gp",
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/aac" | "audio/x-aac" => "aac",
        "audio/ogg" | "application/ogg" => "ogg",
        "application/x-mpegurl" | "application/vnd.apple.mpegurl" | "audio/mpegurl" => "m3u8",
        "application/dash+xml" => "mpd",
        "application/f4m+xml" => "f4m",
        "application/smil+xml" => "smil",
        "text/vtt" => "vtt",
        "application/ttml+xml" | "text/ttml" => "ttml",
        "application/x-subrip" | "text/srt" => "srt",
        "text/plain" | "application/x-scc" => "scc",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        _ => return None,
    };
    Some(ext.to_owned())
}

/// Strip HTML tags and decode common HTML entities.
pub fn clean_html(input: &str) -> String {
    let tag_re = Regex::new(r"<[^>]+>").expect("valid tag regex");
    let stripped = tag_re.replace_all(input, "");
    unescape_html(&stripped).trim().to_owned()
}

/// Decode common HTML character entities.
pub fn unescape_html(input: &str) -> String {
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

/// Parse an ISO-8601 date/time string (e.g. `"2025-07-31T07:00:00Z"` or `"2017-09-09T00:00:00+00:00"`)
/// into a Unix timestamp in seconds.
pub fn parse_iso8601(s: &str) -> Option<i64> {
    let re = Regex::new(
        r"^(\d{4})-(\d{2})-(\d{2})(?:[T ](\d{2}):(\d{2}):(\d{2})(?:\.\d+)?(?:Z|([+-])(\d{2}):?(\d{2}))?)?",
    )
    .ok()?;
    let caps = re.captures(s.trim())?;
    let year: i64 = caps[1].parse().ok()?;
    let month: i64 = caps[2].parse().ok()?;
    let day: i64 = caps[3].parse().ok()?;
    let hour: i64 = caps
        .get(4)
        .and_then(|m| m.as_str().parse().ok())
        .unwrap_or(0);
    let min: i64 = caps
        .get(5)
        .and_then(|m| m.as_str().parse().ok())
        .unwrap_or(0);
    let sec: i64 = caps
        .get(6)
        .and_then(|m| m.as_str().parse().ok())
        .unwrap_or(0);

    let days = days_from_civil(year, month, day)?;
    let mut ts = days * 86_400 + hour * 3_600 + min * 60 + sec;

    if let (Some(sign), Some(oh), Some(om)) = (caps.get(7), caps.get(8), caps.get(9)) {
        let offset_secs =
            oh.as_str().parse::<i64>().ok()? * 3_600 + om.as_str().parse::<i64>().ok()? * 60;
        if sign.as_str() == "+" {
            ts -= offset_secs;
        } else {
            ts += offset_secs;
        }
    }
    Some(ts)
}

/// Howard Hinnant's civil-from-days inverse: days since 1970-01-01.
fn days_from_civil(year: i64, month: i64, day: i64) -> Option<i64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m_adj = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * m_adj + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// Format a Unix timestamp as `YYYYMMDD` in UTC.
pub fn format_upload_date(ts: i64) -> String {
    let days = ts.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}{m:02}{d:02}")
}

/// Parse a duration string like `"01:23:45"`, `"04:07"`, or `"155.5"` into seconds.
pub fn parse_duration_str(s: &str) -> Option<f64> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(secs) = trimmed.parse::<f64>() {
        return Some(secs);
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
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
            Some(h * 3_600.0 + m * 60.0 + sec)
        }
        _ => None,
    }
}

/// Parse query parameters from a URL into an ordered map.
pub fn parse_query_params(raw_url: &str) -> IndexMap<String, String> {
    let mut map = IndexMap::new();
    if let Ok(parsed) = Url::parse(raw_url) {
        for (k, v) in parsed.query_pairs() {
            map.insert(k.into_owned(), v.into_owned());
        }
    } else if let Some((_, q)) = raw_url.split_once('?') {
        let q = q.split('#').next().unwrap_or(q);
        for (k, v) in url::form_urlencoded::parse(q.as_bytes()) {
            map.insert(k.into_owned(), v.into_owned());
        }
    }
    map
}

/// Merge `src` subtitles into `dst`.
pub fn merge_subtitles(
    dst: &mut IndexMap<String, Vec<Subtitle>>,
    src: IndexMap<String, Vec<Subtitle>>,
) {
    for (lang, tracks) in src {
        dst.entry(lang).or_default().extend(tracks);
    }
}

/// Populate `upload_date` on an [`InfoDict`] from `timestamp` if not already set.
pub fn finalize_info(mut info: InfoDict, ie_key: &str, webpage_url: &str) -> InfoDict {
    info.extractor = Some(ie_key.to_owned());
    info.extractor_key = Some(ie_key.to_owned());
    if info.webpage_url.is_none() {
        info.webpage_url = Some(webpage_url.to_owned());
    }
    if info.upload_date.is_none()
        && let Some(ts) = info.timestamp
    {
        info.upload_date = Some(format_upload_date(ts));
    }
    if info.ext.is_none() {
        info.ext = info.formats.first().map(|f| f.ext.clone());
    }
    info
}
