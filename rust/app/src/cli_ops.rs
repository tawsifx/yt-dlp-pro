//! Native CLI feature helpers: filtering, archive, metadata transforms,
//! sidecar writers, `--print` evaluation, playlist slicing, search, and `.netrc`.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{Format, InfoDict, Subtitle};
use ytdlp_net::postprocessor::AudioCodec;
use ytdlp_utils::outtmpl::{Outtmpl, OuttmplParams};

use crate::optparse::EngineOptions;

/// Parse human-readable size or rate strings (`50K`, `4.2M`, `1G`, `1024`, `50kB`).
pub fn parse_rate_or_size(raw: &str) -> Option<u64> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let s = s.strip_suffix(['b', 'B']).unwrap_or(s);
    let (num_str, mult) = if let Some(n) = s.strip_suffix("Ki") {
        (n, 1024.0)
    } else if let Some(n) = s.strip_suffix("Mi") {
        (n, 1024.0 * 1024.0)
    } else if let Some(n) = s.strip_suffix("Gi") {
        (n, 1024.0 * 1024.0 * 1024.0)
    } else if let Some(n) = s.strip_suffix(['k', 'K']) {
        (n, 1000.0)
    } else if let Some(n) = s.strip_suffix(['m', 'M']) {
        (n, 1000.0 * 1000.0)
    } else if let Some(n) = s.strip_suffix(['g', 'G']) {
        (n, 1000.0 * 1000.0 * 1000.0)
    } else {
        (s, 1.0)
    };
    let val: f64 = num_str.trim().parse().ok()?;
    if !val.is_finite() || val < 0.0 {
        return None;
    }
    Some((val * mult) as u64)
}

/// Parse `-R` / `--retries` (`10`, `infinite`, `inf`).
pub fn parse_retries(raw: &str) -> u32 {
    let trimmed = raw.trim().to_ascii_lowercase();
    if matches!(trimmed.as_str(), "infinite" | "inf") {
        return u32::MAX;
    }
    trimmed.parse::<u32>().unwrap_or(10)
}

/// Map `--audio-format` string to [`AudioCodec`].
pub fn parse_audio_codec(raw: Option<&str>) -> AudioCodec {
    match raw
        .map(|s| s.trim().to_ascii_lowercase())
        .as_deref()
        .unwrap_or("best")
    {
        "mp3" => AudioCodec::Mp3,
        "aac" => AudioCodec::Aac,
        "opus" => AudioCodec::Opus,
        "vorbis" | "ogg" => AudioCodec::Vorbis,
        "flac" => AudioCodec::Flac,
        "alac" => AudioCodec::Alac,
        "wav" => AudioCodec::Wav,
        _ => AudioCodec::M4a,
    }
}

/// Build [`OuttmplParams`] reflecting CLI options (`--restrict-filenames`, `--windows-filenames`, etc.).
pub fn outtmpl_params(opts: &EngineOptions) -> OuttmplParams {
    OuttmplParams {
        na_placeholder: opts
            .outtmpl_na_placeholder
            .clone()
            .unwrap_or_else(|| "NA".to_string()),
        restrict_filenames: opts.restrict_filenames,
        windows_filenames: opts.windows_filenames,
        autonumber: opts.autonumber_start.unwrap_or(1),
        autonumber_size: opts.autonumber_size.unwrap_or(5),
        ..OuttmplParams::default()
    }
}

/// Apply `--metadata-from-title`, `--parse-metadata`, and `--replace-in-metadata` to `info`.
pub fn apply_metadata_transforms(info: &mut InfoDict, opts: &EngineOptions) {
    if let Some(ref pattern) = opts.metadata_from_title {
        apply_parse_pair(info, "title", pattern);
    }
    for (from, to) in &opts.parse_metadata {
        apply_parse_pair(info, from, to);
    }
    for (fields_csv, pat, repl) in &opts.replace_in_metadata {
        let Ok(re) = Regex::new(pat) else {
            continue;
        };
        for field in fields_csv.split(',').map(str::trim) {
            match field {
                "title" => info.title = re.replace_all(&info.title, repl.as_str()).into_owned(),
                "uploader" => {
                    if let Some(ref mut v) = info.uploader {
                        *v = re.replace_all(v, repl.as_str()).into_owned();
                    }
                }
                "channel" => {
                    if let Some(ref mut v) = info.channel {
                        *v = re.replace_all(v, repl.as_str()).into_owned();
                    }
                }
                "description" => {
                    if let Some(ref mut v) = info.description {
                        *v = re.replace_all(v, repl.as_str()).into_owned();
                    }
                }
                "track" | "artist" | "album" => {
                    if let Some(Value::String(v)) = info.extra.get_mut(field) {
                        *v = re.replace_all(v, repl.as_str()).into_owned();
                    }
                }
                _ => {
                    if let Some(Value::String(v)) = info.extra.get_mut(field) {
                        *v = re.replace_all(v, repl.as_str()).into_owned();
                    }
                }
            }
        }
    }
}

fn apply_parse_pair(info: &mut InfoDict, from_field: &str, to_pattern: &str) {
    let source = match from_field.trim() {
        "title" => info.title.clone(),
        "uploader" => info.uploader.clone().unwrap_or_default(),
        "description" => info.description.clone().unwrap_or_default(),
        "channel" => info.channel.clone().unwrap_or_default(),
        _ => return,
    };
    let regex_str = template_to_regex(to_pattern);
    let Ok(re) = Regex::new(&regex_str) else {
        return;
    };
    let Some(caps) = re.captures(&source) else {
        return;
    };
    for name in re.capture_names().flatten() {
        let Some(m) = caps.name(name) else {
            continue;
        };
        let val = m.as_str().to_string();
        match name {
            "title" => info.title = val,
            "uploader" => info.uploader = Some(val),
            "channel" => info.channel = Some(val),
            "description" => info.description = Some(val),
            other => {
                info.extra.insert(other.to_string(), Value::String(val));
            }
        }
    }
}

fn template_to_regex(pattern: &str) -> String {
    if !pattern.contains("%(") {
        return pattern.to_string();
    }
    let re = Regex::new(r"%\(([A-Za-z0-9_]+)\)s").expect("valid static regex");
    let mut out = String::new();
    let mut last = 0;
    for caps in re.captures_iter(pattern) {
        let m = caps.get(0).unwrap();
        out.push_str(&regex::escape(&pattern[last..m.start()]));
        out.push_str(&format!("(?P<{}>.+?)", &caps[1]));
        last = m.end();
    }
    out.push_str(&regex::escape(&pattern[last..]));
    format!("^{out}$")
}

/// Evaluate `--match-filters`, `--match-title`, `--reject-title`, filesize, views, date, and age filters.
pub fn check_filters(
    info: &InfoDict,
    chosen: Option<&Format>,
    opts: &EngineOptions,
) -> Result<(), String> {
    if let Some(ref pat) = opts.match_title
        && let Ok(re) = Regex::new(&format!("(?i){pat}"))
        && !re.is_match(&info.title)
    {
        return Err(format!(
            "title {:?} does not match --match-title",
            info.title
        ));
    }
    if let Some(ref pat) = opts.reject_title
        && let Ok(re) = Regex::new(&format!("(?i){pat}"))
        && re.is_match(&info.title)
    {
        return Err(format!("title {:?} matches --reject-title", info.title));
    }
    if let Some(min_v) = opts.min_views
        && info.view_count.is_some_and(|v| v < min_v)
    {
        return Err(format!("view_count below --min-views {min_v}"));
    }
    if let Some(max_v) = opts.max_views
        && info.view_count.is_some_and(|v| v > max_v)
    {
        return Err(format!("view_count exceeds --max-views {max_v}"));
    }
    if let Some(limit) = opts.age_limit
        && let Some(a) = info.extra.get("age_limit").and_then(Value::as_u64)
        && a > u64::from(limit)
    {
        return Err(format!("age_limit exceeds --age-limit {limit}"));
    }
    if let Some(ref exact_date) = opts.date
        && let Some(ref up) = info.upload_date
        && up != exact_date
    {
        return Err(format!("upload_date {up} != --date {exact_date}"));
    }
    if let Some(ref before) = opts.datebefore
        && let Some(ref up) = info.upload_date
        && up.as_str() > before.as_str()
    {
        return Err(format!("upload_date {up} is after --datebefore {before}"));
    }
    if let Some(ref after) = opts.dateafter
        && let Some(ref up) = info.upload_date
        && up.as_str() < after.as_str()
    {
        return Err(format!("upload_date {up} is before --dateafter {after}"));
    }
    if let Some(fmt) = chosen {
        let size = fmt.effective_size();
        if let Some(ref min_s) = opts.min_filesize
            && let Some(min_bytes) = parse_rate_or_size(min_s)
            && size.is_some_and(|s| s < min_bytes)
        {
            return Err(format!("filesize below --min-filesize {min_s}"));
        }
        if let Some(ref max_s) = opts.max_filesize
            && let Some(max_bytes) = parse_rate_or_size(max_s)
            && size.is_some_and(|s| s > max_bytes)
        {
            return Err(format!("filesize exceeds --max-filesize {max_s}"));
        }
    }
    for expr in opts
        .match_filters
        .iter()
        .chain(opts.break_match_filters.iter())
    {
        if !eval_match_filter_expr(expr, info) {
            return Err(format!("did not pass --match-filters \"{expr}\""));
        }
    }
    Ok(())
}

fn eval_match_filter_expr(expr: &str, info: &InfoDict) -> bool {
    let val = serde_json::to_value(info).unwrap_or(Value::Null);
    for clause in expr.split('&').map(str::trim).filter(|s| !s.is_empty()) {
        if let Some(field) = clause.strip_prefix('!') {
            let field = field.trim();
            let truthy = match val.get(field) {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                Some(Value::String(s)) => !s.is_empty(),
                Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0) != 0.0,
                Some(Value::Array(a)) => !a.is_empty(),
                Some(Value::Object(o)) => !o.is_empty(),
            };
            if truthy {
                return false;
            }
            continue;
        }
        let ops = ["<=", ">=", "!=", "=", "<", ">"];
        let mut matched_op = None;
        for op in ops {
            if let Some((lhs, rhs)) = clause.split_once(op) {
                matched_op = Some((lhs.trim(), op, rhs.trim().trim_matches(['\'', '"'])));
                break;
            }
        }
        if let Some((lhs, op, rhs)) = matched_op {
            let Some(v) = val.get(lhs) else {
                return false;
            };
            if let (Some(lv), Ok(rv)) = (v.as_f64(), rhs.parse::<f64>()) {
                let ok = match op {
                    "<=" => lv <= rv,
                    ">=" => lv >= rv,
                    "<" => lv < rv,
                    ">" => lv > rv,
                    "=" => (lv - rv).abs() < f64::EPSILON,
                    "!=" => (lv - rv).abs() >= f64::EPSILON,
                    _ => true,
                };
                if !ok {
                    return false;
                }
            } else {
                let ls = v.as_str().unwrap_or("");
                let ok = match op {
                    "=" => ls.eq_ignore_ascii_case(rhs),
                    "!=" => !ls.eq_ignore_ascii_case(rhs),
                    _ => false,
                };
                if !ok {
                    return false;
                }
            }
        } else {
            let present = match val.get(clause) {
                None | Some(Value::Null) => false,
                Some(Value::Bool(b)) => *b,
                _ => true,
            };
            if !present {
                return false;
            }
        }
    }
    true
}

/// Format archive key (`<extractor> <id>`).
pub fn archive_key(info: &InfoDict) -> String {
    let ie = info
        .extractor
        .as_deref()
        .unwrap_or("generic")
        .to_ascii_lowercase();
    format!("{ie} {}", info.id)
}

/// Check if `key` is already recorded in `archive_path`.
pub fn is_in_archive(archive_path: &Path, key: &str) -> bool {
    let Ok(content) = fs::read_to_string(archive_path) else {
        return false;
    };
    content.lines().any(|l| l.trim() == key)
}

/// Append `key` to `archive_path`, creating parent directories if needed.
pub fn append_to_archive(archive_path: &Path, key: &str) -> std::io::Result<()> {
    if is_in_archive(archive_path, key) {
        return Ok(());
    }
    if let Some(parent) = archive_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(archive_path)?;
    writeln!(f, "{key}")
}

/// Evaluate a `--print` / `--print-to-file` template against `InfoDict` and chosen `Format`.
pub fn evaluate_print_template(
    raw_tmpl: &str,
    info: &InfoDict,
    chosen: Option<&Format>,
    filepath: Option<&Path>,
    opts: &EngineOptions,
) -> String {
    let tmpl = if !raw_tmpl.contains('%')
        && raw_tmpl
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        format!("%({raw_tmpl})s")
    } else {
        raw_tmpl.to_string()
    };
    let mut info_val = serde_json::to_value(info).unwrap_or(Value::Null);
    if let Some(obj) = info_val.as_object_mut() {
        if let Some(fmt) = chosen {
            obj.insert("ext".to_string(), Value::String(fmt.ext.clone()));
            obj.insert(
                "format_id".to_string(),
                Value::String(fmt.format_id.clone()),
            );
            obj.insert("url".to_string(), Value::String(fmt.url.clone()));
        }
        if let Some(fp) = filepath {
            let s = fp.to_string_lossy().into_owned();
            obj.insert("filepath".to_string(), Value::String(s.clone()));
            obj.insert("filename".to_string(), Value::String(s));
        }
    }
    let outtmpl = Outtmpl::new(outtmpl_params(opts));
    outtmpl.evaluate(&tmpl, &info_val, false).unwrap_or(tmpl)
}

/// Print `--list-subs` table.
pub fn print_subtitles_table(info: &InfoDict) {
    if info.subtitles.is_empty() && info.automatic_captions.is_empty() {
        println!("[info] {} has no subtitles", info.id);
        return;
    }
    if !info.subtitles.is_empty() {
        println!("[info] Available subtitles for {}:", info.id);
        println!("{:<12} {:<24} Formats", "Language", "Name");
        for (lang, tracks) in &info.subtitles {
            let name = tracks.first().and_then(|t| t.name.as_deref()).unwrap_or("");
            let exts: Vec<&str> = tracks.iter().map(|t| t.ext.as_str()).collect();
            println!("{:<12} {:<24} {}", lang, name, exts.join(", "));
        }
    }
    if !info.automatic_captions.is_empty() {
        println!("[info] Available automatic captions for {}:", info.id);
        println!("{:<12} {:<24} Formats", "Language", "Name");
        for (lang, tracks) in &info.automatic_captions {
            let name = tracks.first().and_then(|t| t.name.as_deref()).unwrap_or("");
            let exts: Vec<&str> = tracks.iter().map(|t| t.ext.as_str()).collect();
            println!("{:<12} {:<24} {}", lang, name, exts.join(", "));
        }
    }
}

/// Print `--list-thumbnails` table.
pub fn print_thumbnails_table(info: &InfoDict) {
    println!("[info] Thumbnails for {}:", info.id);
    println!("{:<6} {:<8} {:<8} URL", "ID", "Width", "Height");
    for t in &info.thumbnails {
        let id = t.id.as_deref().unwrap_or("-");
        let w = t.width.map_or_else(|| "-".to_string(), |v| v.to_string());
        let h = t.height.map_or_else(|| "-".to_string(), |v| v.to_string());
        println!("{:<6} {:<8} {:<8} {}", id, w, h, t.url);
    }
}

/// Derive a sidecar path replacing the media file extension (e.g. `foo.mp4` -> `foo.info.json`).
pub fn sidecar_path(media_dest: &Path, suffix: &str) -> PathBuf {
    let stem = media_dest
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let parent = media_dest.parent().unwrap_or_else(|| Path::new("."));
    parent.join(format!("{stem}.{suffix}"))
}

/// Write `.info.json` sidecar (`--write-info-json`, optionally stripping formats for `--clean-info-json`).
pub fn write_info_json_file(
    media_dest: &Path,
    info: &InfoDict,
    clean: bool,
) -> Result<PathBuf, String> {
    let path = sidecar_path(media_dest, "info.json");
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create dir: {e}"))?;
    }
    let mut val = serde_json::to_value(info).map_err(|e| e.to_string())?;
    if clean && let Some(obj) = val.as_object_mut() {
        obj.remove("formats");
        obj.remove("http_headers");
        obj.remove("automatic_captions");
    }
    let json = serde_json::to_string_pretty(&val).map_err(|e| e.to_string())?;
    fs::write(&path, json).map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    Ok(path)
}

/// Write `.description` sidecar (`--write-description`).
pub fn write_description_file(
    media_dest: &Path,
    info: &InfoDict,
) -> Result<Option<PathBuf>, String> {
    let Some(ref desc) = info.description else {
        return Ok(None);
    };
    let path = sidecar_path(media_dest, "description");
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create dir: {e}"))?;
    }
    fs::write(&path, desc).map_err(|e| format!("Failed to write {}: {e}", path.display()))?;
    Ok(Some(path))
}

/// Write internet shortcut link files (`.desktop`, `.url`, `.webloc`).
pub fn write_link_files(media_dest: &Path, info: &InfoDict, opts: &EngineOptions) {
    let Some(url) = info.webpage_url.as_deref().or(info.url.as_deref()) else {
        return;
    };
    if opts.write_desktop_link || opts.write_link {
        let p = sidecar_path(media_dest, "desktop");
        let content = format!(
            "[Desktop Entry]\nEncoding=UTF-8\nName={}\nType=Link\nURL={url}\nIcon=text-html\n",
            info.title
        );
        let _ = fs::write(p, content);
    }
    if opts.write_url_link || opts.write_link {
        let p = sidecar_path(media_dest, "url");
        let content = format!("[InternetShortcut]\nURL={url}\n");
        let _ = fs::write(p, content);
    }
    if opts.write_webloc_link || opts.write_link {
        let p = sidecar_path(media_dest, "webloc");
        let content = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>URL</key><string>{url}</string></dict></plist>\n"
        );
        let _ = fs::write(p, content);
    }
}

/// Select subtitles matching `--write-subs`, `--write-auto-subs`, `--all-subs`, `--sub-langs`, `--sub-format`.
pub fn select_subtitles_to_download(
    info: &InfoDict,
    opts: &EngineOptions,
) -> Vec<(String, Subtitle)> {
    let mut out = Vec::new();
    let pref_ext = opts.sub_format.as_deref().unwrap_or("vtt");
    let langs: HashSet<String> = opts
        .sub_langs
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    let want_all = opts.all_subs || langs.contains("all") || langs.contains(".*");

    let pick = |lang: &str, tracks: &[Subtitle], out: &mut Vec<(String, Subtitle)>| {
        if !want_all && !langs.is_empty() && !langs.contains(&lang.to_ascii_lowercase()) {
            return;
        }
        if !want_all && langs.is_empty() && !lang.starts_with("en") {
            return;
        }
        let chosen = tracks
            .iter()
            .find(|t| t.ext.eq_ignore_ascii_case(pref_ext))
            .or_else(|| tracks.first())
            .cloned();
        if let Some(sub) = chosen {
            out.push((lang.to_string(), sub));
        }
    };

    if opts.write_subs || opts.all_subs {
        for (lang, tracks) in &info.subtitles {
            pick(lang, tracks, &mut out);
        }
    }
    if opts.write_auto_subs || opts.all_subs {
        for (lang, tracks) in &info.automatic_captions {
            pick(lang, tracks, &mut out);
        }
    }
    out
}

/// Parse search prefixes (`ytsearch:`, `ytsearch5:`, `gvsearch:`, `scsearch:`) or `--default-search`.
pub fn parse_search_query(
    raw: &str,
    default_search: Option<&str>,
) -> Option<(String, usize, String)> {
    let trimmed = raw.trim();
    if let Some((prefix, query)) = trimmed.split_once(':') {
        let lower = prefix.to_ascii_lowercase();
        for kind in ["ytsearch", "gvsearch", "scsearch"] {
            if let Some(rest) = lower.strip_prefix(kind) {
                let count = if rest.is_empty() {
                    1
                } else if rest == "all" {
                    25
                } else if let Ok(n) = rest.parse::<usize>() {
                    n.max(1)
                } else {
                    continue;
                };
                return Some((kind.to_string(), count, query.trim().to_string()));
            }
        }
    }

    if !trimmed.contains("://")
        && !trimmed.starts_with("//")
        && let Some(ds) = default_search
        && let Some(kind) = ["ytsearch", "gvsearch", "scsearch"]
            .into_iter()
            .find(|k| ds.to_ascii_lowercase().starts_with(k))
    {
        return Some((kind.to_string(), 1, trimmed.to_string()));
    }
    None
}

/// Look up credentials from `~/.netrc` (or custom path) for `host`.
pub fn load_netrc(path_opt: Option<&str>, host: &str) -> Option<(String, String)> {
    let path = match path_opt {
        Some(p) => PathBuf::from(p),
        None => {
            #[cfg(windows)]
            let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
            #[cfg(not(windows))]
            let home = std::env::var_os("HOME")?;
            PathBuf::from(home).join(".netrc")
        }
    };
    let text = fs::read_to_string(path).ok()?;
    let tokens: Vec<&str> = text.split_whitespace().collect();
    let mut i = 0;
    let mut matched = false;
    let mut login = None;
    let mut password = None;
    while i < tokens.len() {
        match tokens[i] {
            "machine" if i + 1 < tokens.len() => {
                if matched && login.is_some() && password.is_some() {
                    return Some((login?, password?));
                }
                matched = tokens[i + 1].eq_ignore_ascii_case(host);
                login = None;
                password = None;
                i += 2;
            }
            "default" => {
                if matched && login.is_some() && password.is_some() {
                    return Some((login?, password?));
                }
                matched = true;
                login = None;
                password = None;
                i += 1;
            }
            "login" if i + 1 < tokens.len() => {
                if matched {
                    login = Some(tokens[i + 1].to_string());
                }
                i += 2;
            }
            "password" if i + 1 < tokens.len() => {
                if matched {
                    password = Some(tokens[i + 1].to_string());
                }
                i += 2;
            }
            _ => i += 1,
        }
    }
    if matched {
        return Some((login?, password?));
    }
    None
}
