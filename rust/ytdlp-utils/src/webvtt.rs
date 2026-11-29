//! WebVTT fragment parser matching `yt_dlp/webvtt.py`.

use std::fmt::{self, Write as FmtWrite};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::format::timetuple_from_msec;

/// Error returned when parsing a WebVTT fragment fails.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("Parse error at position {pos} (near {snippet:?})")]
pub struct ParseError {
    pub pos: usize,
    pub snippet: String,
}

static TS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:([0-9]+):)?([0-9]{2}):([0-9]{2})\.([0-9]{3})?").expect("valid static regex")
});

static MAGIC_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\ufeff?WEBVTT([ \t][^\r\n]*)?(?:\r\n|[\r\n])").expect("valid static regex")
});

static NL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\r\n|[\r\n]|$)").expect("valid static regex"));

static BLANK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\r\n|[\r\n])+").expect("valid static regex"));

static TSMAP_MPEGTS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^MPEGTS:([0-9]+)").expect("valid static regex"));

static TSMAP_SEP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[ \t]*,[ \t]*").expect("valid static regex"));

static ARROW_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[ \t]+-->[ \t]+").expect("valid static regex"));

static LINE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([^\r\n]+)(?:\r\n|[\r\n])").expect("valid static regex"));

static PAYLOAD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[^\r\n]+(?:\r\n|[\r\n])?").expect("valid static regex"));

struct Parser<'a> {
    data: &'a str,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn new(data: &'a str) -> Self {
        Self { data, pos: 0 }
    }

    fn rest(&self) -> &'a str {
        &self.data[self.pos..]
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.data.len()
    }

    fn error(&self) -> ParseError {
        let rest = self.rest();
        let end = rest
            .char_indices()
            .nth(100)
            .map_or(rest.len(), |(idx, _)| idx);
        ParseError {
            pos: self.pos,
            snippet: rest[..end].to_string(),
        }
    }

    fn consume_str(&mut self, lit: &str) -> bool {
        if self.rest().starts_with(lit) {
            self.pos += lit.len();
            true
        } else {
            false
        }
    }

    fn consume_re(&mut self, re: &Regex) -> Option<regex::Captures<'a>> {
        let caps = re.captures(self.rest())?;
        let full = caps.get(0)?;
        self.pos += full.end();
        Some(caps)
    }

    fn consume_ws(&mut self) {
        while let Some(b) = self.rest().as_bytes().first() {
            if *b == b' ' || *b == b'\t' {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    /// Consume a single line (`[^\r\n]+(?:\r\n|[\r\n])`) only if it does not contain `-->`.
    fn consume_non_arrow_line(&mut self) -> Option<&'a str> {
        let caps = LINE_RE.captures(self.rest())?;
        let line = caps.get(1)?.as_str();
        if line.contains("-->") {
            return None;
        }
        let full = caps.get(0)?;
        self.pos += full.end();
        Some(full.as_str())
    }
}

/// Parse a WebVTT timestamp into 90 kHz MPEG PES ticks.
pub fn parse_timestamp(ts: &str) -> Option<u64> {
    let caps = TS_RE.captures(ts)?;
    if caps.get(0)?.end() != ts.len() {
        return None;
    }
    let h: u64 = caps
        .get(1)
        .and_then(|m| m.as_str().parse().ok())
        .unwrap_or(0);
    let m: u64 = caps.get(2)?.as_str().parse().ok()?;
    let s: u64 = caps.get(3)?.as_str().parse().ok()?;
    let ms: u64 = caps
        .get(4)
        .and_then(|m| m.as_str().parse().ok())
        .unwrap_or(0);
    Some(90 * (h * 3_600_000 + m * 60_000 + s * 1_000 + ms))
}

fn consume_ts(p: &mut Parser<'_>) -> Option<u64> {
    let caps = TS_RE.captures(p.rest())?;
    let full = caps.get(0)?;
    let h: u64 = caps
        .get(1)
        .and_then(|m| m.as_str().parse().ok())
        .unwrap_or(0);
    let m: u64 = caps.get(2)?.as_str().parse().ok()?;
    let s: u64 = caps.get(3)?.as_str().parse().ok()?;
    let ms: u64 = caps
        .get(4)
        .and_then(|m| m.as_str().parse().ok())
        .unwrap_or(0);
    p.pos += full.end();
    Some(90 * (h * 3_600_000 + m * 60_000 + s * 1_000 + ms))
}

/// Format a 90 kHz MPEG PES tick timestamp as `HH:MM:SS.mmm`.
pub fn format_timestamp(ts: u64) -> String {
    let (h, m, s, ms) = timetuple_from_msec((ts + 45) / 90);
    format!("{h:02}:{m:02}:{s:02}.{ms:03}")
}

/// A parsed WebVTT block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Block {
    Magic(Magic),
    Style(StyleBlock),
    Region(RegionBlock),
    Comment(CommentBlock),
    Cue(CueBlock),
}

impl Block {
    /// Returns `true` if this block is a header block (`Magic`, `Style`, or `Region`).
    pub fn is_header(&self) -> bool {
        matches!(self, Self::Magic(_) | Self::Style(_) | Self::Region(_))
    }

    /// Write this block in WebVTT text format into `out`.
    pub fn write_into(&self, out: &mut dyn FmtWrite) -> fmt::Result {
        match self {
            Self::Magic(b) => b.write_into(out),
            Self::Style(b) => b.write_into(out),
            Self::Region(b) => b.write_into(out),
            Self::Comment(b) => b.write_into(out),
            Self::Cue(b) => b.write_into(out),
        }
    }
}

/// WebVTT `WEBVTT` magic header block with optional `X-TIMESTAMP-MAP` and metadata headers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Magic {
    pub extra: Option<String>,
    pub mpegts: Option<u64>,
    pub local: Option<u64>,
    pub meta: String,
}

impl Magic {
    fn parse_tsmap(p: &mut Parser<'_>) -> Result<(Option<u64>, Option<u64>), ParseError> {
        let mut local = None;
        let mut mpegts = None;
        loop {
            if p.consume_str("LOCAL:") {
                let ts = consume_ts(p).ok_or_else(|| p.error())?;
                local = Some(ts);
            } else if let Some(caps) = p.consume_re(&TSMAP_MPEGTS_RE) {
                let val = caps
                    .get(1)
                    .and_then(|m| m.as_str().parse::<u64>().ok())
                    .ok_or_else(|| p.error())?;
                mpegts = Some(val);
            } else {
                return Err(p.error());
            }

            if p.consume_re(&TSMAP_SEP_RE).is_some() {
                continue;
            }
            if p.consume_re(&NL_RE).is_some() {
                break;
            }
            return Err(p.error());
        }
        Ok((local, mpegts))
    }

    fn parse(p: &mut Parser<'_>) -> Result<Self, ParseError> {
        let saved = p.pos;
        let Some(caps) = p.consume_re(&MAGIC_RE) else {
            return Err(p.error());
        };
        let extra = caps.get(1).map(|m| m.as_str().to_string());
        let mut local = None;
        let mut mpegts = None;
        let mut meta = String::new();

        while p.consume_re(&NL_RE).is_none() {
            if p.consume_str("X-TIMESTAMP-MAP=") {
                match Self::parse_tsmap(p) {
                    Ok((l, m)) => {
                        local = l;
                        mpegts = m;
                        continue;
                    }
                    Err(e) => {
                        p.pos = saved;
                        return Err(e);
                    }
                }
            }
            if let Some(line) = p.consume_non_arrow_line() {
                // Metadata header must contain `:`
                if line.contains(':') {
                    meta.push_str(line);
                    continue;
                }
            }
            p.pos = saved;
            return Err(p.error());
        }

        Ok(Self {
            extra,
            mpegts,
            local,
            meta,
        })
    }

    pub fn write_into(&self, out: &mut dyn FmtWrite) -> fmt::Result {
        out.write_str("WEBVTT")?;
        if let Some(extra) = &self.extra {
            out.write_str(extra)?;
        }
        out.write_char('\n')?;
        if self.local.is_some_and(|v| v != 0) || self.mpegts.is_some_and(|v| v != 0) {
            out.write_str("X-TIMESTAMP-MAP=LOCAL:")?;
            out.write_str(&format_timestamp(self.local.unwrap_or(0)))?;
            out.write_str(",MPEGTS:")?;
            write!(out, "{}", self.mpegts.unwrap_or(0))?;
            out.write_char('\n')?;
        }
        if !self.meta.is_empty() {
            out.write_str(&self.meta)?;
        }
        out.write_char('\n')
    }
}

/// WebVTT `STYLE` header block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StyleBlock {
    pub raw: String,
}

impl StyleBlock {
    fn parse(p: &mut Parser<'_>) -> Option<Self> {
        let start = p.pos;
        if !p.consume_str("STYLE") {
            return None;
        }
        p.consume_ws();
        if p.consume_re(&NL_RE).is_none()
            || p.pos == start + 5
                && !p.rest().is_empty()
                && !p.data[start..].starts_with("STYLE\n")
                && !p.data[start..].starts_with("STYLE\r")
        {
            p.pos = start;
            return None;
        }
        while p.consume_non_arrow_line().is_some() {}
        if p.consume_re(&NL_RE).is_none() {
            p.pos = start;
            return None;
        }
        Some(Self {
            raw: p.data[start..p.pos].to_string(),
        })
    }

    pub fn write_into(&self, out: &mut dyn FmtWrite) -> fmt::Result {
        out.write_str(&self.raw)
    }
}

/// WebVTT `REGION` header block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionBlock {
    pub raw: String,
}

impl RegionBlock {
    fn parse(p: &mut Parser<'_>) -> Option<Self> {
        let start = p.pos;
        if !p.consume_str("REGION") {
            return None;
        }
        p.consume_ws();
        // REGION may have a newline immediately or settings lines
        let _ = p.consume_re(&NL_RE);
        while p.consume_non_arrow_line().is_some() {}
        if p.consume_re(&NL_RE).is_none() {
            p.pos = start;
            return None;
        }
        Some(Self {
            raw: p.data[start..p.pos].to_string(),
        })
    }

    pub fn write_into(&self, out: &mut dyn FmtWrite) -> fmt::Result {
        out.write_str(&self.raw)
    }
}

/// WebVTT `NOTE` comment block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommentBlock {
    pub raw: String,
}

impl CommentBlock {
    fn parse(p: &mut Parser<'_>) -> Option<Self> {
        let start = p.pos;
        if !p.consume_str("NOTE") {
            return None;
        }
        let next = p.rest().as_bytes().first().copied();
        if !matches!(next, Some(b' ' | b'\t' | b'\r' | b'\n')) {
            p.pos = start;
            return None;
        }
        while p.consume_non_arrow_line().is_some() {}
        if p.consume_re(&NL_RE).is_none() {
            p.pos = start;
            return None;
        }
        Some(Self {
            raw: p.data[start..p.pos].to_string(),
        })
    }

    pub fn write_into(&self, out: &mut dyn FmtWrite) -> fmt::Result {
        out.write_str(&self.raw)
    }
}

/// WebVTT subtitle cue block with 90 kHz start/end timestamps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CueBlock {
    pub id: Option<String>,
    pub start: u64,
    pub end: u64,
    pub text: String,
    pub settings: Option<String>,
}

impl CueBlock {
    fn parse(p: &mut Parser<'_>) -> Option<Self> {
        let saved = p.pos;

        let mut id = None;
        // Optional cue identifier line (only if the current position doesn't start with a timestamp arrow)
        if let Some(caps) = LINE_RE.captures(p.rest()) {
            let line = caps.get(1).map_or("", |m| m.as_str());
            if !line.contains("-->") {
                id = Some(line.to_string());
                p.pos += caps.get(0)?.end();
            }
        }

        let Some(start) = consume_ts(p) else {
            p.pos = saved;
            return None;
        };
        if p.consume_re(&ARROW_RE).is_none() {
            p.pos = saved;
            return None;
        }
        let Some(end) = consume_ts(p) else {
            p.pos = saved;
            return None;
        };

        let mut settings = None;
        // Optional settings after whitespace before newline
        if p.rest().starts_with(' ') || p.rest().starts_with('\t') {
            p.consume_ws();
            let rest = p.rest();
            let line_end = rest.find(['\r', '\n']).unwrap_or(rest.len());
            let s = rest[..line_end].trim_end_matches([' ', '\t']);
            if !s.is_empty() && !s.contains("-->") {
                settings = Some(s.to_string());
            }
            p.pos += line_end;
        }
        p.consume_ws();
        if p.consume_re(&NL_RE).is_none() {
            p.pos = saved;
            return None;
        }

        let mut text = String::new();
        while let Some(caps) = p.consume_re(&PAYLOAD_RE) {
            if let Some(m) = caps.get(0) {
                text.push_str(m.as_str());
            }
        }

        Some(Self {
            id,
            start,
            end,
            text,
            settings,
        })
    }

    pub fn write_into(&self, out: &mut dyn FmtWrite) -> fmt::Result {
        if let Some(id) = &self.id {
            out.write_str(id)?;
            out.write_char('\n')?;
        }
        out.write_str(&format_timestamp(self.start))?;
        out.write_str(" --> ")?;
        out.write_str(&format_timestamp(self.end))?;
        if let Some(settings) = &self.settings {
            out.write_char(' ')?;
            out.write_str(settings)?;
        }
        out.write_char('\n')?;
        out.write_str(&self.text)?;
        out.write_char('\n')
    }

    /// Returns `true` if `other` immediately follows `self` with identical text and settings.
    pub fn hinges(&self, other: &Self) -> bool {
        self.text == other.text
            && self.settings == other.settings
            && self.start <= self.end
            && self.end == other.start
            && other.start <= other.end
    }
}

/// Parse a WebVTT fragment into a sequence of [`Block`]s, matching `yt_dlp.webvtt.parse_fragment`.
pub fn parse_fragment(frag_content: &[u8]) -> Result<Vec<Block>, ParseError> {
    let text = std::str::from_utf8(frag_content).map_err(|e| ParseError {
        pos: e.valid_up_to(),
        snippet: "<invalid utf-8>".to_string(),
    })?;
    let mut parser = Parser::new(text);
    let mut blocks = Vec::new();

    blocks.push(Block::Magic(Magic::parse(&mut parser)?));

    // Header blocks
    while !parser.is_eof() {
        if parser.consume_re(&BLANK_RE).is_some() {
            continue;
        }
        if let Some(b) = RegionBlock::parse(&mut parser) {
            blocks.push(Block::Region(b));
            continue;
        }
        if let Some(b) = StyleBlock::parse(&mut parser) {
            blocks.push(Block::Style(b));
            continue;
        }
        if let Some(b) = CommentBlock::parse(&mut parser) {
            blocks.push(Block::Comment(b));
            continue;
        }
        break;
    }

    // Body blocks
    while !parser.is_eof() {
        if parser.consume_re(&BLANK_RE).is_some() {
            continue;
        }
        if let Some(b) = CommentBlock::parse(&mut parser) {
            blocks.push(Block::Comment(b));
            continue;
        }
        if let Some(b) = CueBlock::parse(&mut parser) {
            blocks.push(Block::Cue(b));
            continue;
        }
        return Err(parser.error());
    }

    Ok(blocks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_serialize_webvtt() {
        let vtt = b"\xef\xbb\xbfWEBVTT - Title\nX-TIMESTAMP-MAP=LOCAL:00:00:00.000,MPEGTS:90000\nKind: captions\n\nSTYLE\n::cue { color: white; }\n\nNOTE a comment\n\n1\n00:00:01.500 --> 00:00:03.000 align:start\nHello <b>world</b>!\n\n";
        let blocks = parse_fragment(vtt).expect("valid vtt");
        assert!(matches!(blocks[0], Block::Magic(_)));
        assert!(matches!(blocks[1], Block::Style(_)));
        assert!(matches!(blocks[2], Block::Comment(_)));
        assert!(matches!(blocks[3], Block::Cue(_)));

        if let Block::Cue(cue) = &blocks[3] {
            assert_eq!(cue.id.as_deref(), Some("1"));
            assert_eq!(cue.start, 1500 * 90);
            assert_eq!(cue.end, 3000 * 90);
            assert_eq!(cue.settings.as_deref(), Some("align:start"));
            assert_eq!(cue.text, "Hello <b>world</b>!\n");

            let json = serde_json::to_string(cue).expect("serialize cue");
            let roundtrip: CueBlock = serde_json::from_str(&json).expect("deserialize cue");
            assert_eq!(cue, &roundtrip);
        }

        let mut rendered = String::new();
        for b in &blocks {
            b.write_into(&mut rendered).expect("write");
        }
        assert!(rendered.contains("00:00:01.500 --> 00:00:03.000 align:start"));
    }

    #[test]
    fn malformed_webvtt_returns_parse_error() {
        let err = parse_fragment(b"NOT_WEBVTT\n\n").expect_err("should fail");
        assert_eq!(err.pos, 0);
    }
}
