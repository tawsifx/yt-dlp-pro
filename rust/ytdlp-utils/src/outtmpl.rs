//! Output template (`Outtmpl`) evaluation engine matching `yt_dlp/YoutubeDL.py` `evaluate_outtmpl`.

use std::sync::LazyLock;

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use regex::Regex;
use serde_json::Value;
use thiserror::Error;

use crate::format::{escape_html, format_decimal_suffix, format_seconds};
use crate::sanitize::sanitize_filename;
use crate::traversal::{TraversalKey, TraversalPath, TraverseOptions, traverse_obj};

/// Errors produced during `Outtmpl` parsing or evaluation.
#[derive(Debug, Error)]
pub enum OuttmplError {
    #[error("invalid outtmpl format: {0}")]
    InvalidFormat(String),
}

/// Configuration parameters for [`Outtmpl`].
#[derive(Debug, Clone)]
pub struct OuttmplParams {
    pub na_placeholder: String,
    pub restrict_filenames: bool,
    pub windows_filenames: Option<bool>,
    pub compat_filename_sanitization: bool,
    pub autonumber: i64,
    pub autonumber_size: usize,
    pub video_autonumber: i64,
    pub epoch: Option<i64>,
}

impl Default for OuttmplParams {
    fn default() -> Self {
        Self {
            na_placeholder: "NA".to_string(),
            restrict_filenames: false,
            windows_filenames: None,
            compat_filename_sanitization: false,
            autonumber: 1,
            autonumber_size: 5,
            video_autonumber: 0,
            epoch: None,
        }
    }
}

/// Output filename template engine matching `yt_dlp`'s `evaluate_outtmpl`.
#[derive(Debug, Clone, Default)]
pub struct Outtmpl {
    pub params: OuttmplParams,
}

static EXTERNAL_FORMAT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?P<prefix>(?:%%)*)%(?:\((?P<key>[^)]*)\))?(?P<format>(?P<conversion>[#0\-+ ]+)?(?P<min_width>\d+)?(?P<precision>\.\d+)?(?P<len_mod>[hlL])?(?P<type>[diouxXeEfFgGcrsaljhqBUDS]))",
    )
    .expect("valid static regex")
});

static INTERNAL_FORMAT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?xs)
        ^(?P<negate>-)?
        (?P<fields>(?:\w*(?:\.(?:\w+|(?:-?\d+)|(?:-?\d+)?(?::(?:-?\d+)?){1,2}|\{[^}]*\}))*))
        (?P<maths>(?:[+\-*](?:(?:\w*(?:\.(?:\w+|(?:-?\d+)|(?:-?\d+)?(?::(?:-?\d+)?){1,2}|\{[^}]*\}))*)|-?\d+(?:\.\d+)?))*)
        (?:>(?P<strf_format>.+?))?
        (?P<remaining>
            (?P<alternate>,(?:\\,|[^|&)])+)?
            (?:&(?P<replacement>.*?))?
            (?:\|(?P<default>.*?))?
        )$",
    )
    .expect("valid static regex")
});

static MATH_OP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([+\-*])").expect("valid static regex"));

static MATH_FIELD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:-?\d+(?:\.\d+)?|\w*(?:\.(?:\w+|(?:-?\d+)|(?:-?\d+)?(?::(?:-?\d+)?){1,2}|\{[^}]*\}))*)")
        .expect("valid static regex")
});

static ID_KEY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(^|[_.])id(\.|$)").expect("valid static regex"));

impl Outtmpl {
    pub fn new(params: OuttmplParams) -> Self {
        Self { params }
    }

    /// Escape any bare `%` sequences that are not `%%` or `%(...)`.
    pub fn escape_outtmpl(outtmpl: &str) -> String {
        // Protect already-doubled `%%` by scanning char-by-char
        let mut out = String::with_capacity(outtmpl.len());
        let bytes = outtmpl.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'%' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'%' {
                    out.push_str("%%");
                    i += 2;
                    continue;
                }
                if i + 1 < bytes.len() && bytes[i + 1] == b'(' {
                    out.push('%');
                    i += 1;
                    continue;
                }
                out.push_str("%%");
                i += 1;
                continue;
            }
            let ch = outtmpl[i..].chars().next().expect("valid utf-8 boundary");
            out.push(ch);
            i += ch.len_utf8();
        }
        out
    }

    /// Evaluate an output template against `info_dict`.
    pub fn evaluate(
        &self,
        outtmpl: &str,
        info_dict: &Value,
        sanitize: bool,
    ) -> Result<String, OuttmplError> {
        let mut enriched = match info_dict {
            Value::Object(map) => map.clone(),
            _ => serde_json::Map::new(),
        };

        if !enriched.contains_key("epoch") {
            let epoch = self.params.epoch.unwrap_or_else(|| Utc::now().timestamp());
            enriched.insert("epoch".to_string(), Value::from(epoch));
        }

        if !enriched.contains_key("duration_string")
            && let Some(dur) = enriched.get("duration").and_then(Value::as_f64)
        {
            let delim = if sanitize { "-" } else { ":" };
            enriched.insert(
                "duration_string".to_string(),
                Value::String(format_seconds(dur, delim, false)),
            );
        }

        enriched
            .entry("autonumber".to_string())
            .or_insert_with(|| Value::from(self.params.autonumber));
        enriched
            .entry("video_autonumber".to_string())
            .or_insert_with(|| Value::from(self.params.video_autonumber));

        let last_playlist_len = enriched
            .get("__last_playlist_index")
            .and_then(Value::as_i64)
            .filter(|&n| n > 0)
            .map_or(0, |n| n.to_string().len());
        let n_entries_len = enriched
            .get("n_entries")
            .and_then(Value::as_i64)
            .filter(|&n| n > 0)
            .map_or(0, |n| n.to_string().len());
        let autonumber_len = self.params.autonumber_size;

        let info_val = Value::Object(enriched);

        let mut out = String::with_capacity(outtmpl.len());
        let mut last_end = 0;

        for caps in EXTERNAL_FORMAT_RE.captures_iter(outtmpl) {
            let full = caps.get(0).expect("group 0 always exists");
            // Unescape `%%` in literal segments just like Python's `%` formatting
            out.push_str(&outtmpl[last_end..full.start()].replace("%%", "%"));
            last_end = full.end();

            let prefix = caps.name("prefix").map_or("", |m| m.as_str());
            // Unescape `%%` in prefix
            out.push_str(&prefix.replace("%%", "%"));

            let Some(key_match) = caps.name("key") else {
                // Not a `%(key)fmt` token, preserve literal
                out.push_str(&full.as_str()[prefix.len()..]);
                continue;
            };

            let raw_key = key_match.as_str();
            let fmt_full = caps.name("format").map_or("s", |m| m.as_str());
            let conversion = caps.name("conversion").map_or("", |m| m.as_str());
            let min_width = caps
                .name("min_width")
                .and_then(|m| m.as_str().parse::<usize>().ok());
            let precision = caps
                .name("precision")
                .and_then(|m| m.as_str()[1..].parse::<usize>().ok());
            let fmt_type = caps
                .name("type")
                .and_then(|m| m.as_str().chars().next())
                .unwrap_or('s');

            let rendered = self.eval_token(
                raw_key,
                fmt_full,
                conversion,
                min_width,
                precision,
                fmt_type,
                &info_val,
                sanitize,
                (last_playlist_len, n_entries_len, autonumber_len),
            )?;
            out.push_str(&rendered);
        }
        out.push_str(&outtmpl[last_end..].replace("%%", "%"));

        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    fn eval_token(
        &self,
        raw_key: &str,
        _fmt_full: &str,
        conversion: &str,
        min_width: Option<usize>,
        precision: Option<usize>,
        fmt_type: char,
        info_val: &Value,
        sanitize: bool,
        compat_lens: (usize, usize, usize),
    ) -> Result<String, OuttmplError> {
        // Parse `INTERNAL_FORMAT_RE` iteratively across `,` alternates
        let mut remaining_expr = raw_key;
        let mut value: Option<Value> = None;
        let mut default_str = self.params.na_placeholder.clone();
        let mut replacement: Option<String> = None;
        let mut last_field = String::new();

        while let Some(caps) = INTERNAL_FORMAT_RE.captures(remaining_expr) {
            if let Some(def_m) = caps.name("default") {
                default_str = def_m.as_str().to_string();
            }
            let fields_str = caps.name("fields").map_or("", |m| m.as_str());
            let negate = caps.name("negate").is_some();
            let maths = caps.name("maths").map_or("", |m| m.as_str());
            let strf_fmt = caps.name("strf_format").map(|m| m.as_str());

            value =
                self.resolve_field_value(info_val, fields_str, negate, maths, strf_fmt, sanitize);
            last_field = fields_str.to_string();
            replacement = caps.name("replacement").map(|m| m.as_str().to_string());

            if value.is_none()
                && let Some(alt_m) = caps.name("alternate")
                && let Some(rem_m) = caps.name("remaining")
            {
                let alt_len = alt_m.as_str().len();
                let rem_str = rem_m.as_str();
                if rem_str.starts_with(',') && alt_len > 1 {
                    remaining_expr = &rem_str[1..];
                    continue;
                }
            }
            break;
        }

        // Apply `&replacement`
        if let (Some(v), Some(repl)) = (&value, &replacement) {
            let v_str = value_to_display_string(v);
            if repl.contains("{}") || repl.contains("{0}") {
                let formatted = repl.replace("{}", &v_str).replace("{0}", &v_str);
                value = Some(Value::String(formatted));
            } else {
                // Invalid replacement placeholder falls back to NA
                value = None;
                default_str = self.params.na_placeholder.clone();
            }
        }

        // Compat zero-padding for playlist_index, playlist_autonumber, autonumber
        let mut eff_type = fmt_type;
        let mut eff_conv = conversion.to_string();
        let mut eff_width = min_width;
        if eff_type == 's'
            && eff_conv.is_empty()
            && eff_width.is_none()
            && precision.is_none()
            && value.as_ref().is_some_and(|v| v.is_i64() || v.is_u64())
        {
            let compat_w = match last_field.as_str() {
                "playlist_index" => Some(compat_lens.0),
                "playlist_autonumber" => Some(compat_lens.1),
                "autonumber" => Some(compat_lens.2),
                _ => None,
            };
            if let Some(w) = compat_w
                && w > 0
            {
                eff_type = 'd';
                eff_conv = "0".to_string();
                eff_width = Some(w);
            }
        }

        let mut rendered = match value {
            None => default_str,
            Some(ref val) => match eff_type {
                'l' => {
                    let delim = if eff_conv.contains('#') { "\n" } else { ", " };
                    let joined = match val {
                        Value::Array(arr) => arr
                            .iter()
                            .map(value_to_display_string)
                            .collect::<Vec<_>>()
                            .join(delim),
                        other => value_to_display_string(other),
                    };
                    format_string_spec(&joined, &eff_conv, eff_width, precision)
                }
                'j' => {
                    let json_str = if eff_conv.contains('#') {
                        serde_json::to_string_pretty(val).unwrap_or_default()
                    } else {
                        serde_json::to_string(val).unwrap_or_default()
                    };
                    format_string_spec(&json_str, &eff_conv, eff_width, precision)
                }
                'h' => {
                    let escaped = escape_html(&value_to_display_string(val));
                    format_string_spec(&escaped, &eff_conv, eff_width, precision)
                }
                'B' => {
                    let s = value_to_display_string(val);
                    let truncated = if let Some(max_bytes) = precision {
                        truncate_utf8_bytes(&s, max_bytes)
                    } else {
                        s
                    };
                    format_string_spec(&truncated, &eff_conv, eff_width, None)
                }
                'D' => {
                    let factor = if eff_conv.contains('#') {
                        1024.0
                    } else {
                        1000.0
                    };
                    let num = val
                        .as_f64()
                        .or_else(|| value_to_display_string(val).parse().ok());
                    num.and_then(|n| format_decimal_suffix(n, precision, factor))
                        .unwrap_or_else(|| default_str.clone())
                }
                'S' => {
                    let restricted = eff_conv.contains('#');
                    let s =
                        self.sanitize_field(&last_field, &value_to_display_string(val), restricted);
                    format_string_spec(&s, &eff_conv, eff_width, precision)
                }
                'c' => {
                    let s = value_to_display_string(val);
                    let first = s.chars().next().map_or_else(String::new, |c| c.to_string());
                    format_string_spec(&first, &eff_conv, eff_width, precision)
                }
                's' | 'r' | 'a' => {
                    let s = value_to_display_string(val);
                    format_string_spec(&s, &eff_conv, eff_width, precision)
                }
                'd' | 'i' | 'u' | 'o' | 'x' | 'X' => {
                    if let Some(num) = value_as_f64(val) {
                        format_int_spec(num.trunc() as i64, eff_type, &eff_conv, eff_width)
                    } else {
                        default_str.clone()
                    }
                }
                'f' | 'F' | 'e' | 'E' | 'g' | 'G' => {
                    if let Some(num) = value_as_f64(val) {
                        format_float_spec(num, eff_type, &eff_conv, eff_width, precision)
                    } else {
                        default_str.clone()
                    }
                }
                _ => value_to_display_string(val),
            },
        };

        if sanitize && matches!(eff_type, 'c' | 's' | 'r' | 'a') {
            rendered = self.sanitize_output(&last_field, &rendered);
        }

        Ok(rendered)
    }

    fn resolve_field_value(
        &self,
        info_val: &Value,
        fields_str: &str,
        negate: bool,
        maths: &str,
        strf_fmt: Option<&str>,
        sanitize: bool,
    ) -> Option<Value> {
        let mut val = if fields_str.is_empty() {
            Some(info_val.clone())
        } else {
            let path = parse_field_path(fields_str);
            let opts = TraverseOptions {
                traverse_string: true,
                ..Default::default()
            };
            traverse_obj(info_val, &[path], &opts)
        };

        if negate {
            val = val.as_ref().and_then(value_as_f64).map(|n| Value::from(-n));
        }

        if !maths.is_empty() {
            let mut acc = val.as_ref().and_then(value_as_f64)?;
            let mut rest = maths;
            while !rest.is_empty() {
                let op = MATH_OP_RE.find(rest)?.as_str();
                rest = &rest[op.len()..];
                let item = MATH_FIELD_RE.find(rest)?.as_str();
                rest = &rest[item.len()..];

                let (item_clean, mult) = if let Some(stripped) = item.strip_prefix('-') {
                    (stripped, -1.0)
                } else {
                    (item, 1.0)
                };
                let operand = if let Ok(n) = item_clean.parse::<f64>() {
                    n
                } else {
                    let path = parse_field_path(item_clean);
                    let opts = TraverseOptions {
                        traverse_string: true,
                        ..Default::default()
                    };
                    let v = traverse_obj(info_val, &[path], &opts)?;
                    value_as_f64(&v)?
                };
                let rhs = mult * operand;
                acc = match op {
                    "+" => acc + rhs,
                    "-" => acc - rhs,
                    "*" => acc * rhs,
                    _ => return None,
                };
            }
            val = Some(Value::from(acc));
        }

        if let Some(fmt) = strf_fmt {
            use std::fmt::Write as _;
            let clean_fmt = fmt.replace("\\,", ",");
            let dt: DateTime<Utc> = match val.as_ref()? {
                Value::Number(n) => {
                    let ts = n.as_f64()?;
                    Utc.timestamp_opt(ts.trunc() as i64, 0).single()?
                }
                Value::String(s) => {
                    let nd = NaiveDate::parse_from_str(s, "%Y%m%d").ok()?;
                    nd.and_hms_opt(0, 0, 0)?.and_utc()
                }
                _ => return None,
            };
            let mut formatted = String::new();
            write!(formatted, "{}", dt.format(&clean_fmt)).ok()?;
            val = Some(Value::String(formatted));
        }

        if sanitize && matches!(&val, Some(Value::String(s)) if s.is_empty()) {
            return None;
        }

        val
    }

    fn sanitize_field(&self, key: &str, value: &str, restricted: bool) -> String {
        let is_id = if self.params.compat_filename_sanitization {
            Some(ID_KEY_RE.is_match(key))
        } else {
            None
        };
        sanitize_filename(value, restricted, is_id)
    }

    fn sanitize_output(&self, key: &str, value: &str) -> String {
        #[cfg(not(windows))]
        if !self.params.restrict_filenames && self.params.windows_filenames == Some(false) {
            return value.replace('/', "\u{29F8}").replace('\0', "");
        }
        self.sanitize_field(key, value, self.params.restrict_filenames)
    }
}

fn parse_field_step(step: &str) -> TraversalKey {
    if step == ":" {
        return TraversalKey::All;
    }
    if step.contains(':') {
        let parts: Vec<Option<isize>> = step
            .split(':')
            .map(|p| if p.is_empty() { None } else { p.parse().ok() })
            .collect();
        return TraversalKey::Slice(
            parts.first().copied().flatten(),
            parts.get(1).copied().flatten(),
            parts.get(2).copied().flatten(),
        );
    }
    if let Ok(i) = step.parse::<isize>() {
        return TraversalKey::Index(i);
    }
    TraversalKey::Key(step.to_string())
}

fn parse_field_path(fields: &str) -> TraversalPath {
    let mut path = Vec::new();
    let mut rest = fields;
    while !rest.is_empty() {
        if let Some(after_brace) = rest.strip_prefix('{')
            && let Some(end) = after_brace.find('}')
        {
            let inner = &after_brace[..end];
            let entries = inner
                .split(',')
                .map(|k| {
                    let sub = k.split('.').map(parse_field_step).collect();
                    (k.to_string(), sub)
                })
                .collect();
            path.push(TraversalKey::Dict(entries));
            rest = &after_brace[end + 1..];
            rest = rest.strip_prefix('.').unwrap_or(rest);
            continue;
        }
        let next_dot = rest.find('.');
        let next_brace = rest.find(".{");
        match (next_dot, next_brace) {
            (Some(d), Some(b)) if b <= d => {
                let seg = &rest[..b];
                if !seg.is_empty() {
                    path.push(parse_field_step(seg));
                }
                rest = &rest[b + 1..];
            }
            (Some(d), _) => {
                let seg = &rest[..d];
                if !seg.is_empty() {
                    path.push(parse_field_step(seg));
                }
                rest = &rest[d + 1..];
            }
            (None, _) => {
                if !rest.is_empty() {
                    path.push(parse_field_step(rest));
                }
                break;
            }
        }
    }
    path
}

fn value_to_display_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => if *b { "True" } else { "False" }.to_string(),
        Value::Null => "None".to_string(),
        other => other.to_string(),
    }
}

fn value_as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s.to_string();
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

fn format_string_spec(
    s: &str,
    conv: &str,
    min_width: Option<usize>,
    precision: Option<usize>,
) -> String {
    let truncated: String = match precision {
        Some(p) => s.chars().take(p).collect(),
        None => s.to_string(),
    };
    let Some(w) = min_width else {
        return truncated;
    };
    let len = truncated.chars().count();
    if len >= w {
        return truncated;
    }
    let pad = " ".repeat(w - len);
    if conv.contains('-') {
        format!("{truncated}{pad}")
    } else {
        format!("{pad}{truncated}")
    }
}

fn format_int_spec(val: i64, kind: char, conv: &str, min_width: Option<usize>) -> String {
    let raw = match kind {
        'o' => format!("{val:o}"),
        'x' => format!("{val:x}"),
        'X' => format!("{val:X}"),
        _ => val.to_string(),
    };
    let sign = if val < 0 {
        "-"
    } else if conv.contains('+') {
        "+"
    } else if conv.contains(' ') {
        " "
    } else {
        ""
    };
    let digits = raw.strip_prefix('-').unwrap_or(&raw);
    let Some(w) = min_width else {
        return format!("{sign}{digits}");
    };
    let total_len = sign.len() + digits.len();
    if total_len >= w {
        return format!("{sign}{digits}");
    }
    let pad_len = w - total_len;
    if conv.contains('-') {
        format!("{sign}{digits}{}", " ".repeat(pad_len))
    } else if conv.contains('0') {
        format!("{sign}{}{digits}", "0".repeat(pad_len))
    } else {
        format!("{}{sign}{digits}", " ".repeat(pad_len))
    }
}

fn format_float_spec(
    val: f64,
    kind: char,
    conv: &str,
    min_width: Option<usize>,
    precision: Option<usize>,
) -> String {
    let p = precision.unwrap_or(6);
    let formatted = match kind {
        'e' => format!("{val:.p$e}"),
        'E' => format!("{val:.p$E}"),
        _ => format!("{val:.p$}"),
    };
    let sign = if val.is_sign_negative() {
        ""
    } else if conv.contains('+') {
        "+"
    } else if conv.contains(' ') {
        " "
    } else {
        ""
    };
    let with_sign = format!("{sign}{formatted}");
    let Some(w) = min_width else {
        return with_sign;
    };
    if with_sign.len() >= w {
        return with_sign;
    }
    let pad = w - with_sign.len();
    if conv.contains('-') {
        format!("{with_sign}{}", " ".repeat(pad))
    } else if conv.contains('0') {
        let (s, rest) = if let Some(r) = with_sign.strip_prefix('-') {
            ("-", r)
        } else if !sign.is_empty() {
            (sign, &with_sign[sign.len()..])
        } else {
            ("", with_sign.as_str())
        };
        format!("{s}{}{rest}", "0".repeat(pad))
    } else {
        format!("{}{with_sign}", " ".repeat(pad))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn basic_and_nested_outtmpl() {
        let tmpl = Outtmpl::default();
        let info = json!({
            "title": "My Video: Part 1/2",
            "id": "abc123",
            "ext": "mp4",
            "uploader": {"name": "Alice"}
        });
        assert_eq!(
            tmpl.evaluate("%(title)s [%(id)s].%(ext)s", &info, true)
                .expect("eval"),
            "My Video： Part 1⧸2 [abc123].mp4"
        );
        assert_eq!(
            tmpl.evaluate("%(uploader.name)s", &info, false)
                .expect("eval"),
            "Alice"
        );
    }

    #[test]
    fn defaults_alternates_and_specifiers() {
        let tmpl = Outtmpl::default();
        let info = json!({
            "channel": "Chan",
            "playlist_index": 3,
            "__last_playlist_index": 120,
            "duration": 65,
            "upload_date": "20240115",
            "tags": ["a", "b"]
        });
        assert_eq!(
            tmpl.evaluate("%(missing|Fallback)s", &info, false)
                .expect("eval"),
            "Fallback"
        );
        assert_eq!(
            tmpl.evaluate("%(uploader,channel)s", &info, false)
                .expect("eval"),
            "Chan"
        );
        assert_eq!(
            tmpl.evaluate("%(playlist_index)s", &info, false)
                .expect("eval"),
            "003"
        );
        assert_eq!(
            tmpl.evaluate("%(duration+5)d", &info, false).expect("eval"),
            "70"
        );
        assert_eq!(
            tmpl.evaluate("%(upload_date>%Y-%m-%d)s", &info, false)
                .expect("eval"),
            "2024-01-15"
        );
        assert_eq!(
            tmpl.evaluate("%(tags)l", &info, false).expect("eval"),
            "a, b"
        );
        assert_eq!(
            tmpl.evaluate("100%% %(missing)s", &info, false)
                .expect("eval"),
            "100% NA"
        );
    }
}
