//! Formatting, parsing, HTML cleaning, date/time, and type coercion helpers
//! matching `yt_dlp/utils/_utils.py`.

use std::sync::LazyLock;

use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use regex::Regex;
use serde_json::Value;

// ---------------------------------------------------------------------------
// Type coercion helpers
// ---------------------------------------------------------------------------

/// Coerce a JSON value to `i64` with optional `scale`, `invscale`, and `base`.
///
/// Matches `yt_dlp.utils.int_or_none(v, scale=1, default=None, invscale=1, base=None)`.
pub fn int_or_none(v: Option<&Value>, scale: i64, invscale: i64, base: Option<u32>) -> Option<i64> {
    let v = v?;
    if scale == 0 {
        return None;
    }
    let parsed: i64 = match v {
        Value::Number(n) => {
            if base.is_some() {
                return None;
            }
            if let Some(i) = n.as_i64() {
                i
            } else if let Some(u) = n.as_u64() {
                i64::try_from(u).ok()?
            } else {
                let f = n.as_f64()?;
                if !f.is_finite() {
                    return None;
                }
                f.trunc() as i64
            }
        }
        Value::String(s) => {
            let trimmed = s.trim();
            if let Some(b) = base {
                let without_prefix = if b == 16 {
                    trimmed
                        .strip_prefix("0x")
                        .or_else(|| trimmed.strip_prefix("0X"))
                        .unwrap_or(trimmed)
                } else {
                    trimmed
                };
                i64::from_str_radix(without_prefix, b).ok()?
            } else {
                trimmed.parse::<i64>().ok()?
            }
        }
        Value::Bool(b) => {
            if base.is_some() {
                return None;
            }
            i64::from(*b)
        }
        _ => return None,
    };

    parsed.checked_mul(invscale).map(|x| x.div_euclid(scale))
}

/// Parse a string directly as `i64` with `scale`, `invscale`, and `base`.
pub fn parse_int_or_none(s: &str, scale: i64, invscale: i64, base: Option<u32>) -> Option<i64> {
    int_or_none(Some(&Value::String(s.to_string())), scale, invscale, base)
}

/// Coerce a JSON value to `f64` with optional `scale` and `invscale`.
///
/// Matches `yt_dlp.utils.float_or_none(v, scale=1, invscale=1, default=None)`.
pub fn float_or_none(v: Option<&Value>, scale: f64, invscale: f64) -> Option<f64> {
    let v = v?;
    if scale == 0.0 {
        return None;
    }
    let parsed: f64 = match v {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.trim().parse::<f64>().ok()?,
        Value::Bool(b) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        _ => return None,
    };
    let res = parsed * invscale / scale;
    if res.is_nan() { None } else { Some(res) }
}

/// Coerce a JSON value to `String`, returning `None` for `None` or `Value::Null`.
///
/// Matches `yt_dlp.utils.str_or_none`.
pub fn str_or_none(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(if *b { "True" } else { "False" }.to_string()),
        other => Some(other.to_string()),
    }
}

static URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:(?:https?|rtm(?:pt?[es]?|fp)|ftps?|wss?):)?//").expect("valid static regex")
});

/// Return trimmed URL if it has a supported media/web scheme (or protocol-relative `//`), else `None`.
///
/// Matches `yt_dlp.utils.url_or_none`.
pub fn url_or_none(url: Option<&str>) -> Option<String> {
    let trimmed = url?.trim();
    if trimmed.is_empty() || !URL_RE.is_match(trimmed) {
        return None;
    }
    Some(trimmed.to_string())
}

// ---------------------------------------------------------------------------
// HTML escaping / unescaping / cleaning
// ---------------------------------------------------------------------------

/// Escape `&`, `<`, `>`, `"`, `'` for HTML, matching `yt_dlp.utils.escapeHTML`.
pub fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn lookup_html_entity(name: &str) -> Option<&'static str> {
    match name {
        "amp" | "AMP" => Some("&"),
        "lt" | "LT" => Some("<"),
        "gt" | "GT" => Some(">"),
        "quot" | "QUOT" => Some("\""),
        "apos" => Some("'"),
        "nbsp" => Some("\u{00A0}"),
        "iexcl" => Some("\u{00A1}"),
        "cent" => Some("\u{00A2}"),
        "pound" => Some("\u{00A3}"),
        "curren" => Some("\u{00A4}"),
        "yen" => Some("\u{00A5}"),
        "brvbar" => Some("\u{00A6}"),
        "sect" => Some("\u{00A7}"),
        "uml" => Some("\u{00A8}"),
        "copy" | "COPY" => Some("\u{00A9}"),
        "ordf" => Some("\u{00AA}"),
        "laquo" => Some("\u{00AB}"),
        "not" => Some("\u{00AC}"),
        "shy" => Some("\u{00AD}"),
        "reg" | "REG" => Some("\u{00AE}"),
        "macr" => Some("\u{00AF}"),
        "deg" => Some("\u{00B0}"),
        "plusmn" => Some("\u{00B1}"),
        "sup2" => Some("\u{00B2}"),
        "sup3" => Some("\u{00B3}"),
        "acute" => Some("\u{00B4}"),
        "micro" => Some("\u{00B5}"),
        "para" => Some("\u{00B6}"),
        "middot" => Some("\u{00B7}"),
        "cedil" => Some("\u{00B8}"),
        "sup1" => Some("\u{00B9}"),
        "ordm" => Some("\u{00BA}"),
        "raquo" => Some("\u{00BB}"),
        "frac14" => Some("\u{00BC}"),
        "frac12" => Some("\u{00BD}"),
        "frac34" => Some("\u{00BE}"),
        "iquest" => Some("\u{00BF}"),
        "Agrave" => Some("À"),
        "Aacute" => Some("Á"),
        "Acirc" => Some("Â"),
        "Atilde" => Some("Ã"),
        "Auml" => Some("Ä"),
        "Aring" => Some("Å"),
        "AElig" => Some("Æ"),
        "Ccedil" => Some("Ç"),
        "Egrave" => Some("È"),
        "Eacute" => Some("É"),
        "Ecirc" => Some("Ê"),
        "Euml" => Some("Ë"),
        "Igrave" => Some("Ì"),
        "Iacute" => Some("Í"),
        "Icirc" => Some("Î"),
        "Iuml" => Some("Ï"),
        "ETH" => Some("Ð"),
        "Ntilde" => Some("Ñ"),
        "Ograve" => Some("Ò"),
        "Oacute" => Some("Ó"),
        "Ocirc" => Some("Ô"),
        "Otilde" => Some("Õ"),
        "Ouml" => Some("Ö"),
        "times" => Some("×"),
        "Oslash" => Some("Ø"),
        "Ugrave" => Some("Ù"),
        "Uacute" => Some("Ú"),
        "Ucirc" => Some("Û"),
        "Uuml" => Some("Ü"),
        "Yacute" => Some("Ý"),
        "THORN" => Some("Þ"),
        "szlig" => Some("ß"),
        "agrave" => Some("à"),
        "aacute" => Some("á"),
        "acirc" => Some("â"),
        "atilde" => Some("ã"),
        "auml" => Some("ä"),
        "aring" => Some("å"),
        "aelig" => Some("æ"),
        "ccedil" => Some("ç"),
        "egrave" => Some("è"),
        "eacute" => Some("é"),
        "ecirc" => Some("ê"),
        "euml" => Some("ë"),
        "igrave" => Some("ì"),
        "iacute" => Some("í"),
        "icirc" => Some("î"),
        "iuml" => Some("ï"),
        "eth" => Some("ð"),
        "ntilde" => Some("ñ"),
        "ograve" => Some("ò"),
        "oacute" => Some("ó"),
        "ocirc" => Some("ô"),
        "otilde" => Some("õ"),
        "ouml" => Some("ö"),
        "divide" => Some("÷"),
        "oslash" => Some("ø"),
        "ugrave" => Some("ù"),
        "uacute" => Some("ú"),
        "ucirc" => Some("û"),
        "uuml" => Some("ü"),
        "yacute" => Some("ý"),
        "thorn" => Some("þ"),
        "yuml" => Some("ÿ"),
        "OElig" => Some("Œ"),
        "oelig" => Some("œ"),
        "Scaron" => Some("Š"),
        "scaron" => Some("š"),
        "Yuml" => Some("Ÿ"),
        "fnof" => Some("ƒ"),
        "circ" => Some("ˆ"),
        "tilde" => Some("˜"),
        "ensp" => Some("\u{2002}"),
        "emsp" => Some("\u{2003}"),
        "thinsp" => Some("\u{2009}"),
        "zwnj" => Some("\u{200C}"),
        "zwj" => Some("\u{200D}"),
        "lrm" => Some("\u{200E}"),
        "rlm" => Some("\u{200F}"),
        "ndash" => Some("–"),
        "mdash" => Some("—"),
        "lsquo" => Some("‘"),
        "rsquo" => Some("’"),
        "sbquo" => Some("‚"),
        "ldquo" => Some("“"),
        "rdquo" => Some("”"),
        "bdquo" => Some("„"),
        "dagger" => Some("†"),
        "Dagger" => Some("‡"),
        "bull" => Some("•"),
        "hellip" => Some("…"),
        "permil" => Some("‰"),
        "prime" => Some("′"),
        "Prime" => Some("″"),
        "lsaquo" => Some("‹"),
        "rsaquo" => Some("›"),
        "oline" => Some("‾"),
        "frasl" => Some("⁄"),
        "euro" => Some("€"),
        "trade" => Some("™"),
        "larr" => Some("←"),
        "uarr" => Some("↑"),
        "rarr" => Some("→"),
        "darr" => Some("↓"),
        "harr" => Some("↔"),
        "crarr" => Some("↵"),
        "le" => Some("≤"),
        "ge" => Some("≥"),
        "ne" => Some("≠"),
        "asymp" => Some("≈"),
        "equiv" => Some("≡"),
        "infin" => Some("∞"),
        "minus" => Some("−"),
        "plus" => Some("+"),
        "equals" => Some("="),
        "colon" => Some(":"),
        "semi" => Some(";"),
        "comma" => Some(","),
        "period" => Some("."),
        "excl" => Some("!"),
        "quest" => Some("?"),
        "lpar" => Some("("),
        "rpar" => Some(")"),
        "lsqb" => Some("["),
        "rsqb" => Some("]"),
        "lcub" => Some("{"),
        "rcub" => Some("}"),
        "sol" => Some("/"),
        "bsol" => Some("\\"),
        "num" => Some("#"),
        "dollar" => Some("$"),
        "percnt" => Some("%"),
        "ast" => Some("*"),
        "hat" => Some("^"),
        "lowbar" => Some("_"),
        "grave" => Some("`"),
        "verbar" => Some("|"),
        _ => None,
    }
}

static HTML_ENTITY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"&([^&;]+);").expect("valid static regex"));

/// Unescape HTML4/HTML5 named and numeric entities, matching `yt_dlp.utils.unescapeHTML`.
pub fn unescape_html(s: &str) -> String {
    HTML_ENTITY_RE
        .replace_all(s, |caps: &regex::Captures<'_>| {
            let entity = &caps[1];
            if let Some(decoded) = lookup_html_entity(entity) {
                return decoded.to_string();
            }
            if let Some(num) = entity.strip_prefix('#') {
                let parsed = if let Some(hex) = num.strip_prefix('x') {
                    u32::from_str_radix(hex, 16).ok()
                } else if let Some(hex) = num.strip_prefix('X') {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    num.parse::<u32>().ok()
                };
                if let Some(ch) = parsed.and_then(char::from_u32) {
                    return ch.to_string();
                }
            }
            format!("&{entity};")
        })
        .into_owned()
}

static WHITESPACE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s+").expect("valid static regex"));
static BR_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s?<\s?br\s?/?\s?>\s?").expect("valid static regex"));
static P_SEP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<\s?/\s?p\s?>\s?<\s?p[^>]*>").expect("valid static regex"));
static HTML_TAG_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<.*?>").expect("valid static regex"));

/// Clean an HTML snippet into a readable string, matching `yt_dlp.utils.clean_html`.
pub fn clean_html(html: Option<&str>) -> Option<String> {
    let html = html?;
    let s = WHITESPACE_RE.replace_all(html, " ");
    let s = BR_TAG_RE.replace_all(&s, "\n");
    let s = P_SEP_RE.replace_all(&s, "\n");
    let s = HTML_TAG_RE.replace_all(&s, "");
    let s = unescape_html(&s);
    Some(s.trim().to_string())
}

// ---------------------------------------------------------------------------
// Byte / suffix / filesize / duration formatting and parsing
// ---------------------------------------------------------------------------

/// Format a number with decimal or binary SI suffixes (`k`, `M`, `G`, ..., or `Ki`, `Mi`, ...).
///
/// Matches `yt_dlp.utils.format_decimal_suffix(num, fmt='%d%s', *, factor=1000)`.
/// When `precision` is `None`, formats the scaled value as an integer (`%d%s`);
/// when `Some(p)`, formats with `p` decimal places (`%.{p}f%s`).
pub fn format_decimal_suffix(num: f64, precision: Option<usize>, factor: f64) -> Option<String> {
    if !num.is_finite() || num < 0.0 || factor <= 1.0 {
        return None;
    }
    const SUFFIXES: [&str; 9] = ["", "k", "M", "G", "T", "P", "E", "Z", "Y"];
    let exponent = if num == 0.0 {
        0
    } else {
        (num.log(factor).floor() as isize).clamp(0, (SUFFIXES.len() - 1) as isize) as usize
    };
    let raw_suffix = SUFFIXES[exponent];
    let suffix = if (factor - 1024.0).abs() < f64::EPSILON {
        match raw_suffix {
            "" => String::new(),
            "k" => "Ki".to_string(),
            other => format!("{other}i"),
        }
    } else {
        raw_suffix.to_string()
    };
    let converted = num / factor.powi(exponent as i32);
    match precision {
        None => Some(format!("{}{}", converted.trunc() as u64, suffix)),
        Some(p) => Some(format!("{converted:.p$}{suffix}")),
    }
}

/// Format byte count using binary IEC suffixes (`%.2f%sB`, factor 1024), or `"N/A"`.
///
/// Matches `yt_dlp.utils.format_bytes`.
pub fn format_bytes(bytes: Option<f64>) -> String {
    bytes
        .and_then(|b| format_decimal_suffix(b, Some(2), 1024.0))
        .map_or_else(|| "N/A".to_string(), |s| format!("{s}B"))
}

static FILESIZE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?P<num>\d+(?:[,.]\d+)?)\s*(?P<unit>[A-Za-z]+)\b").expect("valid static regex")
});

fn filesize_unit_multiplier(unit: &str) -> Option<f64> {
    let k: f64 = 1000.0;
    let ki: f64 = 1024.0;
    let mult = match unit {
        "B" | "b" | "bytes" => 1.0,
        "KiB" | "kB" | "kibibytes" => ki,
        "KB" | "Kb" | "kb" | "kilobytes" => k,
        "MiB" | "mB" | "mebibytes" => ki.powi(2),
        "MB" | "Mb" | "mb" | "megabytes" => k.powi(2),
        "GiB" | "gB" | "gibibytes" => ki.powi(3),
        "GB" | "Gb" | "gb" | "gigabytes" => k.powi(3),
        "TiB" | "tB" | "tebibytes" => ki.powi(4),
        "TB" | "Tb" | "tb" | "terabytes" => k.powi(4),
        "PiB" | "pB" | "pebibytes" => ki.powi(5),
        "PB" | "Pb" | "pb" | "petabytes" => k.powi(5),
        "EiB" | "eB" | "exbibytes" => ki.powi(6),
        "EB" | "Eb" | "eb" | "exabytes" => k.powi(6),
        "ZiB" | "zB" | "zebibytes" => ki.powi(7),
        "ZB" | "Zb" | "zb" | "zettabytes" => k.powi(7),
        "YiB" | "yB" | "yobibytes" => ki.powi(8),
        "YB" | "Yb" | "yb" | "yottabytes" => k.powi(8),
        _ => return None,
    };
    Some(mult)
}

/// Parse a human-readable filesize string into bytes, matching `yt_dlp.utils.parse_filesize`.
pub fn parse_filesize(s: Option<&str>) -> Option<u64> {
    let caps = FILESIZE_RE.captures(s?)?;
    let num_str = caps.name("num")?.as_str().replace(',', ".");
    let unit = caps.name("unit")?.as_str();
    let num: f64 = num_str.parse().ok()?;
    let mult = filesize_unit_multiplier(unit)?;
    let total = (num * mult).round();
    if total.is_finite() && total >= 0.0 && total <= u64::MAX as f64 {
        Some(total as u64)
    } else {
        None
    }
}

static DURATION_COLON_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:(?:(?:(?P<days>[0-9]+):)?(?P<hours>[0-9]+):)?(?P<mins>[0-9]+):)?(?P<secs>[0-9]+)(?P<ms>[.:][0-9]+)?Z?$",
    )
    .expect("valid static regex")
});

static DURATION_ISO_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^P?(?:[0-9]+\s*y(?:ears?)?,?\s*)?(?:[0-9]+\s*m(?:onths?)?,?\s*)?(?:[0-9]+\s*w(?:eeks?)?,?\s*)?(?:(?P<days>[0-9]+)\s*d(?:ays?)?,?\s*)?T?(?:(?P<hours>[0-9]+)\s*h(?:(?:ou)?rs?)?,?\s*)?(?:(?P<mins>[0-9]+)\s*m(?:in(?:ute)?s?)?,?\s*)?(?:(?P<secs>[0-9]+)(?P<ms>\.[0-9]+)?\s*s(?:ec(?:ond)?s?)?\s*)?Z?$",
    )
    .expect("valid static regex")
});

static DURATION_WORDS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:(?P<hours>[0-9.]+)\s*hours?|(?P<mins>[0-9.]+)\s*(?:mins?\.?|minutes?)\s*)Z?$",
    )
    .expect("valid static regex")
});

/// Parse a duration string (`HH:MM:SS`, `MM:SS`, `PT1H2M3S`, `5 mins`, etc.) into seconds.
///
/// Matches `yt_dlp.utils.parse_duration`.
pub fn parse_duration(s: Option<&str>) -> Option<f64> {
    let s = s?.trim();
    if s.is_empty() {
        return None;
    }

    let mut days = 0.0_f64;
    let hours;
    let mins;
    let mut secs = 0.0_f64;
    let mut ms = 0.0_f64;

    if let Some(caps) = DURATION_COLON_RE.captures(s) {
        // If there's a colon before secs, secs must be 1-2 digits (matching Python's conditional group)
        let has_before = caps.name("mins").is_some();
        let secs_str = caps.name("secs")?.as_str();
        if has_before && secs_str.len() > 2 {
            return None;
        }
        days = caps
            .name("days")
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(0.0);
        hours = caps
            .name("hours")
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(0.0);
        mins = caps
            .name("mins")
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(0.0);
        secs = secs_str.parse().ok()?;
        ms = caps
            .name("ms")
            .and_then(|m| m.as_str().replace(':', ".").parse().ok())
            .unwrap_or(0.0);
    } else if let Some(caps) = DURATION_ISO_RE.captures(s) {
        days = caps
            .name("days")
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(0.0);
        hours = caps
            .name("hours")
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(0.0);
        mins = caps
            .name("mins")
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(0.0);
        secs = caps
            .name("secs")
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(0.0);
        ms = caps
            .name("ms")
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(0.0);
    } else {
        let caps = DURATION_WORDS_RE.captures(s)?;
        hours = caps
            .name("hours")
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(0.0);
        mins = caps
            .name("mins")
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(0.0);
    }

    Some(days * 86400.0 + hours * 3600.0 + mins * 60.0 + secs + ms)
}

// ---------------------------------------------------------------------------
// Time & Date helpers
// ---------------------------------------------------------------------------

/// Split milliseconds into `(hours, minutes, seconds, milliseconds)`.
///
/// Matches `yt_dlp.utils.timetuple_from_msec`.
pub fn timetuple_from_msec(msec: u64) -> (u64, u64, u64, u64) {
    let (secs, ms) = (msec / 1000, msec % 1000);
    let (mins, s) = (secs / 60, secs % 60);
    let (hrs, m) = (mins / 60, mins % 60);
    (hrs, m, s, ms)
}

/// Format seconds into `H:MM:SS`, `M:SS`, or `S` (with optional `.mmm`).
///
/// Matches `yt_dlp.utils.formatSeconds`.
pub fn format_seconds(secs: f64, delim: &str, msec: bool) -> String {
    let (hrs, mins, s, ms) = timetuple_from_msec((secs * 1000.0) as u64);
    let base = if hrs > 0 {
        format!("{hrs}{delim}{mins:02}{delim}{s:02}")
    } else if mins > 0 {
        format!("{mins}{delim}{s:02}")
    } else {
        format!("{s}")
    };
    if msec {
        format!("{base}.{ms:03}")
    } else {
        base
    }
}

fn timezone_name_hours(name: &str) -> Option<i32> {
    match name {
        "UT" | "UTC" | "GMT" | "Z" => Some(0),
        "AST" => Some(-4),
        "ADT" | "EST" => None,
        _ => None,
    }
    .or(match name {
        "ADT" => Some(-3),
        "EST" => Some(-5),
        "EDT" => Some(-4),
        "CST" => Some(-6),
        "CDT" => Some(-5),
        "MST" => Some(-7),
        "MDT" => Some(-6),
        "PST" => Some(-8),
        "PDT" => Some(-7),
        _ => None,
    })
}

static TZ_NUMERIC_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?P<tz>Z|[ ]?(?P<sign>[+-])(?P<hours>[0-9]{2}):?(?P<minutes>[0-9]{2}))$")
        .expect("valid static regex")
});

static TZ_ALPHA_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\d{1,2}:\d{1,2}(?:\.\d+)?(?P<tz>\s*[A-Z]+)$").expect("valid static regex")
});

/// Extract trailing timezone offset in seconds and return `(offset_secs, remaining_str)`.
fn extract_timezone(date_str: &str, default_secs: Option<i64>) -> (Option<i64>, String) {
    let mut tz_secs: Option<i64> = None;
    let mut remaining = date_str.to_string();

    if date_str.len() >= 8
        && let Some(caps) = TZ_NUMERIC_RE.captures(date_str)
        && let Some(tz_m) = caps.name("tz")
    {
        // Guard against matching e.g. `-01` in `YYYY-MM-DD` when it's not a timezone
        let prefix_end = tz_m.start();
        let before = &date_str[..prefix_end];
        let is_valid_prefix = if let Some(sign_m) = caps.name("sign") {
            let _ = sign_m;
            // Allow if preceded by 4 digits or hh:mm, or not preceded by short alpha / 2 digits
            let ends_4d = before.len() >= 4
                && before[before.len() - 4..]
                    .chars()
                    .all(|c| c.is_ascii_digit());
            let ends_hhmm = before.len() >= 5
                && before.as_bytes()[before.len() - 3] == b':'
                && before[before.len() - 2..]
                    .chars()
                    .all(|c| c.is_ascii_digit());
            ends_4d || ends_hhmm || before.ends_with(' ') || before.len() >= 19
        } else {
            true
        };
        if is_valid_prefix {
            remaining = before.to_string();
            if let (Some(sign_m), Some(h_m), Some(m_m)) =
                (caps.name("sign"), caps.name("hours"), caps.name("minutes"))
            {
                let sign: i64 = if sign_m.as_str() == "+" { 1 } else { -1 };
                let h: i64 = h_m.as_str().parse().unwrap_or(0);
                let m: i64 = m_m.as_str().parse().unwrap_or(0);
                tz_secs = Some(sign * (h * 3600 + m * 60));
            } else {
                tz_secs = Some(0);
            }
        }
    }

    if tz_secs.is_none()
        && let Some(caps) = TZ_ALPHA_RE.captures(date_str)
        && let Some(tz_m) = caps.name("tz")
        && let Some(hrs) = timezone_name_hours(tz_m.as_str().trim())
    {
        remaining = date_str[..tz_m.start()].to_string();
        tz_secs = Some(i64::from(hrs) * 3600);
    }

    if tz_secs.is_none() {
        tz_secs = default_secs;
    }

    (tz_secs, remaining)
}

static FRAC_SEC_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\.[0-9]+").expect("valid static regex"));

/// Parse an ISO-8601 date string into a UNIX timestamp, matching `yt_dlp.utils.parse_iso8601`.
pub fn parse_iso8601(
    date_str: Option<&str>,
    delimiter: char,
    timezone_offset_secs: Option<i64>,
) -> Option<i64> {
    let date_str = date_str?;
    let cleaned = FRAC_SEC_RE.replace_all(date_str, "");
    let (tz, stripped) = extract_timezone(&cleaned, Some(timezone_offset_secs.unwrap_or(0)));
    let tz_secs = tz.unwrap_or(0);
    let fmt = format!("%Y-%m-%d{delimiter}%H:%M:%S");
    let ndt = NaiveDateTime::parse_from_str(&stripped, &fmt).ok()?;
    Some(ndt.and_utc().timestamp() - tz_secs)
}

const DATE_FORMATS_COMMON: &[&str] = &[
    "%d %B %Y",
    "%d %b %Y",
    "%B %d %Y",
    "%B %dst %Y",
    "%B %dnd %Y",
    "%B %drd %Y",
    "%B %dth %Y",
    "%b %d %Y",
    "%b %dst %Y",
    "%b %dnd %Y",
    "%b %drd %Y",
    "%b %dth %Y",
    "%b %dst %Y %I:%M",
    "%b %dnd %Y %I:%M",
    "%b %drd %Y %I:%M",
    "%b %dth %Y %I:%M",
    "%Y %m %d",
    "%Y-%m-%d",
    "%Y.%m.%d.",
    "%Y/%m/%d",
    "%Y/%m/%d %H:%M",
    "%Y/%m/%d %H:%M:%S",
    "%Y%m%d%H%M",
    "%Y%m%d%H%M%S",
    "%Y%m%d",
    "%Y-%m-%d %H:%M",
    "%Y-%m-%d %H:%M:%S",
    "%Y-%m-%d %H:%M:%S.%f",
    "%Y-%m-%d %H:%M:%S:%f",
    "%d.%m.%Y %H:%M",
    "%d.%m.%Y %H.%M",
    "%Y-%m-%dT%H:%M:%SZ",
    "%Y-%m-%dT%H:%M:%S.%fZ",
    "%Y-%m-%dT%H:%M:%S.%f0Z",
    "%Y-%m-%dT%H:%M:%S",
    "%Y-%m-%dT%H:%M:%S.%f",
    "%Y-%m-%dT%H:%M",
    "%b %d %Y at %H:%M",
    "%b %d %Y at %H:%M:%S",
    "%B %d %Y at %H:%M",
    "%B %d %Y at %H:%M:%S",
    "%H:%M %d-%b-%Y",
];

const DATE_FORMATS_DAY_FIRST_EXTRA: &[&str] = &[
    "%d-%m-%Y",
    "%d.%m.%Y",
    "%d.%m.%y",
    "%d/%m/%Y",
    "%d/%m/%y",
    "%d/%m/%Y %H:%M:%S",
    "%d-%m-%Y %H:%M",
    "%H:%M %d/%m/%Y",
];

const DATE_FORMATS_MONTH_FIRST_EXTRA: &[&str] = &[
    "%m-%d-%Y",
    "%m.%d.%Y",
    "%m/%d/%Y",
    "%m/%d/%y",
    "%m/%d/%Y %H:%M:%S",
];

fn try_parse_naive_datetime(s: &str, day_first: bool) -> Option<NaiveDateTime> {
    let extra = if day_first {
        DATE_FORMATS_DAY_FIRST_EXTRA
    } else {
        DATE_FORMATS_MONTH_FIRST_EXTRA
    };
    let mut found: Option<NaiveDateTime> = None;
    for fmt in DATE_FORMATS_COMMON.iter().chain(extra.iter()) {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(s, fmt) {
            found = Some(ndt);
        } else if let Ok(nd) = NaiveDate::parse_from_str(s, fmt) {
            found = Some(nd.and_time(NaiveTime::MIN));
        }
    }
    found
}

static AMPM_TZ_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s*(?:AM|PM)(?:\s+[A-Z]+)?").expect("valid static regex"));
static WEEKDAY_PIPE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)[,|]|(mon|tues?|wed(nes)?|thu(rs)?|fri|sat(ur)?|sun)(day)?")
        .expect("valid static regex")
});
static PM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)PM").expect("valid static regex"));
static NANOSEC_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^([0-9]{4,}-[0-9]{1,2}-[0-9]{1,2}T[0-9]{1,2}:[0-9]{1,2}:[0-9]{1,2}\.[0-9]{6})[0-9]+$",
    )
    .expect("valid static regex")
});

/// Normalize a date string into `YYYYMMDD`, matching `yt_dlp.utils.unified_strdate`.
pub fn unified_strdate(date_str: Option<&str>, day_first: bool) -> Option<String> {
    let date_str = date_str?.replace(',', " ");
    let date_str = AMPM_TZ_RE.replace_all(&date_str, "");
    let (_, date_str) = extract_timezone(&date_str, Some(0));

    if let Some(ndt) = try_parse_naive_datetime(&date_str, day_first) {
        return Some(format!(
            "{:04}{:02}{:02}",
            ndt.year(),
            ndt.month(),
            ndt.day()
        ));
    }
    if let Ok(dt) = DateTime::parse_from_rfc2822(&date_str) {
        return Some(format!("{:04}{:02}{:02}", dt.year(), dt.month(), dt.day()));
    }
    None
}

/// Parse a flexible date/time string into a UNIX timestamp, matching `yt_dlp.utils.unified_timestamp`.
pub fn unified_timestamp(
    date_str: Option<&str>,
    day_first: bool,
    tz_offset_hours: i64,
) -> Option<i64> {
    let raw = date_str?;
    let cleaned = WEEKDAY_PIPE_RE.replace_all(raw, "");
    let cleaned = WHITESPACE_RE.replace_all(&cleaned, " ");
    let pm_delta = if PM_RE.is_match(&cleaned) {
        12 * 3600
    } else {
        0
    };

    let (tz, mut stripped) = extract_timezone(&cleaned, Some(tz_offset_hours * 3600));
    let tz_secs = tz.unwrap_or(0);

    stripped = AMPM_TZ_RE.replace_all(&stripped, "").into_owned();
    if let Some(caps) = TZ_ALPHA_RE.captures(&stripped)
        && let Some(tz_m) = caps.name("tz")
    {
        stripped.truncate(tz_m.start());
    }
    if let Some(caps) = NANOSEC_RE.captures(&stripped)
        && let Some(m1) = caps.get(1)
    {
        stripped = m1.as_str().to_string();
    }

    if let Some(ndt) = try_parse_naive_datetime(&stripped, day_first) {
        let ts = Utc.from_utc_datetime(&ndt).timestamp();
        return Some(ts - tz_secs + pm_delta);
    }

    if let Ok(dt) = DateTime::parse_from_rfc2822(&stripped) {
        return Some(dt.timestamp() + pm_delta);
    }

    // Also try with FixedOffset if RFC2822 didn't have tz
    let _ = FixedOffset::east_opt(0);
    None
}

/// Split a version string on `.` and `-` into integer components, matching `yt_dlp.utils.version_tuple`.
pub fn version_tuple(v: &str, lenient: bool) -> Result<Vec<i64>, std::num::ParseIntError> {
    v.split(['.', '-'])
        .map(|part| match part.parse::<i64>() {
            Ok(n) => Ok(n),
            Err(e) => {
                if lenient {
                    Ok(-1)
                } else {
                    Err(e)
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn coercion_helpers() {
        assert_eq!(int_or_none(Some(&json!(42)), 1, 1, None), Some(42));
        assert_eq!(int_or_none(Some(&json!("1000")), 1000, 1, None), Some(1));
        assert_eq!(int_or_none(Some(&json!("ff")), 1, 1, Some(16)), Some(255));
        assert_eq!(int_or_none(Some(&json!("bad")), 1, 1, None), None);

        assert_eq!(float_or_none(Some(&json!("3.5")), 1.0, 2.0), Some(7.0));
        assert_eq!(float_or_none(Some(&json!(null)), 1.0, 1.0), None);

        assert_eq!(str_or_none(Some(&json!(123))), Some("123".to_string()));
        assert_eq!(str_or_none(Some(&json!(null))), None);

        assert_eq!(
            url_or_none(Some("  https://example.com/a  ")),
            Some("https://example.com/a".to_string())
        );
        assert_eq!(
            url_or_none(Some("//cdn.example.com/x")),
            Some("//cdn.example.com/x".to_string())
        );
        assert_eq!(url_or_none(Some("not a url")), None);
    }

    #[test]
    fn html_helpers() {
        assert_eq!(
            unescape_html("Tom &amp; Jerry &#x2764; &#65; &unknown;"),
            "Tom & Jerry ❤ A &unknown;"
        );
        assert_eq!(
            clean_html(Some("<p>Hello <b>World</b></p><p>Line 2<br/>End</p>")),
            Some("Hello World\nLine 2\nEnd".to_string())
        );
        assert_eq!(clean_html(None), None);
    }

    #[test]
    fn bytes_and_filesize_and_duration() {
        assert_eq!(format_bytes(None), "N/A");
        assert_eq!(format_bytes(Some(0.0)), "0.00B");
        assert_eq!(format_bytes(Some(1024.0)), "1.00KiB");
        assert_eq!(
            format_decimal_suffix(1500.0, None, 1000.0),
            Some("1k".to_string())
        );

        assert_eq!(parse_filesize(Some("10 MiB")), Some(10 * 1024 * 1024));
        assert_eq!(parse_filesize(Some("1.5 MB")), Some(1_500_000));
        assert_eq!(parse_filesize(Some("bad")), None);

        assert_eq!(parse_duration(Some("01:02:03")), Some(3723.0));
        assert_eq!(parse_duration(Some("PT1H2M3.5S")), Some(3723.5));
        assert_eq!(parse_duration(Some("5 mins")), Some(300.0));
        assert_eq!(parse_duration(Some("")), None);
    }

    #[test]
    fn date_and_time_helpers() {
        assert_eq!(
            parse_iso8601(Some("2024-01-15T12:30:00Z"), 'T', None),
            Some(1_705_321_800)
        );
        assert_eq!(
            unified_strdate(Some("15 Jan 2024"), true),
            Some("20240115".to_string())
        );
        assert_eq!(
            unified_strdate(Some("2024-11-23"), true),
            Some("20241123".to_string())
        );
        assert_eq!(
            unified_timestamp(Some("2024-01-15 12:30:00"), true, 0),
            Some(1_705_321_800)
        );
    }
}
