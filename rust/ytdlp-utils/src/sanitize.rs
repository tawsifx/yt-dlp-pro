//! Filename, path, and file-opening sanitization helpers matching `yt_dlp/utils/_utils.py`.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;

/// Mapping of accented Latin characters to ASCII equivalents for restricted filename sanitization.
fn accent_replacement(c: char) -> Option<&'static str> {
    match c {
        'Â' | 'Ã' | 'Ä' | 'À' | 'Á' | 'Å' => Some("A"),
        'Æ' => Some("AE"),
        'Ç' => Some("C"),
        'È' | 'É' | 'Ê' | 'Ë' => Some("E"),
        'Ì' | 'Í' | 'Î' | 'Ï' => Some("I"),
        'Ð' => Some("D"),
        'Ñ' => Some("N"),
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ő' | 'Ø' => Some("O"),
        'Œ' => Some("OE"),
        'Ù' | 'Ú' | 'Û' | 'Ü' | 'Ű' => Some("U"),
        'Ý' => Some("Y"),
        'Þ' => Some("TH"),
        'ß' => Some("ss"),
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => Some("a"),
        'æ' => Some("ae"),
        'ç' => Some("c"),
        'è' | 'é' | 'ê' | 'ë' => Some("e"),
        'ì' | 'í' | 'î' | 'ï' => Some("i"),
        'ð' => Some("o"),
        'ñ' => Some("n"),
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ő' | 'ø' => Some("o"),
        'œ' => Some("oe"),
        'ù' | 'ú' | 'û' | 'ü' | 'ű' => Some("u"),
        'ý' | 'ÿ' => Some("y"),
        'þ' => Some("th"),
        _ => None,
    }
}

/// Returns `true` if `c` is a Unicode control character or combining mark (`C*` or `M*` category).
fn is_control_or_mark(c: char) -> bool {
    if c.is_control() {
        return true;
    }
    let code = c as u32;
    matches!(
        code,
        0x0300..=0x036F   // Combining Diacritical Marks
            | 0x1AB0..=0x1AFF // Combining Diacritical Marks Extended
            | 0x1DC0..=0x1DFF // Combining Diacritical Marks Supplement
            | 0x200B..=0x200F // Zero-width / directional format chars (Cf)
            | 0x202A..=0x202E // Bidi embeddings/overrides (Cf)
            | 0x2060..=0x206F // Word joiner, invisible operators (Cf)
            | 0x20D0..=0x20FF // Combining Diacritical Marks for Symbols
            | 0xFE00..=0xFE0F // Variation Selectors
            | 0xFE20..=0xFE2F // Combining Half Marks
            | 0xFEFF          // BOM / ZWNBSP (Cf)
            | 0xE0100..=0xE01EF // Variation Selectors Supplement
    )
}

static TIMESTAMP_COLON_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[0-9]+(?::[0-9]+)+").expect("valid static regex"));

static INVALID_PATH_SEGMENT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"[/<>:"\|\\?\*]|[\s.]$"#).expect("valid static regex"));

/// Collapse consecutive identical `\0<ch>` tokens into a single `\0<ch>`.
fn dedup_nul_tokens(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    let mut prev_token: Option<char> = None;

    while let Some(c) = chars.next() {
        if c == '\0'
            && let Some(&next) = chars.peek()
        {
            chars.next();
            if prev_token != Some(next) {
                out.push('\0');
                out.push(next);
                prev_token = Some(next);
            }
            continue;
        }
        prev_token = None;
        out.push(c);
    }
    out
}

/// Strip leading and trailing `\0.` tokens (along with adjacent `[ _-]` characters),
/// matching Python's `re.sub(r'^\0.(?:\0.|[ _-])*|(?:\0.|[ _-])*\0.$', '', result)`.
fn strip_edge_nul_tokens(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut start = 0;

    // Strip leading `\0<char>(?:\0<char>|[ _-])*`
    if bytes.first() == Some(&0) && s[1..].chars().next().is_some() {
        let first_len = 1 + s[1..].chars().next().map_or(0, char::len_utf8);
        start = first_len;
        while start < bytes.len() {
            if bytes[start] == 0 {
                if let Some(ch) = s[start + 1..].chars().next() {
                    start += 1 + ch.len_utf8();
                    continue;
                }
            } else if matches!(bytes[start], b' ' | b'_' | b'-') {
                start += 1;
                continue;
            }
            break;
        }
    }

    let trimmed = &s[start..];
    let tbytes = trimmed.as_bytes();
    let mut end = trimmed.len();

    // Check if it ends with `\0<single char>`
    if let Some((last_idx, _last_ch)) = trimmed.char_indices().next_back()
        && last_idx > 0
        && tbytes[last_idx - 1] == 0
    {
        // Walk backwards over `(?:\0.|[ _-])*`
        let mut pos = last_idx - 1;
        while pos > 0 {
            if matches!(tbytes[pos - 1], b' ' | b'_' | b'-') {
                pos -= 1;
                continue;
            }
            // Check if there is a `\0<char>` ending at `pos`
            if let Some((prev_idx, _)) = trimmed[..pos].char_indices().next_back()
                && prev_idx > 0
                && tbytes[prev_idx - 1] == 0
            {
                pos = prev_idx - 1;
                continue;
            }
            break;
        }
        end = pos;
    }

    &trimmed[..end]
}

/// Sanitizes a string so it can be used as part of a filename.
///
/// Matches `yt_dlp.utils.sanitize_filename(s, restricted=False, is_id=NO_DEFAULT)`:
/// - `is_id = None` corresponds to Python's `NO_DEFAULT` (yt-dlp's default full-width rules).
/// - `is_id = Some(true)` preserves IDs as much as possible.
/// - `is_id = Some(false)` applies legacy non-ID sanitization.
pub fn sanitize_filename(s: &str, restricted: bool, is_id: Option<bool>) -> String {
    if s.is_empty() {
        return String::new();
    }

    // Replace timestamps `12:34` -> `12_34`
    let s =
        TIMESTAMP_COLON_RE.replace_all(s, |caps: &regex::Captures<'_>| caps[0].replace(':', "_"));

    let mut replaced = String::with_capacity(s.len());
    for c in s.chars() {
        if restricted && let Some(acc) = accent_replacement(c) {
            replaced.push_str(acc);
        } else if !restricted && c == '\n' {
            replaced.push_str("\0 ");
        } else if is_id.is_none() && !restricted && "\"*:<>?|/\\".contains(c) {
            match c {
                '/' => replaced.push('\u{29F8}'),
                '\\' => replaced.push('\u{29F9}'),
                other => {
                    if let Some(fw) = char::from_u32(other as u32 + 0xFEE0) {
                        replaced.push(fw);
                    }
                }
            }
        } else if c == '?' || (c as u32) < 32 || (c as u32) == 127 {
            // drop control chars and '?'
        } else if c == '"' {
            if !restricted {
                replaced.push('\'');
            }
        } else if c == ':' {
            replaced.push_str(if restricted { "\0_\0-" } else { "\0 \0-" });
        } else if "\\/|*<>".contains(c) {
            replaced.push_str("\0_");
        } else if restricted
            && ("!&'()[]{}$;`^,#".contains(c) || c.is_whitespace() || (c as u32) > 127)
        {
            if !is_control_or_mark(c) {
                replaced.push_str("\0_");
            }
        } else {
            replaced.push(c);
        }
    }

    let cleaned = if is_id.is_none() {
        let deduped = dedup_nul_tokens(&replaced);
        strip_edge_nul_tokens(&deduped).replace('\0', "")
    } else {
        replaced.replace('\0', "")
    };

    let mut result = if cleaned.is_empty() {
        "_".to_string()
    } else {
        cleaned
    };

    if is_id == Some(false) {
        while result.contains("__") {
            result = result.replace("__", "_");
        }
        result = result.trim_matches('_').to_string();
        if restricted && result.starts_with("-_") {
            result = result[2..].to_string();
        }
        if result.starts_with('-') {
            result = format!("_{}", &result[1..]);
        }
        result = result.trim_start_matches('.').to_string();
        if result.is_empty() {
            result = "_".to_string();
        }
    }

    result
}

/// Convenience wrapper for `sanitize_filename(s, false, None)`.
pub fn sanitize_filename_default(s: &str) -> String {
    sanitize_filename(s, false, None)
}

fn sanitize_path_parts<'a>(parts: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut sanitized = Vec::new();
    for part in parts {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            if sanitized.last().is_some_and(|last| last != "..") {
                sanitized.pop();
            } else {
                sanitized.push("..".to_string());
            }
            continue;
        }
        let sanitized_part = INVALID_PATH_SEGMENT_RE.replace_all(part, "#").into_owned();
        sanitized.push(sanitized_part);
    }
    sanitized
}

/// Sanitizes and normalizes a filesystem path, matching `yt_dlp.utils.sanitize_path`.
///
/// On non-Windows platforms, returns `s` unchanged unless `force` is `true`.
pub fn sanitize_path(s: &str, force: bool) -> String {
    #[cfg(not(windows))]
    {
        if !force {
            return s.to_string();
        }
        let root = if s.starts_with('/') { "/" } else { "" };
        let path = sanitize_path_parts(s.split('/')).join("/");
        if !root.is_empty() || !path.is_empty() {
            format!("{root}{path}")
        } else {
            ".".to_string()
        }
    }

    #[cfg(windows)]
    {
        let _ = force;
        let normed = s.replace('/', "\\");
        let (root, parts): (String, Vec<&str>) = if normed.starts_with("\\\\") {
            let split: Vec<&str> = normed.split('\\').collect();
            let root = format!("{}\\", split[..split.len().min(4)].join("\\"));
            let rest = if split.len() > 4 {
                split[4..].to_vec()
            } else {
                Vec::new()
            };
            (root, rest)
        } else if normed.chars().nth(1) == Some(':') {
            let offset = if normed.chars().nth(2) == Some('\\') {
                3
            } else {
                2
            };
            let root = normed[..offset].to_string();
            let rest = normed[offset..].split('\\').collect();
            (root, rest)
        } else {
            let root = if normed.starts_with('\\') {
                "\\".to_string()
            } else {
                String::new()
            };
            let rest = normed.split('\\').collect();
            (root, rest)
        };

        let path = sanitize_path_parts(parts.into_iter()).join("\\");
        if !root.is_empty() || !path.is_empty() {
            format!("{root}{path}")
        } else {
            ".".to_string()
        }
    }
}

/// File open mode for [`sanitize_open`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenMode {
    Read,
    WriteTruncate,
    WriteAppend,
    ReadWriteCreate,
}

/// Output handle returned by [`sanitize_open`].
pub enum SanitizedStream {
    Stdout(io::Stdout),
    File(File),
}

impl Write for SanitizedStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Stdout(s) => s.write(buf),
            Self::File(f) => f.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Stdout(s) => s.flush(),
            Self::File(f) => f.flush(),
        }
    }
}

fn open_with_mode(path: &Path, mode: OpenMode) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    match mode {
        OpenMode::Read => opts.read(true),
        OpenMode::WriteTruncate => opts.write(true).create(true).truncate(true),
        OpenMode::WriteAppend => opts.write(true).create(true).append(true),
        OpenMode::ReadWriteCreate => opts.read(true).write(true).create(true),
    };
    opts.open(path)
}

/// Try to open `filename`, falling back once to `sanitize_path(filename, false)` on non-permission errors.
///
/// Matches `yt_dlp.utils.sanitize_open(filename, open_mode)`. Returns `(stream, definitive_filename)`.
pub fn sanitize_open(filename: &str, mode: OpenMode) -> io::Result<(SanitizedStream, String)> {
    if filename == "-" {
        return Ok((SanitizedStream::Stdout(io::stdout()), "-".to_string()));
    }

    match open_with_mode(Path::new(filename), mode) {
        Ok(file) => Ok((SanitizedStream::File(file), filename.to_string())),
        Err(err) => {
            if err.kind() == io::ErrorKind::PermissionDenied {
                return Err(err);
            }
            let sanitized = sanitize_path(filename, false);
            if sanitized == filename {
                return Err(err);
            }
            let file = open_with_mode(Path::new(&sanitized), mode)?;
            Ok((SanitizedStream::File(file), sanitized))
        }
    }
}

/// Ensure parent directories exist when creating a file via `fs::create_dir_all`.
pub fn ensure_parent_dir(path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_filename_default_fullwidth() {
        assert_eq!(sanitize_filename_default(""), "");
        assert_eq!(
            sanitize_filename_default("abc_d-e~123.txt"),
            "abc_d-e~123.txt"
        );
        assert_eq!(
            sanitize_filename_default("Title: Part 1/2? *Test*"),
            "Title： Part 1⧸2？ ＊Test＊"
        );
        assert_eq!(sanitize_filename_default("12:34:56"), "12_34_56");
        assert_eq!(sanitize_filename_default("a\nb\nc"), "a b c");
        assert_eq!(sanitize_filename_default("---"), "---");
        assert_eq!(sanitize_filename_default("..."), "...");
        assert_eq!(sanitize_filename("---", false, Some(false)), "_--");
        assert_eq!(sanitize_filename("...", false, Some(false)), "_");
    }

    #[test]
    fn sanitize_filename_restricted_and_emoji() {
        assert_eq!(
            sanitize_filename("Café & Résumé 🎵!", true, None),
            "Cafe_Resume"
        );
        assert_eq!(
            sanitize_filename("Band - Song: Live", true, None),
            "Band_-_Song_-_Live"
        );
        assert_eq!(
            sanitize_filename("yt_id-123?", false, Some(true)),
            "yt_id-123"
        );
        assert_eq!(
            sanitize_filename("日本語テスト: /\\*", false, None),
            "日本語テスト： ⧸⧹＊"
        );
    }

    #[test]
    fn sanitize_path_forced() {
        let s = std::path::MAIN_SEPARATOR;
        assert_eq!(
            sanitize_path("/a/b/../c/./d", true),
            format!("{s}a{s}c{s}d")
        );
        assert_eq!(
            sanitize_path("foo/bar./baz*", true),
            format!("foo{s}bar#{s}baz#")
        );
        assert_eq!(sanitize_path("", true), ".");
    }

    #[test]
    fn sanitize_open_stdout_and_file() {
        let (stream, name) = sanitize_open("-", OpenMode::WriteTruncate).expect("stdout open");
        assert_eq!(name, "-");
        assert!(matches!(stream, SanitizedStream::Stdout(_)));

        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("hello.txt");
        let path_str = path.to_string_lossy().into_owned();
        let (mut stream, opened) =
            sanitize_open(&path_str, OpenMode::WriteTruncate).expect("file open");
        assert_eq!(opened, path_str);
        stream.write_all(b"ok").expect("write");
    }
}
