//! `yt-dlp` `-f` format selection and `-S` format sorting.

use std::cmp::Ordering;
use std::collections::HashSet;

use regex::Regex;

use crate::model::{ExtractorError, Format};

// ---------------------------------------------------------------------------
// FormatSort (-S)
// ---------------------------------------------------------------------------

const DEFAULT_SORT_FIELDS: &[&str] = &[
    "hidden",
    "aud_or_vid",
    "hasvid",
    "ie_pref",
    "lang",
    "quality",
    "res",
    "fps",
    "hdr:12",
    "vcodec",
    "channels",
    "acodec",
    "size",
    "br",
    "asr",
    "proto",
    "ext",
    "hasaud",
    "source",
    "id",
];

const VCODEC_ORDER: &[&str] = &[
    r"^av0?1",
    r"^vp0?9\.0?2",
    r"^vp0?9",
    r"^[hx]265|^he?vc?",
    r"^[hx]264|^avc",
    r"^vp0?8",
    r"^mp4v|^h263",
    r"^theora",
    "",
    "none",
];

const ACODEC_ORDER: &[&str] = &[
    r"^[af]lac",
    r"^wav|^aiff",
    r"^opus",
    r"^vorbis|^ogg",
    r"^aac",
    r"^mp?4a?",
    r"^mp3",
    r"^ac-?4",
    r"^e-?a?c-?3",
    r"^ac-?3",
    r"^dts",
    "",
    "none",
];

const HDR_ORDER: &[&str] = &[
    r"^dv",
    r"^(hdr)?12",
    r"^(hdr)?10\+",
    r"^(hdr)?10",
    r"^hlg",
    "",
    "sdr",
];

const PROTO_ORDER: &[&str] = &[
    r"^(ht|f)tps$",
    r"^(ht|f)tp$",
    r"^m3u8",
    r"dash$",
    r"^websocket_frag",
    r"^rtmpe?",
    "",
    r"^ws$|^websocket$",
    r"^f4",
];

const VEXT_ORDER: &[&str] = &["mp4", "mov", "webm", "flv", "", "none"];
const VEXT_FREE_ORDER: &[&str] = &["webm", "mp4", "mov", "flv", "", "none"];
const AEXT_ORDER: &[&str] = &[
    r"^m4a$",
    r"^aac$",
    r"^mp3$",
    r"^ogg$",
    r"^opus$",
    r"^web[am]$",
    "",
    r"^none$",
];
const AEXT_FREE_ORDER: &[&str] = &[
    r"^ogg$",
    r"^opus$",
    r"^web[am]$",
    r"^mp3$",
    r"^m4a$",
    r"^aac$",
    "",
    r"^none$",
];

#[derive(Debug, Clone)]
enum SortLimit {
    None,
    Number { value: f64, closest: bool },
    OrderScore { score: f64, closest: bool },
    Text(String),
}

#[derive(Debug, Clone)]
struct SortCriterion {
    field: String,
    reverse: bool,
    limit: SortLimit,
}

/// Format sorter implementing `yt-dlp`'s `-S` (`--format-sort`) semantics.
///
/// Sorts formats in ascending order (worst to best), so the last element is
/// the highest-priority format, matching `yt-dlp`'s `FormatSorter`.
#[derive(Debug, Clone)]
pub struct FormatSort {
    criteria: Vec<SortCriterion>,
    prefer_free_formats: bool,
}

impl Default for FormatSort {
    fn default() -> Self {
        Self::new(&[], false, false).unwrap_or(Self {
            criteria: Vec::new(),
            prefer_free_formats: false,
        })
    }
}

impl FormatSort {
    /// Build a `FormatSort` from user `-S` specs (e.g. `["res:1080", "+size"]`).
    pub fn new(
        user_sort: &[&str],
        prefer_free_formats: bool,
        format_sort_force: bool,
    ) -> Result<Self, ExtractorError> {
        let mut raw_items: Vec<String> = Vec::new();
        // Forced internal fields always come first
        raw_items.push("hidden".to_owned());
        raw_items.push("aud_or_vid".to_owned());

        if !format_sort_force {
            raw_items.push("hasvid".to_owned());
            raw_items.push("ie_pref".to_owned());
        }

        for item in user_sort {
            for part in item.split(',') {
                let trimmed = part.trim();
                if !trimmed.is_empty() {
                    raw_items.push(trimmed.to_owned());
                }
            }
        }

        for item in DEFAULT_SORT_FIELDS {
            raw_items.push((*item).to_owned());
        }

        let mut criteria = Vec::new();
        let mut seen = HashSet::new();

        for item in raw_items {
            for expanded in expand_sort_item(&item)? {
                let canonical = canonical_sort_field(&expanded.field);
                if seen.insert(canonical.clone()) {
                    criteria.push(SortCriterion {
                        field: canonical,
                        reverse: expanded.reverse,
                        limit: expanded.limit,
                    });
                }
            }
        }

        Ok(Self {
            criteria,
            prefer_free_formats,
        })
    }

    /// Parse a comma-separated `-S` string (e.g. `"res:1080,+size,vcodec:vp9"`).
    pub fn parse(spec: &str) -> Result<Self, ExtractorError> {
        if spec.trim().is_empty() {
            return Ok(Self::default());
        }
        Self::new(&[spec], false, false)
    }

    /// Sort `formats` in place from worst to best.
    pub fn sort_formats(&self, formats: &mut [Format]) {
        formats.sort_by(|a, b| self.compare(a, b));
    }

    /// Compare two formats (`Ordering::Less` means `a` is worse than `b`).
    pub fn compare(&self, a: &Format, b: &Format) -> Ordering {
        for crit in &self.criteria {
            let ord = self.compare_criterion(crit, a, b);
            if ord != Ordering::Equal {
                return ord;
            }
        }
        Ordering::Equal
    }

    fn compare_criterion(&self, crit: &SortCriterion, a: &Format, b: &Format) -> Ordering {
        if crit.field == "id" {
            let va = a.format_id.as_str();
            let vb = b.format_id.as_str();
            let ord = if let SortLimit::Text(target) = &crit.limit {
                (va == target).cmp(&(vb == target)).then_with(|| va.cmp(vb))
            } else {
                va.cmp(vb)
            };
            return if crit.reverse { ord.reverse() } else { ord };
        }

        let va = self.eval_numeric_field(&crit.field, a);
        let vb = self.eval_numeric_field(&crit.field, b);

        let ord = match (va, vb) {
            (None, None) => Ordering::Equal,
            (None, Some(_)) => Ordering::Less,
            (Some(_), None) => Ordering::Greater,
            (Some(x), Some(y)) => match &crit.limit {
                SortLimit::None => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
                SortLimit::Number { value, closest }
                | SortLimit::OrderScore {
                    score: value,
                    closest,
                } => compare_with_limit(x, y, *value, *closest),
                SortLimit::Text(_) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
            },
        };

        if crit.reverse { ord.reverse() } else { ord }
    }

    fn eval_numeric_field(&self, field: &str, f: &Format) -> Option<f64> {
        match field {
            "hidden" => {
                let p = f.preference.unwrap_or(0);
                Some(if p < -1000 { 0.0 } else { 1.0 })
            }
            "aud_or_vid" => Some(if f.has_video() || f.has_audio() {
                1.0
            } else {
                0.0
            }),
            "hasvid" => Some(if f.has_video() { 1.0 } else { 0.0 }),
            "hasaud" => Some(if f.has_audio() { 1.0 } else { 0.0 }),
            "ie_pref" => Some(f.preference.unwrap_or(0) as f64),
            "lang" => Some(f.language_preference.unwrap_or(-1) as f64),
            "quality" => Some(f.quality.unwrap_or(-1.0)),
            "source" => Some(f.source_preference.unwrap_or(-1) as f64),
            "height" => f.height.map(f64::from),
            "width" => f.width.map(f64::from),
            "res" => match (f.height, f.width) {
                (Some(h), Some(w)) => Some(f64::from(h.min(w))),
                (Some(h), None) => Some(f64::from(h)),
                (None, Some(w)) => Some(f64::from(w)),
                (None, None) => Some(0.0),
            },
            "fps" => f.fps,
            "channels" => f.audio_channels.map(f64::from),
            "tbr" => f.tbr,
            "vbr" => f.vbr,
            "abr" => f.abr,
            "br" => f.effective_br(),
            "asr" => f.asr.map(f64::from),
            "filesize" => f.filesize.map(|s| s as f64),
            "fs_approx" => f.filesize_approx.map(|s| s as f64),
            "size" => f.effective_size().map(|s| s as f64),
            "vcodec" => Some(ordered_regex_score(f.vcodec.as_deref(), VCODEC_ORDER)),
            "acodec" => Some(ordered_regex_score(f.acodec.as_deref(), ACODEC_ORDER)),
            "hdr" => Some(ordered_regex_score(f.dynamic_range.as_deref(), HDR_ORDER)),
            "proto" => Some(ordered_regex_score(f.protocol.as_deref(), PROTO_ORDER)),
            "vext" => {
                let order = if self.prefer_free_formats {
                    VEXT_FREE_ORDER
                } else {
                    VEXT_ORDER
                };
                Some(ordered_exact_score(Some(f.video_ext()), order))
            }
            "aext" => {
                let order = if self.prefer_free_formats {
                    AEXT_FREE_ORDER
                } else {
                    AEXT_ORDER
                };
                Some(ordered_regex_score(Some(f.audio_ext()), order))
            }
            _ => None,
        }
    }
}

fn compare_with_limit(a: f64, b: f64, limit: f64, closest: bool) -> Ordering {
    if closest {
        // Closer to limit is better (greater)
        let da = (a - limit).abs();
        let db = (b - limit).abs();
        db.partial_cmp(&da).unwrap_or(Ordering::Equal)
    } else {
        // Values <= limit are preferred over values > limit.
        // Within <= limit, larger is better; within > limit, smaller is better.
        let a_le = a <= limit;
        let b_le = b <= limit;
        match (a_le, b_le) {
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (true, true) => a.partial_cmp(&b).unwrap_or(Ordering::Equal),
            (false, false) => b.partial_cmp(&a).unwrap_or(Ordering::Equal),
        }
    }
}

fn ordered_regex_score(val: Option<&str>, order: &[&str]) -> f64 {
    let lower = val.map(|s| s.to_ascii_lowercase());
    let len = order.len() as f64;
    let empty_pos = order
        .iter()
        .position(|p| p.is_empty())
        .unwrap_or(order.len() + 1) as f64;

    match lower.as_deref() {
        None => {
            let pos = order
                .iter()
                .position(|p| *p == "none")
                .map(|i| i as f64)
                .unwrap_or(empty_pos);
            len - pos
        }
        Some(v) => {
            for (i, pat) in order.iter().enumerate() {
                if pat.is_empty() {
                    continue;
                }
                if let Ok(re) = Regex::new(pat)
                    && re.is_match(v)
                {
                    return len - (i as f64);
                }
            }
            len - empty_pos
        }
    }
}

fn ordered_exact_score(val: Option<&str>, order: &[&str]) -> f64 {
    let lower = val.map(|s| s.to_ascii_lowercase());
    let len = order.len() as f64;
    let empty_pos = order
        .iter()
        .position(|p| p.is_empty())
        .unwrap_or(order.len() + 1) as f64;
    let pos = match lower.as_deref() {
        Some(v) => order
            .iter()
            .position(|&p| p == v)
            .map(|i| i as f64)
            .unwrap_or(empty_pos),
        None => empty_pos,
    };
    len - pos
}

struct ParsedSortItem {
    field: String,
    reverse: bool,
    limit: SortLimit,
}

fn expand_sort_item(item: &str) -> Result<Vec<ParsedSortItem>, ExtractorError> {
    let re =
        Regex::new(r"^\s*(?P<rev>\+)?(?P<field>[a-zA-Z0-9_]+)(?:(?P<sep>[~:])(?P<limit>.*))?\s*$")
            .map_err(|e| ExtractorError::InvalidFormatSort(e.to_string()))?;

    let caps = re
        .captures(item)
        .ok_or_else(|| ExtractorError::InvalidFormatSort(format!("Invalid sort spec: {item}")))?;

    let reverse = caps.name("rev").is_some();
    let field = caps["field"].to_ascii_lowercase();
    let sep = caps.name("sep").map(|m| m.as_str());
    let limit_str = caps.name("limit").map(|m| m.as_str()).unwrap_or("");
    let closest = sep == Some("~");

    if field == "ext" {
        let mut parts = limit_str.splitn(2, ':');
        let vlim = parts.next().unwrap_or("");
        let alim = parts.next().unwrap_or("");
        return Ok(vec![
            ParsedSortItem {
                field: "vext".to_owned(),
                reverse,
                limit: parse_sort_limit("vext", vlim, closest)?,
            },
            ParsedSortItem {
                field: "aext".to_owned(),
                reverse,
                limit: parse_sort_limit("aext", alim, closest)?,
            },
        ]);
    }
    if field == "codec" {
        let mut parts = limit_str.splitn(2, ':');
        let vlim = parts.next().unwrap_or("");
        let alim = parts.next().unwrap_or("");
        return Ok(vec![
            ParsedSortItem {
                field: "vcodec".to_owned(),
                reverse,
                limit: parse_sort_limit("vcodec", vlim, closest)?,
            },
            ParsedSortItem {
                field: "acodec".to_owned(),
                reverse,
                limit: parse_sort_limit("acodec", alim, closest)?,
            },
        ]);
    }

    let canonical = canonical_sort_field(&field);
    let limit = if sep.is_some() && !limit_str.is_empty() {
        parse_sort_limit(&canonical, limit_str, closest)?
    } else {
        SortLimit::None
    };

    Ok(vec![ParsedSortItem {
        field: canonical,
        reverse,
        limit,
    }])
}

fn parse_sort_limit(
    field: &str,
    limit_str: &str,
    closest: bool,
) -> Result<SortLimit, ExtractorError> {
    if limit_str.is_empty() {
        return Ok(SortLimit::None);
    }
    match field {
        "vcodec" => Ok(SortLimit::OrderScore {
            score: ordered_regex_score(Some(limit_str), VCODEC_ORDER),
            closest,
        }),
        "acodec" => Ok(SortLimit::OrderScore {
            score: ordered_regex_score(Some(limit_str), ACODEC_ORDER),
            closest,
        }),
        "hdr" => Ok(SortLimit::OrderScore {
            score: ordered_regex_score(Some(limit_str), HDR_ORDER),
            closest,
        }),
        "proto" => Ok(SortLimit::OrderScore {
            score: ordered_regex_score(Some(limit_str), PROTO_ORDER),
            closest,
        }),
        "vext" => Ok(SortLimit::OrderScore {
            score: ordered_exact_score(Some(&limit_str.to_ascii_lowercase()), VEXT_ORDER),
            closest,
        }),
        "aext" => Ok(SortLimit::OrderScore {
            score: ordered_regex_score(Some(limit_str), AEXT_ORDER),
            closest,
        }),
        "size" | "filesize" | "fs_approx" => {
            let bytes = parse_filesize(limit_str).ok_or_else(|| {
                ExtractorError::InvalidFormatSort(format!("Invalid byte limit '{limit_str}'"))
            })?;
            Ok(SortLimit::Number {
                value: bytes as f64,
                closest,
            })
        }
        "id" => Ok(SortLimit::Text(limit_str.to_owned())),
        _ => {
            let num: f64 = limit_str.parse().map_err(|_| {
                ExtractorError::InvalidFormatSort(format!(
                    "Invalid numeric limit '{limit_str}' for field '{field}'"
                ))
            })?;
            Ok(SortLimit::Number {
                value: num,
                closest,
            })
        }
    }
}

fn canonical_sort_field(field: &str) -> String {
    match field {
        "format_id" => "id",
        "preference" | "extractor" | "extractor_preference" => "ie_pref",
        "language_preference" => "lang",
        "source_preference" => "source",
        "protocol" => "proto",
        "filesize_approx" => "fs_approx",
        "audio_channels" => "channels",
        "dimension" | "resolution" => "res",
        "extension" => "ext",
        "bitrate" => "br",
        "total_bitrate" => "tbr",
        "video_bitrate" => "vbr",
        "audio_bitrate" => "abr",
        "framerate" => "fps",
        "filesize_estimate" => "size",
        "samplerate" => "asr",
        "video_ext" => "vext",
        "audio_ext" => "aext",
        "video_codec" => "vcodec",
        "audio_codec" => "acodec",
        "video" | "has_video" => "hasvid",
        "audio" | "has_audio" => "hasaud",
        other => other,
    }
    .to_owned()
}

// ---------------------------------------------------------------------------
// FormatSelector (-f)
// ---------------------------------------------------------------------------

const AUDIO_EXTS: &[&str] = &["aac", "flac", "mp3", "m4a", "opus", "vorbis", "wav", "ogg"];
const VIDEO_EXTS: &[&str] = &["3gp", "flv", "mp4", "webm"];
const STORYBOARD_EXTS: &[&str] = &["mhtml"];

#[derive(Debug, Clone)]
enum SelectorNode {
    Sequence(Vec<SelectorNode>),
    PickFirst(Box<SelectorNode>, Box<SelectorNode>),
    Merge(Box<SelectorNode>, Box<SelectorNode>),
    Group(Vec<SelectorNode>, Vec<FormatFilter>),
    Single {
        spec: String,
        filters: Vec<FormatFilter>,
    },
}

#[derive(Debug, Clone)]
enum NumOp {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

#[derive(Debug, Clone)]
enum StrOp {
    Eq,
    StartsWith,
    EndsWith,
    Contains,
    Regex(Regex),
}

#[derive(Debug, Clone)]
enum FilterKind {
    Numeric {
        op: NumOp,
        value: f64,
    },
    String {
        op: StrOp,
        value: String,
        negate: bool,
    },
}

#[derive(Debug, Clone)]
struct FormatFilter {
    key: String,
    none_inclusive: bool,
    kind: FilterKind,
}

/// Parsed `yt-dlp` `-f` format selector expression.
#[derive(Debug, Clone)]
pub struct FormatSelector {
    root: SelectorNode,
}

impl FormatSelector {
    /// Parse a `-f` format specification (e.g. `"bv*+ba/b"`, `"bestvideo[ext=mp4]+bestaudio/best"`).
    pub fn parse(spec: &str) -> Result<Self, ExtractorError> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return Err(ExtractorError::InvalidFormatSpec(
                "Format specification cannot be empty".to_owned(),
            ));
        }
        let tokens = tokenize_format_spec(trimmed)?;
        let mut pos = 0;
        let nodes = parse_sequence(&tokens, &mut pos, false)?;
        if pos != tokens.len() {
            return Err(ExtractorError::InvalidFormatSpec(format!(
                "Unexpected trailing token in '{trimmed}'"
            )));
        }
        let root = if nodes.len() == 1 {
            nodes
                .into_iter()
                .next()
                .ok_or_else(|| ExtractorError::InvalidFormatSpec("Empty selector".to_owned()))?
        } else {
            SelectorNode::Sequence(nodes)
        };
        Ok(Self { root })
    }

    /// Select formats from a slice already sorted worst-to-best (e.g. via [`FormatSort::sort_formats`]).
    pub fn select(&self, formats: &[Format], incomplete_formats: bool) -> Vec<Format> {
        let has_merged = formats.iter().any(|f| f.has_video() && f.has_audio());
        eval_node(&self.root, formats, incomplete_formats, has_merged)
    }

    /// Sort `formats` using `sort` (or default `FormatSort` if `None`) and then select.
    pub fn select_sorted(
        &self,
        formats: &[Format],
        sort: Option<&FormatSort>,
        incomplete_formats: bool,
    ) -> Vec<Format> {
        let mut sorted = formats.to_vec();
        match sort {
            Some(s) => s.sort_formats(&mut sorted),
            None => FormatSort::default().sort_formats(&mut sorted),
        }
        self.select(&sorted, incomplete_formats)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Atom(String),
    Filter(String),
    Plus,
    Slash,
    Comma,
    LParen,
    RParen,
}

fn tokenize_format_spec(input: &str) -> Result<Vec<Tok>, ExtractorError> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        match c {
            '+' => {
                tokens.push(Tok::Plus);
                i += 1;
            }
            '/' => {
                tokens.push(Tok::Slash);
                i += 1;
            }
            ',' => {
                tokens.push(Tok::Comma);
                i += 1;
            }
            '(' => {
                tokens.push(Tok::LParen);
                i += 1;
            }
            ')' => {
                tokens.push(Tok::RParen);
                i += 1;
            }
            '[' => {
                i += 1;
                let start = i;
                let mut quote: Option<char> = None;
                let mut escaped = false;
                while i < chars.len() {
                    let ch = chars[i];
                    if escaped {
                        escaped = false;
                        i += 1;
                        continue;
                    }
                    if ch == '\\' {
                        escaped = true;
                        i += 1;
                        continue;
                    }
                    if let Some(q) = quote {
                        if ch == q {
                            quote = None;
                        }
                        i += 1;
                        continue;
                    }
                    if ch == '"' || ch == '\'' {
                        quote = Some(ch);
                        i += 1;
                        continue;
                    }
                    if ch == ']' {
                        break;
                    }
                    i += 1;
                }
                if i >= chars.len() || chars[i] != ']' {
                    return Err(ExtractorError::InvalidFormatSpec(
                        "Unclosed '[' in format specification".to_owned(),
                    ));
                }
                let inner: String = chars[start..i].iter().collect();
                tokens.push(Tok::Filter(inner));
                i += 1;
            }
            ']' => {
                return Err(ExtractorError::InvalidFormatSpec(
                    "Unexpected ']' in format specification".to_owned(),
                ));
            }
            _ => {
                let start = i;
                while i < chars.len() {
                    let ch = chars[i];
                    if ch.is_whitespace() || matches!(ch, '+' | '/' | ',' | '(' | ')' | '[' | ']') {
                        break;
                    }
                    i += 1;
                }
                let atom: String = chars[start..i].iter().collect();
                tokens.push(Tok::Atom(atom));
            }
        }
    }

    Ok(tokens)
}

fn parse_sequence(
    tokens: &[Tok],
    pos: &mut usize,
    in_group: bool,
) -> Result<Vec<SelectorNode>, ExtractorError> {
    let mut items = Vec::new();
    loop {
        if *pos >= tokens.len() {
            if in_group {
                return Err(ExtractorError::InvalidFormatSpec(
                    "Unclosed '(' in format specification".to_owned(),
                ));
            }
            break;
        }
        if matches!(tokens.get(*pos), Some(Tok::RParen)) {
            if in_group {
                *pos += 1;
                break;
            }
            return Err(ExtractorError::InvalidFormatSpec(
                "Unexpected ')' in format specification".to_owned(),
            ));
        }

        items.push(parse_pickfirst(tokens, pos)?);

        if matches!(tokens.get(*pos), Some(Tok::Comma)) {
            *pos += 1;
            if *pos >= tokens.len() || matches!(tokens.get(*pos), Some(Tok::RParen | Tok::Comma)) {
                return Err(ExtractorError::InvalidFormatSpec(
                    "',' must be followed by a format selector".to_owned(),
                ));
            }
        } else if matches!(tokens.get(*pos), Some(Tok::RParen)) {
            if in_group {
                *pos += 1;
                break;
            }
            return Err(ExtractorError::InvalidFormatSpec(
                "Unexpected ')' in format specification".to_owned(),
            ));
        } else {
            break;
        }
    }
    Ok(items)
}

fn parse_pickfirst(tokens: &[Tok], pos: &mut usize) -> Result<SelectorNode, ExtractorError> {
    let mut left = parse_merge(tokens, pos)?;
    while matches!(tokens.get(*pos), Some(Tok::Slash)) {
        *pos += 1;
        let right = parse_merge(tokens, pos)?;
        left = SelectorNode::PickFirst(Box::new(left), Box::new(right));
    }
    Ok(left)
}

fn parse_merge(tokens: &[Tok], pos: &mut usize) -> Result<SelectorNode, ExtractorError> {
    let mut left = parse_primary(tokens, pos)?;
    while matches!(tokens.get(*pos), Some(Tok::Plus)) {
        *pos += 1;
        let right = parse_primary(tokens, pos)?;
        left = SelectorNode::Merge(Box::new(left), Box::new(right));
    }
    Ok(left)
}

fn parse_primary(tokens: &[Tok], pos: &mut usize) -> Result<SelectorNode, ExtractorError> {
    match tokens.get(*pos) {
        Some(Tok::LParen) => {
            *pos += 1;
            let group = parse_sequence(tokens, pos, true)?;
            let filters = parse_trailing_filters(tokens, pos)?;
            Ok(SelectorNode::Group(group, filters))
        }
        Some(Tok::Atom(spec)) => {
            let spec = spec.clone();
            *pos += 1;
            let filters = parse_trailing_filters(tokens, pos)?;
            Ok(SelectorNode::Single { spec, filters })
        }
        Some(Tok::Filter(_)) => {
            // Standalone `[ext=mp4]` implies `best[ext=mp4]`
            let filters = parse_trailing_filters(tokens, pos)?;
            Ok(SelectorNode::Single {
                spec: "best".to_owned(),
                filters,
            })
        }
        other => Err(ExtractorError::InvalidFormatSpec(format!(
            "Expected format selector, found {other:?}"
        ))),
    }
}

fn parse_trailing_filters(
    tokens: &[Tok],
    pos: &mut usize,
) -> Result<Vec<FormatFilter>, ExtractorError> {
    let mut filters = Vec::new();
    while let Some(Tok::Filter(raw)) = tokens.get(*pos) {
        filters.push(parse_filter(raw)?);
        *pos += 1;
    }
    Ok(filters)
}

fn parse_filter(raw: &str) -> Result<FormatFilter, ExtractorError> {
    // Try numeric comparison first: key <op> [?] value
    let num_re = Regex::new(
        r"^\s*(?P<key>[\w.-]+)\s*(?P<op><=|>=|!=|<|>|=)(?P<none>\s*\?)?\s*(?P<val>[0-9]+(?:\.[0-9]+)?(?:[kKmMgGtTpP]i?[bB]?)?)\s*$",
    )
    .map_err(|e| ExtractorError::InvalidFormatSpec(e.to_string()))?;

    if let Some(caps) = num_re.captures(raw) {
        let key = caps["key"].to_owned();
        let none_inclusive = caps.name("none").is_some();
        let op = match &caps["op"] {
            "<" => NumOp::Lt,
            "<=" => NumOp::Le,
            ">" => NumOp::Gt,
            ">=" => NumOp::Ge,
            "=" => NumOp::Eq,
            "!=" => NumOp::Ne,
            other => {
                return Err(ExtractorError::InvalidFormatSpec(format!(
                    "Unknown operator '{other}'"
                )));
            }
        };
        let val_str = &caps["val"];
        let value = if let Ok(v) = val_str.parse::<f64>() {
            v
        } else if let Some(bytes) = parse_filesize(val_str) {
            bytes as f64
        } else {
            return Err(ExtractorError::InvalidFormatSpec(format!(
                "Invalid numeric filter value '{val_str}'"
            )));
        };
        return Ok(FormatFilter {
            key,
            none_inclusive,
            kind: FilterKind::Numeric { op, value },
        });
    }

    // String comparison: key [!] (=|^=|$=|*=|~=) [?] ["']value["']
    let str_re = Regex::new(
        r#"^\s*(?P<key>[a-zA-Z0-9._-]+)\s*(?P<neg>!\s*)?(?P<op>\^=|\$=|\*=|~=|=)\s*(?P<none>\?\s*)?(?P<val>.+?)\s*$"#,
    )
    .map_err(|e| ExtractorError::InvalidFormatSpec(e.to_string()))?;

    if let Some(caps) = str_re.captures(raw) {
        let key = caps["key"].to_owned();
        let negate = caps.name("neg").is_some();
        let none_inclusive = caps.name("none").is_some();
        let raw_val = caps["val"].trim();
        let unquoted = strip_matching_quotes(raw_val);
        let op = match &caps["op"] {
            "=" => StrOp::Eq,
            "^=" => StrOp::StartsWith,
            "$=" => StrOp::EndsWith,
            "*=" => StrOp::Contains,
            "~=" => {
                let re = Regex::new(&unquoted).map_err(|e| {
                    ExtractorError::InvalidFormatSpec(format!("Invalid regex '{unquoted}': {e}"))
                })?;
                StrOp::Regex(re)
            }
            other => {
                return Err(ExtractorError::InvalidFormatSpec(format!(
                    "Unknown string operator '{other}'"
                )));
            }
        };
        return Ok(FormatFilter {
            key,
            none_inclusive,
            kind: FilterKind::String {
                op,
                value: unquoted,
                negate,
            },
        });
    }

    Err(ExtractorError::InvalidFormatSpec(format!(
        "Invalid filter specification '[{raw}]'"
    )))
}

fn strip_matching_quotes(s: &str) -> String {
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        return s[1..s.len() - 1]
            .replace(r#"\"#, r#"""#)
            .replace(r"\'", "'")
            .replace(r"\\", r"\");
    }
    s.to_owned()
}

fn eval_node(
    node: &SelectorNode,
    formats: &[Format],
    incomplete_formats: bool,
    has_merged: bool,
) -> Vec<Format> {
    match node {
        SelectorNode::Sequence(items) => {
            let mut out = Vec::new();
            for item in items {
                out.extend(eval_node(item, formats, incomplete_formats, has_merged));
            }
            out
        }
        SelectorNode::PickFirst(a, b) => {
            let picked = eval_node(a, formats, incomplete_formats, has_merged);
            if !picked.is_empty() {
                picked
            } else {
                eval_node(b, formats, incomplete_formats, has_merged)
            }
        }
        SelectorNode::Merge(a, b) => {
            let left = eval_node(a, formats, incomplete_formats, has_merged);
            let right = eval_node(b, formats, incomplete_formats, has_merged);
            let mut out = Vec::new();
            for l in &left {
                for r in &right {
                    out.push(merge_formats(l, r));
                }
            }
            out
        }
        SelectorNode::Group(items, filters) => {
            let filtered: Vec<Format> = formats
                .iter()
                .filter(|f| filters.iter().all(|flt| flt.matches(f)))
                .cloned()
                .collect();
            let mut out = Vec::new();
            for item in items {
                out.extend(eval_node(item, &filtered, incomplete_formats, has_merged));
            }
            out
        }
        SelectorNode::Single { spec, filters } => {
            let filtered: Vec<Format> = formats
                .iter()
                .filter(|f| filters.iter().all(|flt| flt.matches(f)))
                .cloned()
                .collect();
            eval_single(spec, &filtered, incomplete_formats, has_merged)
        }
    }
}

fn eval_single(
    spec: &str,
    formats: &[Format],
    incomplete_formats: bool,
    has_merged: bool,
) -> Vec<Format> {
    if spec == "all" {
        return formats.iter().rev().cloned().collect();
    }
    if spec == "mergeall" {
        let playable: Vec<Format> = formats
            .iter()
            .filter(|f| f.has_video() || f.has_audio())
            .cloned()
            .collect();
        let mut iter = playable.into_iter().rev();
        if let Some(first) = iter.next() {
            let merged = iter.fold(first, |acc, f| merge_formats(&acc, &f));
            return vec![merged];
        }
        return Vec::new();
    }

    let bw_re = Regex::new(
        r"^(?P<bw>best|worst|b|w)(?P<type>video|audio|v|a)?(?P<mod>\*)?(?:\.(?P<n>[1-9]\d*))?$",
    );

    if let Ok(re) = bw_re
        && let Some(caps) = re.captures(spec)
    {
        let idx: usize = caps
            .name("n")
            .and_then(|m| m.as_str().parse().ok())
            .unwrap_or(1);
        let reverse = caps["bw"].starts_with('b');
        let ftype = caps.name("type").map(|m| &m.as_str()[..1]);
        let modified = caps.name("mod").is_some();
        let format_fallback = ftype.is_none() && !modified;

        let mut matches: Vec<Format> = formats
            .iter()
            .filter(|f| {
                let playable = f.has_video() || f.has_audio();
                if !playable {
                    return false;
                }
                match (ftype, modified) {
                    (Some("v"), true) => f.has_video(),
                    (Some("a"), true) => f.has_audio(),
                    (Some("v"), false) => f.has_video() && !f.has_audio(),
                    (Some("a"), false) => f.has_audio() && !f.has_video(),
                    (None, false) => f.has_video() && f.has_audio(),
                    (None, true) => true,
                    _ => false,
                }
            })
            .cloned()
            .collect();

        if matches.is_empty() && format_fallback && incomplete_formats {
            matches = formats
                .iter()
                .filter(|f| f.has_video() || f.has_audio())
                .cloned()
                .collect();
        }

        return pick_nth(&matches, idx, reverse);
    }

    // Extension shortcuts or exact format_id
    let mut matches: Vec<Format> = if AUDIO_EXTS.contains(&spec) {
        formats
            .iter()
            .filter(|f| f.ext == spec && f.has_audio())
            .cloned()
            .collect()
    } else if VIDEO_EXTS.contains(&spec) {
        let mut m: Vec<Format> = formats
            .iter()
            .filter(|f| f.ext == spec && f.has_video() && f.has_audio())
            .cloned()
            .collect();
        if m.is_empty() && !has_merged {
            m = formats
                .iter()
                .filter(|f| f.ext == spec && f.has_video())
                .cloned()
                .collect();
        }
        m
    } else if STORYBOARD_EXTS.contains(&spec) {
        formats
            .iter()
            .filter(|f| f.ext == spec && !f.has_video() && !f.has_audio())
            .cloned()
            .collect()
    } else {
        formats
            .iter()
            .filter(|f| f.format_id == spec)
            .cloned()
            .collect()
    };

    if matches.is_empty() && !AUDIO_EXTS.contains(&spec) && !VIDEO_EXTS.contains(&spec) {
        return Vec::new();
    }
    // Default for id/ext is best (reverse=true, idx=1)
    if reverse_default_needed(&matches) {
        pick_nth(&matches, 1, true)
    } else {
        matches.truncate(1);
        matches
    }
}

fn reverse_default_needed(matches: &[Format]) -> bool {
    !matches.is_empty()
}

fn pick_nth(matches: &[Format], idx_1based: usize, reverse: bool) -> Vec<Format> {
    if idx_1based == 0 || idx_1based > matches.len() {
        return Vec::new();
    }
    let pos = if reverse {
        matches.len() - idx_1based
    } else {
        idx_1based - 1
    };
    vec![matches[pos].clone()]
}

impl FormatFilter {
    fn matches(&self, f: &Format) -> bool {
        match &self.kind {
            FilterKind::Numeric { op, value } => {
                let Some(actual) = get_numeric_field(f, &self.key) else {
                    return self.none_inclusive;
                };
                match op {
                    NumOp::Lt => actual < *value,
                    NumOp::Le => actual <= *value,
                    NumOp::Gt => actual > *value,
                    NumOp::Ge => actual >= *value,
                    NumOp::Eq => (actual - *value).abs() < f64::EPSILON,
                    NumOp::Ne => (actual - *value).abs() >= f64::EPSILON,
                }
            }
            FilterKind::String { op, value, negate } => {
                let Some(actual) = get_string_field(f, &self.key) else {
                    return self.none_inclusive;
                };
                let matched = match op {
                    StrOp::Eq => actual == value,
                    StrOp::StartsWith => actual.starts_with(value.as_str()),
                    StrOp::EndsWith => actual.ends_with(value.as_str()),
                    StrOp::Contains => actual.contains(value.as_str()),
                    StrOp::Regex(re) => re.is_match(actual),
                };
                if *negate { !matched } else { matched }
            }
        }
    }
}

fn get_numeric_field(f: &Format, key: &str) -> Option<f64> {
    match key {
        "width" => f.width.map(f64::from),
        "height" => f.height.map(f64::from),
        "fps" => f.fps,
        "tbr" => f.tbr,
        "vbr" => f.vbr,
        "abr" => f.abr,
        "asr" => f.asr.map(f64::from),
        "audio_channels" | "channels" => f.audio_channels.map(f64::from),
        "filesize" => f.filesize.map(|v| v as f64),
        "filesize_approx" | "fs_approx" => f.filesize_approx.map(|v| v as f64),
        "quality" => f.quality,
        "preference" => f.preference.map(f64::from),
        "source_preference" => f.source_preference.map(f64::from),
        "language_preference" => f.language_preference.map(f64::from),
        _ => None,
    }
}

fn get_string_field<'a>(f: &'a Format, key: &str) -> Option<&'a str> {
    match key {
        "format_id" | "id" => Some(&f.format_id),
        "ext" => Some(&f.ext),
        "video_ext" | "vext" => Some(f.video_ext()),
        "audio_ext" | "aext" => Some(f.audio_ext()),
        "vcodec" => f.vcodec.as_deref(),
        "acodec" => f.acodec.as_deref(),
        "format_note" => f.format_note.as_deref(),
        "protocol" | "proto" => f.protocol.as_deref(),
        "dynamic_range" | "hdr" => f.dynamic_range.as_deref(),
        "language" | "lang" => f.language.as_deref(),
        "container" => f.container.as_deref(),
        "url" => Some(&f.url),
        _ => None,
    }
}

fn merge_formats(f1: &Format, f2: &Format) -> Format {
    let mut parts: Vec<Format> = Vec::new();
    if f1.requested_formats.is_empty() {
        parts.push(f1.clone());
    } else {
        parts.extend(f1.requested_formats.iter().cloned());
    }
    if f2.requested_formats.is_empty() {
        parts.push(f2.clone());
    } else {
        parts.extend(f2.requested_formats.iter().cloned());
    }

    // Deduplicate: keep at most one video stream and one audio stream
    let mut filtered = Vec::new();
    let mut got_video = false;
    let mut got_audio = false;
    for p in parts {
        if !p.has_video() && !p.has_audio() {
            continue;
        }
        let mut keep = false;
        if p.has_video() && !got_video {
            got_video = true;
            keep = true;
        }
        if p.has_audio() && !got_audio {
            got_audio = true;
            keep = true;
        }
        if keep {
            filtered.push(p);
        }
    }

    if filtered.len() == 1 {
        return filtered.into_iter().next().unwrap_or_else(|| f1.clone());
    }
    if filtered.is_empty() {
        return f1.clone();
    }

    let video_fmts: Vec<&Format> = filtered.iter().filter(|f| f.has_video()).collect();
    let audio_fmts: Vec<&Format> = filtered.iter().filter(|f| f.has_audio()).collect();

    let only_video = if video_fmts.len() == 1 {
        Some(video_fmts[0])
    } else {
        None
    };
    let only_audio = if audio_fmts.len() == 1 {
        Some(audio_fmts[0])
    } else {
        None
    };

    let ext = compatible_merged_ext(&video_fmts, &audio_fmts);
    let format_id = filtered
        .iter()
        .map(|f| f.format_id.as_str())
        .collect::<Vec<_>>()
        .join("+");
    let protocol = filtered
        .iter()
        .filter_map(|f| f.protocol.as_deref())
        .collect::<Vec<_>>()
        .join("+");
    let filesize_sum: u64 = filtered.iter().filter_map(|f| f.effective_size()).sum();
    let tbr_sum: f64 = filtered.iter().filter_map(|f| f.effective_br()).sum();

    Format {
        format_id,
        url: only_video
            .map(|v| v.url.clone())
            .unwrap_or_else(|| filtered[0].url.clone()),
        ext,
        protocol: if protocol.is_empty() {
            None
        } else {
            Some(protocol)
        },
        filesize_approx: if filesize_sum > 0 {
            Some(filesize_sum)
        } else {
            None
        },
        tbr: if tbr_sum > 0.0 { Some(tbr_sum) } else { None },
        width: only_video.and_then(|v| v.width),
        height: only_video.and_then(|v| v.height),
        fps: only_video.and_then(|v| v.fps),
        dynamic_range: only_video.and_then(|v| v.dynamic_range.clone()),
        vcodec: only_video.and_then(|v| v.vcodec.clone()),
        vbr: only_video.and_then(|v| v.vbr),
        acodec: only_audio.and_then(|a| a.acodec.clone()),
        abr: only_audio.and_then(|a| a.abr),
        asr: only_audio.and_then(|a| a.asr),
        audio_channels: only_audio.and_then(|a| a.audio_channels),
        requested_formats: filtered,
        ..Format::default()
    }
}

fn compatible_merged_ext(video_fmts: &[&Format], audio_fmts: &[&Format]) -> String {
    let vext = video_fmts.first().map(|f| f.ext.as_str()).unwrap_or("");
    let aext = audio_fmts.first().map(|f| f.ext.as_str()).unwrap_or("");
    match (vext, aext) {
        ("mp4", "m4a" | "mp4" | "aac") | ("mov", "m4a" | "mov") => "mp4".to_owned(),
        ("webm", "webm" | "opus" | "ogg") => "webm".to_owned(),
        (v, "") if !v.is_empty() => v.to_owned(),
        ("", a) if !a.is_empty() => a.to_owned(),
        _ => "mkv".to_owned(),
    }
}

/// Parse a human-readable filesize like `"50M"`, `"1.5GiB"`, `"100KB"`.
pub fn parse_filesize(s: &str) -> Option<u64> {
    let re = Regex::new(r"^\s*(?P<num>[0-9]+(?:\.[0-9]+)?)\s*(?P<unit>[kKmMgGtTpP]i?[bB]?)?\s*$")
        .ok()?;
    let caps = re.captures(s)?;
    let num: f64 = caps["num"].parse().ok()?;
    let unit = caps.name("unit").map(|m| m.as_str().to_ascii_lowercase());
    let mult: f64 = match unit.as_deref() {
        None | Some("") | Some("b") => 1.0,
        Some("k" | "kb") => 1_000.0,
        Some("ki" | "kib") => 1_024.0,
        Some("m" | "mb") => 1_000_000.0,
        Some("mi" | "mib") => 1_048_576.0,
        Some("g" | "gb") => 1_000_000_000.0,
        Some("gi" | "gib") => 1_073_741_824.0,
        Some("t" | "tb") => 1_000_000_000_000.0,
        Some("ti" | "tib") => 1_099_511_627_776.0,
        Some("p" | "pb") => 1_000_000_000_000_000.0,
        Some("pi" | "pib") => 1_125_899_906_842_624.0,
        _ => return None,
    };
    Some((num * mult) as u64)
}
