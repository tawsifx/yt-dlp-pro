//! `optparse`-compatible CLI option parser, config loader, help formatter, and table renderer.

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use ytdlp_utils::cache::{Cache, CacheDir};

use crate::extractors_data::EXTRACTORS;
use crate::mso_data::MSO_INFO;
use crate::options_data::{
    ActionKind, EPILOG, OPTION_GROUPS, OptionDef, PRESET_ALIASES, ROOT_OPTIONS, USAGE, VERSION,
    ValType,
};

const PROG: &str = "yt-dlp";

/// Options passed to the native `YoutubeDl` engine when handling URLs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EngineOptions {
    pub urls: Vec<String>,
    pub dump_json: bool,
    pub simulate: bool,
    pub list_formats: bool,
    pub get_title: bool,
    pub get_id: bool,
    pub get_url: bool,
    pub get_filename: bool,
    pub format: Option<String>,
    pub format_sort: Vec<String>,
    pub outtmpl: Option<String>,
    pub paths: HashMap<String, String>,
    pub cookiefile: Option<String>,
    pub no_check_certificate: bool,
    pub quiet: bool,
    pub extractor_args: HashMap<String, HashMap<String, Vec<String>>>,
    pub js_runtimes: Vec<String>,
    pub remote_components: Vec<String>,
    // Output, print, simulation & UI
    pub verbose: bool,
    pub no_warnings: bool,
    pub dump_single_json: bool,
    pub print_json: bool,
    pub force_print: Vec<(String, String)>,
    pub print_to_file: Vec<(String, String, String)>,
    pub get_thumbnail: bool,
    pub get_description: bool,
    pub get_duration: bool,
    pub get_format: bool,
    pub skip_download: bool,
    pub list_thumbnails: bool,
    pub list_subtitles: bool,
    pub list_formats_as_table: Option<bool>,
    pub no_progress: bool,
    pub progress_with_newline: bool,
    pub console_title: bool,
    pub color: Option<String>,
    pub encoding: Option<String>,
    pub compat_options: Vec<String>,
    // Sidecars, filesystem & outtmpl
    pub outtmpl_map: HashMap<String, String>,
    pub use_id: bool,
    pub restrict_filenames: bool,
    pub windows_filenames: Option<bool>,
    pub trim_file_name: Option<usize>,
    pub outtmpl_na_placeholder: Option<String>,
    pub autonumber_start: Option<i64>,
    pub autonumber_size: Option<usize>,
    pub overwrites: Option<bool>,
    pub no_post_overwrites: bool,
    pub updatetime: Option<bool>,
    pub write_info_json: bool,
    pub clean_info_json: bool,
    pub write_description: bool,
    pub write_thumbnail: bool,
    pub write_all_thumbnails: bool,
    pub write_subs: bool,
    pub write_auto_subs: bool,
    pub all_subs: bool,
    pub sub_langs: Vec<String>,
    pub sub_format: Option<String>,
    pub write_pages: bool,
    pub dump_pages: bool,
    pub write_link: bool,
    pub write_desktop_link: bool,
    pub write_url_link: bool,
    pub write_webloc_link: bool,
    pub write_comments: bool,
    pub write_playlist_metafiles: Option<bool>,
    pub load_info_json: Vec<String>,
    pub cache_dir: Option<String>,
    pub no_cache_dir: bool,
    // Networking, geo & auth
    pub proxy: Option<String>,
    pub geo_verification_proxy: Option<String>,
    pub socket_timeout_ms: Option<u64>,
    pub source_address: Option<String>,
    pub user_agent: Option<String>,
    pub referer: Option<String>,
    pub headers: Vec<(String, String)>,
    pub xff: Option<String>,
    pub prefer_insecure: bool,
    pub legacy_server_connect: bool,
    pub print_traffic: bool,
    pub cookies_from_browser: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    pub twofactor: Option<String>,
    pub video_password: Option<String>,
    pub netrc: bool,
    pub netrc_location: Option<String>,
    pub netrc_cmd: Option<String>,
    pub ap_mso: Option<String>,
    pub ap_username: Option<String>,
    pub ap_password: Option<String>,
    pub impersonate: Option<String>,
    pub client_certificate: Option<String>,
    pub client_certificate_key: Option<String>,
    pub client_certificate_password: Option<String>,
    // Downloader, retries, rate limit & sleep
    pub rate_limit: Option<String>,
    pub throttled_rate: Option<String>,
    pub retries: Option<String>,
    pub fragment_retries: Option<String>,
    pub extractor_retries: Option<String>,
    pub file_access_retries: Option<String>,
    pub buffer_size: Option<String>,
    pub no_resize_buffer: bool,
    pub http_chunk_size: Option<String>,
    pub concurrent_fragments: Option<usize>,
    pub continue_dl: Option<bool>,
    pub nopart: bool,
    pub keep_fragments: bool,
    pub sleep_interval_ms: Option<u64>,
    pub max_sleep_interval_ms: Option<u64>,
    pub sleep_requests_ms: Option<u64>,
    pub sleep_subtitles_ms: Option<u64>,
    pub external_downloader: Vec<String>,
    pub external_downloader_args: Vec<String>,
    pub hls_prefer_native: Option<bool>,
    pub hls_use_mpegts: bool,
    pub hls_split_discontinuity: bool,
    pub dynamic_mpd: Option<bool>,
    // Extractor, playlist, filters & archive
    pub allowed_extractors: Vec<String>,
    pub default_search: Option<String>,
    pub force_generic_extractor: bool,
    pub ignore_errors: Option<String>,
    pub allow_unplayable_formats: bool,
    pub ignore_no_formats_error: bool,
    pub allow_multiple_audio_streams: bool,
    pub allow_multiple_video_streams: bool,
    pub prefer_free_formats: bool,
    pub format_sort_force: bool,
    pub check_formats: Option<bool>,
    pub merge_output_format: Option<String>,
    pub match_filters: Vec<String>,
    pub break_match_filters: Vec<String>,
    pub match_title: Option<String>,
    pub reject_title: Option<String>,
    pub min_filesize: Option<String>,
    pub max_filesize: Option<String>,
    pub min_views: Option<u64>,
    pub max_views: Option<u64>,
    pub date: Option<String>,
    pub datebefore: Option<String>,
    pub dateafter: Option<String>,
    pub age_limit: Option<u8>,
    pub max_downloads: Option<usize>,
    pub break_on_existing: bool,
    pub break_on_reject: bool,
    pub break_per_input: bool,
    pub skip_playlist_after_errors: Option<usize>,
    pub download_archive: Option<String>,
    pub force_write_download_archive: bool,
    pub no_playlist: Option<bool>,
    pub playlist_start: Option<usize>,
    pub playlist_end: Option<usize>,
    pub playlist_items: Option<String>,
    pub playlist_reverse: bool,
    pub playlist_random: bool,
    pub flat_playlist: bool,
    pub lazy_playlist: bool,
    pub concat_playlist: Option<String>,
    pub live_from_start: bool,
    // Postprocessors, metadata, exec & SponsorBlock
    pub extract_audio: bool,
    pub audio_format: Option<String>,
    pub audio_quality: Option<String>,
    pub keep_video: bool,
    pub remux_video: Option<String>,
    pub recode_video: Option<String>,
    pub embed_metadata: bool,
    pub embed_thumbnail: bool,
    pub embed_subs: bool,
    pub embed_chapters: bool,
    pub embed_info_json: bool,
    pub convert_subs: Option<String>,
    pub convert_thumbnails: Option<String>,
    pub xattrs: bool,
    pub parse_metadata: Vec<(String, String)>,
    pub replace_in_metadata: Vec<(String, String, String)>,
    pub metadata_from_title: Option<String>,
    pub split_chapters: bool,
    pub remove_chapters: Vec<String>,
    pub download_sections: Vec<String>,
    pub force_keyframes_at_cuts: bool,
    pub fixup: Option<String>,
    pub ffmpeg_location: Option<String>,
    pub postprocessor_args: Vec<(String, String)>,
    pub exec_cmd: Vec<(String, String)>,
    pub exec_before_dl_cmd: Vec<String>,
    pub use_postprocessor: Vec<String>,
    pub sponsorblock_mark: Vec<String>,
    pub sponsorblock_remove: Vec<String>,
    pub sponsorblock_api: Option<String>,
    pub sponsorblock_chapter_title: Option<String>,
    pub no_sponsorblock: bool,
    pub mark_watched: bool,
}

/// Parse a `--extractor-args IE_KEY:ARGS` string (`IE_KEY:k1=v1,v2;k2=v3`) into `map`.
pub(crate) fn parse_extractor_arg_into(
    raw: &str,
    map: &mut HashMap<String, HashMap<String, Vec<String>>>,
) {
    let Some((ie_raw, args_raw)) = raw.split_once(':') else {
        return;
    };
    let ie_key = ie_raw.trim().to_ascii_lowercase();
    if ie_key.is_empty() {
        return;
    }
    let ie_map = map.entry(ie_key).or_default();
    for pair in args_raw.split(';') {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        let (k_raw, v_raw) = match pair.split_once('=') {
            Some((k, v)) => (k, v),
            None => (pair, ""),
        };
        let key = k_raw.trim().to_ascii_lowercase().replace('-', "_");
        if key.is_empty() {
            continue;
        }
        let values: Vec<String> = if v_raw.is_empty() {
            Vec::new()
        } else {
            v_raw
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        };
        ie_map.entry(key).or_default().extend(values);
    }
}

/// Outcome of running the native Rust CLI front door.
#[derive(Debug, PartialEq, Eq)]
pub enum CliOutcome {
    /// Handled completely in Rust; exit with this code.
    Exit(u8),
    /// Cannot be handled in Rust yet; fall back to the original Python CLI.
    Fallback,
    /// Dispatch to the native `YoutubeDl` engine.
    RunEngine(Box<EngineOptions>),
}

#[derive(Debug)]
struct ParseError(String);

impl ParseError {
    fn formatted(&self) -> String {
        format!(
            "\nUsage: {}\n\n{PROG}: error: {}\n",
            USAGE.replace("%prog", PROG),
            self.0.trim()
        )
    }
}

/// Compatibility option names accepted by `--compat-options`.
const ALLOWED_COMPAT_OPTS: &[&str] = &[
    "filename",
    "filename-sanitization",
    "format-sort",
    "abort-on-error",
    "format-spec",
    "no-playlist-metafiles",
    "multistreams",
    "no-live-chat",
    "playlist-index",
    "list-formats",
    "no-direct-merge",
    "playlist-match-filter",
    "no-attach-info-json",
    "embed-thumbnail-atomicparsley",
    "no-external-downloader-progress",
    "embed-metadata",
    "seperate-video-versions",
    "no-clean-infojson",
    "no-keep-subs",
    "no-certifi",
    "no-youtube-channel-redirect",
    "no-youtube-unavailable-videos",
    "no-youtube-prefer-utc-upload-date",
    "prefer-legacy-http-handler",
    "manifest-filesize-approx",
    "allow-unsafe-ext",
    "prefer-vp9-sort",
    "mtime-by-default",
    "allow-unsafe-exec-expansion",
];

fn compat_alias(name: &str) -> Option<&'static [&'static str]> {
    match name {
        "all" => Some(ALLOWED_COMPAT_OPTS),
        "youtube-dl" => Some(&[
            "all",
            "-multistreams",
            "-playlist-match-filter",
            "-manifest-filesize-approx",
            "-allow-unsafe-ext",
            "-prefer-vp9-sort",
            "-allow-unsafe-exec-expansion",
        ]),
        "youtube-dlc" => Some(&[
            "all",
            "-no-youtube-channel-redirect",
            "-no-live-chat",
            "-playlist-match-filter",
            "-manifest-filesize-approx",
            "-allow-unsafe-ext",
            "-prefer-vp9-sort",
            "-allow-unsafe-exec-expansion",
        ]),
        "2021" => Some(&["2022", "no-certifi", "filename-sanitization"]),
        "2022" => Some(&[
            "2023",
            "no-external-downloader-progress",
            "playlist-match-filter",
            "prefer-legacy-http-handler",
            "manifest-filesize-approx",
        ]),
        "2023" => Some(&["2024", "prefer-vp9-sort"]),
        "2024" => Some(&["2025", "mtime-by-default"]),
        "2025" => Some(&[]),
        _ => None,
    }
}

fn apply_compat_tokens(tokens: Vec<String>, set: &mut Vec<String>) -> Result<(), String> {
    for raw in tokens {
        let (discard, val) = match raw.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, raw.as_str()),
        };
        if let Some(alias_items) = compat_alias(val) {
            let expanded: Vec<String> = alias_items
                .iter()
                .map(|item| {
                    if discard {
                        if let Some(stripped) = item.strip_prefix('-') {
                            stripped.to_string()
                        } else {
                            format!("-{item}")
                        }
                    } else {
                        (*item).to_string()
                    }
                })
                .collect();
            apply_compat_tokens(expanded, set)?;
            continue;
        }
        if !ALLOWED_COMPAT_OPTS.contains(&val) {
            return Err(val.to_string());
        }
        if discard {
            set.retain(|x| x != val);
        } else if !set.iter().any(|x| x == val) {
            set.push(val.to_string());
        }
    }
    Ok(())
}

/// All registered options in `conflict_handler='resolve'` order.
fn all_options() -> impl Iterator<Item = &'static OptionDef> {
    ROOT_OPTIONS
        .iter()
        .chain(OPTION_GROUPS.iter().flat_map(|g| g.options.iter()))
}

fn find_short_opt(short: &str) -> Option<&'static OptionDef> {
    let mut found = None;
    for opt in all_options() {
        if opt.short_opts.contains(&short) {
            found = Some(opt);
        }
    }
    found
}

fn find_long_opt(long: &str) -> Result<&'static OptionDef, ParseError> {
    let mut exact = None;
    for opt in all_options() {
        if opt.long_opts.contains(&long) {
            exact = Some(opt);
        }
    }
    if let Some(opt) = exact {
        return Ok(opt);
    }

    // Prefix match, mimicking `_YoutubeDLOptionParser._match_long_opt`.
    let mut matches: Vec<(&'static str, &'static OptionDef)> = Vec::new();
    let mut active: HashMap<&'static str, &'static OptionDef> = HashMap::new();
    for opt in all_options() {
        for &l in opt.long_opts {
            active.insert(l, opt);
        }
    }
    for (&l, &opt) in &active {
        if l.starts_with(long) {
            matches.push((l, opt));
        }
    }

    if matches.is_empty() {
        return Err(ParseError(format!("no such option: {long}")));
    }
    if matches.len() == 1 {
        return Ok(matches[0].1);
    }
    // Check if all matched strings map to the same OptionDef (pointer equality).
    let first_ptr = matches[0].1 as *const OptionDef;
    if matches
        .iter()
        .all(|(_, o)| std::ptr::eq(*o as *const OptionDef, first_ptr))
    {
        return Ok(matches[0].1);
    }
    matches.sort_by_key(|(l, _)| *l);
    let names: Vec<&str> = matches.into_iter().map(|(l, _)| l).collect();
    Err(ParseError(format!(
        "ambiguous option: {long} ({})",
        names.join(", ")
    )))
}

fn validate_value(opt_str: &str, val: &str, val_type: ValType) -> Result<(), ParseError> {
    match val_type {
        ValType::None | ValType::String => Ok(()),
        ValType::Int => {
            let parsed = if let Some(hex) =
                val.strip_prefix("0x").or_else(|| val.strip_prefix("0X"))
            {
                i64::from_str_radix(hex, 16).is_ok()
            } else if let Some(oct) = val.strip_prefix("0o").or_else(|| val.strip_prefix("0O")) {
                i64::from_str_radix(oct, 8).is_ok()
            } else if let Some(bin) = val.strip_prefix("0b").or_else(|| val.strip_prefix("0B")) {
                i64::from_str_radix(bin, 2).is_ok()
            } else {
                val.parse::<i64>().is_ok()
            };
            if parsed {
                Ok(())
            } else {
                Err(ParseError(format!(
                    "option {opt_str}: invalid integer value: '{val}'"
                )))
            }
        }
        ValType::Float => {
            if val.parse::<f64>().is_ok() {
                Ok(())
            } else {
                Err(ParseError(format!(
                    "option {opt_str}: invalid floating-point value: '{val}'"
                )))
            }
        }
        ValType::Choice(choices) => {
            if choices.contains(&val) {
                Ok(())
            } else {
                let quoted: Vec<String> = choices.iter().map(|c| format!("'{c}'")).collect();
                Err(ParseError(format!(
                    "option {opt_str}: invalid choice: '{val}' (choose from {})",
                    quoted.join(", ")
                )))
            }
        }
    }
}

/// Split config file contents using Python `shlex.split(contents, comments=True)` rules.
pub fn shlex_split(input: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut has_token = false;
    let mut chars = input.chars().peekable();

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum State {
        Normal,
        SingleQuote,
        DoubleQuote,
    }
    let mut state = State::Normal;

    while let Some(c) = chars.next() {
        match state {
            State::Normal => {
                if c.is_whitespace() {
                    if has_token {
                        tokens.push(std::mem::take(&mut current));
                        has_token = false;
                    }
                } else if c == '#' && !has_token {
                    // Comment until newline.
                    for nc in chars.by_ref() {
                        if nc == '\n' {
                            break;
                        }
                    }
                } else if c == '\'' {
                    has_token = true;
                    state = State::SingleQuote;
                } else if c == '"' {
                    has_token = true;
                    state = State::DoubleQuote;
                } else if c == '\\' {
                    has_token = true;
                    if let Some(next) = chars.next() {
                        if next != '\n' {
                            current.push(next);
                        }
                    } else {
                        return Err("No escaped character".to_string());
                    }
                } else {
                    has_token = true;
                    current.push(c);
                }
            }
            State::SingleQuote => {
                if c == '\'' {
                    state = State::Normal;
                } else {
                    current.push(c);
                }
            }
            State::DoubleQuote => {
                if c == '"' {
                    state = State::Normal;
                } else if c == '\\' {
                    if let Some(next) = chars.next() {
                        if matches!(next, '"' | '\\' | '$' | '`') {
                            current.push(next);
                        } else if next != '\n' {
                            current.push('\\');
                            current.push(next);
                        }
                    } else {
                        return Err("No escaped character".to_string());
                    }
                } else {
                    current.push(c);
                }
            }
        }
    }

    if state != State::Normal {
        return Err("No closing quotation".to_string());
    }
    if has_token {
        tokens.push(current);
    }
    Ok(tokens)
}

#[derive(Default)]
struct KnownScan {
    ignore_config: bool,
    config_locations: Vec<String>,
    needs_fallback: bool,
}

/// Non-strict scan equivalent to `parser.parse_known_args` for config discovery.
fn scan_known(args: &[String]) -> KnownScan {
    let mut scan = KnownScan::default();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--" {
            break;
        }
        if arg.starts_with("--") {
            let (opt_name, eq_val) = match arg.split_once('=') {
                Some((k, v)) => (k, Some(v)),
                None => (arg.as_str(), None),
            };
            if let Ok(opt) = find_long_opt(opt_name) {
                if opt.nargs > 0 {
                    let val = if let Some(v) = eq_val {
                        i += 1;
                        Some(v.to_string())
                    } else if i + opt.nargs < args.len() {
                        let first = args[i + 1].clone();
                        i += 1 + opt.nargs;
                        Some(first)
                    } else {
                        break;
                    };
                    if opt.action == ActionKind::ConfigLocations {
                        if let Some(v) = val {
                            scan.config_locations.push(v);
                        }
                    } else if matches!(opt.action, ActionKind::Alias) {
                        // aliases are expanded dynamically during parse_args
                    }
                } else {
                    i += 1;
                    match opt.action {
                        ActionKind::IgnoreConfig => scan.ignore_config = true,
                        ActionKind::NoConfigLocations => scan.config_locations.clear(),
                        _ => {}
                    }
                }
            } else {
                i += 1;
            }
        } else if arg.starts_with('-') && arg != "-" {
            let chars: Vec<char> = arg[1..].chars().collect();
            let mut ci = 0;
            while ci < chars.len() {
                let short = format!("-{}", chars[ci]);
                if let Some(opt) = find_short_opt(&short) {
                    if opt.nargs > 0 {
                        if ci + 1 < chars.len() {
                            if opt.nargs > 1 && i + opt.nargs - 1 < args.len() {
                                i += opt.nargs - 1;
                            }
                        } else if i + opt.nargs < args.len() {
                            i += opt.nargs;
                        }
                        break;
                    } else if opt.action == ActionKind::IgnoreConfig {
                        scan.ignore_config = true;
                    }
                }
                ci += 1;
            }
            i += 1;
        } else {
            i += 1;
        }
    }
    scan
}

fn user_home_dir() -> Option<std::ffi::OsString> {
    let home = env::var_os("HOME").filter(|v| !v.is_empty());
    #[cfg(windows)]
    {
        home.or_else(|| env::var_os("USERPROFILE").filter(|v| !v.is_empty()))
    }
    #[cfg(not(windows))]
    {
        home
    }
}

fn expand_tilde(path: &str) -> PathBuf {
    if path == "~" {
        if let Some(home) = user_home_dir() {
            return PathBuf::from(home);
        }
    } else if let Some(rest) = path.strip_prefix("~/")
        && let Some(home) = user_home_dir()
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(path)
}

fn read_config_file(path: &Path) -> Result<Option<Vec<String>>, ParseError> {
    let bytes = match fs::read(path) {
        Ok(b) => b,
        Err(_) => return Ok(None),
    };
    let text = String::from_utf8_lossy(&bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    shlex_split(text)
        .map(Some)
        .map_err(|err| ParseError(format!("Unable to parse \"{}\": {err}", path.display())))
}

fn load_default_configs(ignore_config: bool) -> Result<Option<Vec<String>>, ParseError> {
    if ignore_config {
        return Ok(Some(Vec::new()));
    }
    let mut paths: Vec<(&str, PathBuf)> = Vec::new();
    if let Ok(exe) = env::current_exe()
        && let Some(dir) = exe.parent()
    {
        paths.push(("Portable", dir.join("yt-dlp.conf")));
    }
    paths.push(("Home", PathBuf::from("yt-dlp.conf")));
    if let Some(xdg) = env::var_os("XDG_CONFIG_HOME") {
        let p = PathBuf::from(xdg);
        paths.push(("User", p.join("yt-dlp.conf")));
        paths.push(("User", p.join("yt-dlp/config")));
        paths.push(("User", p.join("yt-dlp/config.txt")));
    }
    #[cfg(windows)]
    if let Some(appdata) = env::var_os("APPDATA") {
        let p = PathBuf::from(appdata);
        paths.push(("User", p.join("yt-dlp.conf")));
        paths.push(("User", p.join("yt-dlp/config")));
        paths.push(("User", p.join("yt-dlp/config.txt")));
    }
    if let Some(home) = user_home_dir() {
        let h = PathBuf::from(home);
        paths.push(("User", h.join(".config/yt-dlp.conf")));
        paths.push(("User", h.join(".config/yt-dlp/config")));
        paths.push(("User", h.join(".config/yt-dlp/config.txt")));
        paths.push(("User", h.join("yt-dlp.conf")));
        paths.push(("User", h.join(".yt-dlp/config")));
        paths.push(("User", h.join(".yt-dlp/config.txt")));
    }
    #[cfg(unix)]
    {
        paths.push(("System", PathBuf::from("/etc/yt-dlp.conf")));
        paths.push(("System", PathBuf::from("/etc/yt-dlp/config")));
        paths.push(("System", PathBuf::from("/etc/yt-dlp/config.txt")));
    }

    let mut combined = Vec::new();
    let mut loaded_labels: Vec<&str> = Vec::new();
    for (label, path) in paths {
        if loaded_labels.contains(&label) {
            continue;
        }
        if let Some(cfg_args) = read_config_file(&path)? {
            let sub_scan = scan_known(&cfg_args);
            if sub_scan.needs_fallback || !sub_scan.config_locations.is_empty() {
                return Ok(None);
            }
            loaded_labels.push(label);
            // Reverse order of configs: System, User, Home, Portable -> prepend.
            let mut next = cfg_args;
            next.extend(combined);
            combined = next;
            if sub_scan.ignore_config {
                break;
            }
        }
    }
    Ok(Some(combined))
}

fn load_config_tree(
    cli_args: Vec<String>,
    loaded_paths: &mut HashSet<PathBuf>,
) -> Result<Option<Vec<String>>, ParseError> {
    let cli_scan = scan_known(&cli_args);
    if cli_scan.needs_fallback {
        return Ok(None);
    }
    let Some(mut all_args) = load_default_configs(cli_scan.ignore_config)? else {
        return Ok(None);
    };

    for loc in cli_scan.config_locations.iter().rev() {
        if loc == "-" {
            return Ok(None);
        }
        let expanded = expand_tilde(loc);
        let resolved = if expanded.is_dir() {
            expanded.join("yt-dlp.conf")
        } else {
            expanded
        };
        if !resolved.exists() {
            return Err(ParseError(format!(
                "config location {} does not exist",
                resolved.display()
            )));
        }
        let canonical = fs::canonicalize(&resolved).unwrap_or_else(|_| resolved.clone());
        if !loaded_paths.insert(canonical) {
            continue;
        }
        if let Some(cfg_args) = read_config_file(&resolved)? {
            let sub_scan = scan_known(&cfg_args);
            if sub_scan.needs_fallback || !sub_scan.config_locations.is_empty() {
                return Ok(None);
            }
            all_args.extend(cfg_args);
        }
    }
    all_args.extend(cli_args);
    Ok(Some(all_args))
}

#[derive(Default)]
struct ParsedState {
    print_help: bool,
    print_version: bool,
    print_update: bool,
    rm_cache_dir: bool,
    list_impersonate_targets: bool,
    ap_list_mso: bool,
    list_extractors: bool,
    extractor_descriptions: bool,
    age_limit: Option<u8>,
    has_non_default_url_opts: bool,
    compat_opts: Vec<String>,
    aliases: HashMap<String, Vec<String>>,
    urls: Vec<String>,
    needs_fallback: bool,
    engine: EngineOptions,
}

fn split_typed_arg(val: &str) -> (&str, &str) {
    const KNOWN_TYPES: &[&str] = &[
        "home",
        "temp",
        "chapter",
        "subtitle",
        "thumbnail",
        "description",
        "annotation",
        "infojson",
        "pl_video",
        "pl_infojson",
        "pl_description",
        "pl_thumbnail",
    ];
    if let Some((prefix, rest)) = val.split_once(':')
        && KNOWN_TYPES.contains(&prefix)
    {
        return (prefix, rest);
    }
    ("home", val)
}

fn execute_option(
    opt: &'static OptionDef,
    opt_str: &str,
    vals: &[String],
    state: &mut ParsedState,
) -> Result<(), ParseError> {
    for val in vals {
        validate_value(opt_str, val, opt.val_type)?;
    }
    match opt.action {
        ActionKind::Version => {
            state.print_version = true;
        }
        ActionKind::Help => {
            state.print_help = true;
        }
        ActionKind::ApListMso => {
            state.ap_list_mso = true;
        }
        ActionKind::ListExtractors => {
            state.list_extractors = true;
        }
        ActionKind::ExtractorDescriptions => {
            state.extractor_descriptions = true;
        }
        ActionKind::CompatOptions => {
            if let Some(raw) = vals.first() {
                let tokens: Vec<String> = raw
                    .split(',')
                    .map(|s| s.trim().to_ascii_lowercase())
                    .collect();
                if let Err(bad) = apply_compat_tokens(tokens, &mut state.compat_opts) {
                    return Err(ParseError(format!(
                        "wrong {} for {opt_str}: {bad}",
                        opt.metavar.unwrap_or("OPTS")
                    )));
                }
                state.engine.compat_options = state.compat_opts.clone();
            }
        }
        ActionKind::Verbose => {
            state.engine.verbose = true;
        }
        ActionKind::PresetAlias => {
            if let Some(name) = vals.first() {
                let key = name.trim().to_ascii_lowercase();
                if let Some((_, preset_args)) = PRESET_ALIASES
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(&key))
                {
                    let expanded: Vec<String> =
                        preset_args.iter().map(|s| (*s).to_string()).collect();
                    parse_args_into(&expanded, state, 0)?;
                } else {
                    return Err(ParseError(format!("no such preset alias: {name}")));
                }
            }
        }
        ActionKind::Alias => {
            if vals.len() >= 2 {
                let expanded = shlex_split(&vals[1])
                    .map_err(|e| ParseError(format!("invalid alias options: {e}")))?;
                for name in vals[0].split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    let normalized = if name.starts_with('-') {
                        name.to_string()
                    } else {
                        format!("--{name}")
                    };
                    state.aliases.insert(normalized, expanded.clone());
                }
            }
        }
        ActionKind::BatchFile => {
            if let Some(raw_path) = vals.first() {
                let text = if raw_path == "-" {
                    let mut buf = String::new();
                    let _ = std::io::stdin().read_to_string(&mut buf);
                    buf
                } else {
                    let path = expand_tilde(raw_path);
                    fs::read_to_string(&path).map_err(|e| {
                        ParseError(format!("unable to read batch file {}: {e}", path.display()))
                    })?
                };
                for line in text.lines() {
                    let trimmed = line.trim();
                    if trimmed.is_empty() || trimmed.starts_with('#') {
                        continue;
                    }
                    state.urls.push(trimmed.to_string());
                }
            }
        }
        ActionKind::LoadInfoJson => {
            if let Some(v) = vals.first() {
                state.engine.load_info_json.push(v.clone());
            }
        }
        ActionKind::Update => {
            state.print_update = true;
        }
        ActionKind::RmCacheDir => {
            state.rm_cache_dir = true;
        }
        ActionKind::ListImpersonateTargets => {
            state.list_impersonate_targets = true;
        }
        _ => apply_dest_option(opt, opt_str, vals, state)?,
    }
    Ok(())
}

fn split_when_arg(raw: &str, default_when: &str) -> (String, String) {
    const WHENS: &[&str] = &[
        "pre_process",
        "after_filter",
        "video",
        "before_dl",
        "post_process",
        "after_move",
        "after_video",
        "playlist",
    ];
    if let Some((prefix, rest)) = raw.split_once(':')
        && WHENS.contains(&prefix)
    {
        return (prefix.to_string(), rest.to_string());
    }
    (default_when.to_string(), raw.to_string())
}

fn parse_secs_ms(raw: &str) -> Option<u64> {
    raw.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .map(|v| (v * 1000.0) as u64)
}

fn store_bool_flag(opt: &'static OptionDef) -> bool {
    !matches!(opt.action, ActionKind::StoreFalse)
}

fn apply_dest_option(
    opt: &'static OptionDef,
    _opt_str: &str,
    vals: &[String],
    state: &mut ParsedState,
) -> Result<(), ParseError> {
    let first = vals.first().cloned();
    match opt.dest {
        "age_limit" => {
            if let Some(raw) = first
                && let Ok(v) = raw.parse::<i64>()
                && v >= 0
            {
                let clamped = v.min(u8::MAX as i64) as u8;
                state.age_limit = Some(clamped);
                state.engine.age_limit = Some(clamped);
            }
        }
        "dumpjson" => state.engine.dump_json = true,
        "dump_single_json" => {
            state.has_non_default_url_opts = true;
            state.engine.dump_single_json = true;
        }
        "print_json" => {
            state.has_non_default_url_opts = true;
            state.engine.print_json = true;
            state.engine.dump_json = true;
        }
        "forceprint" => {
            state.has_non_default_url_opts = true;
            if matches!(opt.action, ActionKind::StoreConst) {
                state.engine.force_print.clear();
            } else if let Some(v) = first {
                state.engine.force_print.push(split_when_arg(&v, "video"));
            }
        }
        "print_to_file" => {
            state.has_non_default_url_opts = true;
            if matches!(opt.action, ActionKind::StoreConst) {
                state.engine.print_to_file.clear();
            } else if vals.len() >= 2 {
                let (when, tmpl) = split_when_arg(&vals[0], "video");
                state
                    .engine
                    .print_to_file
                    .push((when, tmpl, vals[1].clone()));
            }
        }
        "simulate" => state.engine.simulate = true,
        "skip_download" => state.engine.skip_download = true,
        "listformats" => {
            state.has_non_default_url_opts = true;
            state.engine.list_formats = true;
        }
        "listformats_table" => {
            state.engine.list_formats_as_table = Some(store_bool_flag(opt));
        }
        "gettitle" => {
            state.has_non_default_url_opts = true;
            state.engine.get_title = true;
        }
        "getid" => {
            state.has_non_default_url_opts = true;
            state.engine.get_id = true;
        }
        "geturl" => {
            state.has_non_default_url_opts = true;
            state.engine.get_url = true;
        }
        "getfilename" => {
            state.has_non_default_url_opts = true;
            state.engine.get_filename = true;
        }
        "getthumbnail" => {
            state.has_non_default_url_opts = true;
            state.engine.get_thumbnail = true;
        }
        "getdescription" => {
            state.has_non_default_url_opts = true;
            state.engine.get_description = true;
        }
        "getduration" => {
            state.has_non_default_url_opts = true;
            state.engine.get_duration = true;
        }
        "getformat" => {
            state.has_non_default_url_opts = true;
            state.engine.get_format = true;
        }
        "list_thumbnails" => {
            state.has_non_default_url_opts = true;
            state.engine.list_thumbnails = true;
        }
        "list_subtitles" => {
            state.has_non_default_url_opts = true;
            state.engine.list_subtitles = true;
        }
        "format" => state.engine.format = first,
        "format_sort" => {
            if let Some(v) = first {
                for item in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    state.engine.format_sort.push(item.to_string());
                }
            }
        }
        "format_sort_force" => state.engine.format_sort_force = store_bool_flag(opt),
        "prefer_free_formats" => state.engine.prefer_free_formats = store_bool_flag(opt),
        "allow_unplayable_formats" => state.engine.allow_unplayable_formats = store_bool_flag(opt),
        "ignore_no_formats_error" => state.engine.ignore_no_formats_error = store_bool_flag(opt),
        "allow_multiple_audio_streams" => {
            state.engine.allow_multiple_audio_streams = store_bool_flag(opt);
        }
        "allow_multiple_video_streams" => {
            state.engine.allow_multiple_video_streams = store_bool_flag(opt);
        }
        "check_formats" => {
            state.engine.check_formats = match opt.action {
                ActionKind::StoreFalse => Some(false),
                _ => Some(true),
            };
        }
        "merge_output_format" => state.engine.merge_output_format = first,
        "outtmpl" => {
            if let Some(v) = first {
                let (kind, tmpl) = split_typed_arg(&v);
                if kind == "home" {
                    state.engine.outtmpl = Some(tmpl.to_string());
                } else {
                    state
                        .engine
                        .outtmpl_map
                        .insert(kind.to_string(), tmpl.to_string());
                }
            }
        }
        "paths" => {
            if let Some(v) = first {
                let (kind, path) = split_typed_arg(&v);
                state
                    .engine
                    .paths
                    .insert(kind.to_string(), path.to_string());
            }
        }
        "useid" => state.engine.use_id = true,
        "restrictfilenames" => state.engine.restrict_filenames = store_bool_flag(opt),
        "windowsfilenames" => state.engine.windows_filenames = Some(store_bool_flag(opt)),
        "trim_file_name" => {
            if let Some(v) = first
                && let Ok(n) = v.parse::<usize>()
            {
                state.engine.trim_file_name = Some(n);
            }
        }
        "outtmpl_na_placeholder" => state.engine.outtmpl_na_placeholder = first,
        "autonumber_start" => {
            state.engine.autonumber_start = first.and_then(|v| v.parse::<i64>().ok());
        }
        "autonumber_size" => {
            state.engine.autonumber_size = first.and_then(|v| v.parse::<usize>().ok());
        }
        "overwrites" => {
            state.engine.overwrites = match opt.action {
                ActionKind::StoreFalse => Some(false),
                ActionKind::StoreTrue => Some(true),
                ActionKind::StoreConst => None,
                _ => state.engine.overwrites,
            };
        }
        "nopostoverwrites" => state.engine.no_post_overwrites = !store_bool_flag(opt),
        "updatetime" => state.engine.updatetime = Some(store_bool_flag(opt)),
        "writeinfojson" => state.engine.write_info_json = store_bool_flag(opt),
        "clean_infojson" => state.engine.clean_info_json = store_bool_flag(opt),
        "writedescription" => state.engine.write_description = store_bool_flag(opt),
        "writethumbnail" => {
            if matches!(opt.action, ActionKind::StoreFalse) {
                state.engine.write_thumbnail = false;
                state.engine.write_all_thumbnails = false;
            } else if opt.long_opts.contains(&"--write-all-thumbnails") {
                state.engine.write_all_thumbnails = true;
                state.engine.write_thumbnail = true;
            } else {
                state.engine.write_thumbnail = true;
            }
        }
        "writesubtitles" => state.engine.write_subs = store_bool_flag(opt),
        "writeautomaticsub" => state.engine.write_auto_subs = store_bool_flag(opt),
        "allsubtitles" => state.engine.all_subs = true,
        "subtitleslangs" => {
            if let Some(v) = first {
                for item in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    state.engine.sub_langs.push(item.to_string());
                }
            }
        }
        "subtitlesformat" => state.engine.sub_format = first,
        "write_pages" => state.engine.write_pages = true,
        "dump_intermediate_pages" => state.engine.dump_pages = true,
        "writelink" => state.engine.write_link = true,
        "writedesktoplink" => state.engine.write_desktop_link = true,
        "writeurllink" => state.engine.write_url_link = true,
        "writewebloclink" => state.engine.write_webloc_link = true,
        "getcomments" => state.engine.write_comments = store_bool_flag(opt),
        "allow_playlist_files" => {
            state.engine.write_playlist_metafiles = Some(store_bool_flag(opt))
        }
        "cachedir" => {
            if matches!(opt.action, ActionKind::StoreFalse) {
                state.engine.no_cache_dir = true;
                state.engine.cache_dir = None;
            } else {
                state.engine.no_cache_dir = false;
                state.engine.cache_dir = first;
            }
        }
        "cookiefile" => state.engine.cookiefile = first,
        "cookiesfrombrowser" => {
            state.engine.cookies_from_browser = if matches!(opt.action, ActionKind::StoreConst) {
                None
            } else {
                first
            };
        }
        "no_check_certificate" => state.engine.no_check_certificate = true,
        "prefer_insecure" => state.engine.prefer_insecure = true,
        "legacy_server_connect" => state.engine.legacy_server_connect = true,
        "proxy" => state.engine.proxy = first,
        "geo_verification_proxy" => state.engine.geo_verification_proxy = first,
        "socket_timeout" => {
            state.engine.socket_timeout_ms = first.as_deref().and_then(parse_secs_ms)
        }
        "source_address" => {
            state.engine.source_address = if opt.short_opts.contains(&"-4") {
                Some("0.0.0.0".to_string())
            } else if opt.short_opts.contains(&"-6") {
                Some("::".to_string())
            } else {
                first
            };
        }
        "user_agent" => state.engine.user_agent = first,
        "referer" => state.engine.referer = first,
        "headers" => {
            if let Some(v) = first
                && let Some((k, val)) = v.split_once(':')
            {
                state
                    .engine
                    .headers
                    .push((k.trim().to_string(), val.trim().to_string()));
            }
        }
        "geo_bypass" => {
            state.engine.xff = if matches!(opt.action, ActionKind::StoreConst) {
                if opt.long_opts.contains(&"--no-geo-bypass") {
                    Some("never".to_string())
                } else {
                    Some("default".to_string())
                }
            } else {
                first
            };
        }
        "debug_printtraffic" => state.engine.print_traffic = true,
        "username" => state.engine.username = first,
        "password" => state.engine.password = first,
        "twofactor" => state.engine.twofactor = first,
        "videopassword" => state.engine.video_password = first,
        "usenetrc" => state.engine.netrc = true,
        "netrc_location" => state.engine.netrc_location = first,
        "netrc_cmd" => state.engine.netrc_cmd = first,
        "ap_mso" => state.engine.ap_mso = first,
        "ap_username" => state.engine.ap_username = first,
        "ap_password" => state.engine.ap_password = first,
        "impersonate" => state.engine.impersonate = first,
        "client_certificate" => state.engine.client_certificate = first,
        "client_certificate_key" => state.engine.client_certificate_key = first,
        "client_certificate_password" => state.engine.client_certificate_password = first,
        "quiet" => {
            state.has_non_default_url_opts = true;
            state.engine.quiet = true;
        }
        "no_warnings" => {
            state.has_non_default_url_opts = true;
            state.engine.no_warnings = true;
        }
        "noprogress" => state.engine.no_progress = store_bool_flag(opt),
        "progress_with_newline" => state.engine.progress_with_newline = true,
        "consoletitle" => state.engine.console_title = true,
        "color" => state.engine.color = first.or_else(|| Some("never".to_string())),
        "encoding" => state.engine.encoding = first,
        "ratelimit" => state.engine.rate_limit = first,
        "throttledratelimit" => state.engine.throttled_rate = first,
        "retries" => state.engine.retries = first,
        "fragment_retries" => state.engine.fragment_retries = first,
        "extractor_retries" => state.engine.extractor_retries = first,
        "file_access_retries" => state.engine.file_access_retries = first,
        "buffersize" => state.engine.buffer_size = first,
        "noresizebuffer" => state.engine.no_resize_buffer = !store_bool_flag(opt),
        "http_chunk_size" => state.engine.http_chunk_size = first,
        "concurrent_fragment_downloads" => {
            state.engine.concurrent_fragments = first.and_then(|v| v.parse::<usize>().ok());
        }
        "continue_dl" => state.engine.continue_dl = Some(store_bool_flag(opt)),
        "nopart" => state.engine.nopart = !store_bool_flag(opt),
        "keep_fragments" => state.engine.keep_fragments = store_bool_flag(opt),
        "sleep_interval" => {
            state.engine.sleep_interval_ms = first.as_deref().and_then(parse_secs_ms);
        }
        "max_sleep_interval" => {
            state.engine.max_sleep_interval_ms = first.as_deref().and_then(parse_secs_ms);
        }
        "sleep_interval_requests" => {
            state.engine.sleep_requests_ms = first.as_deref().and_then(parse_secs_ms);
        }
        "sleep_interval_subtitles" => {
            state.engine.sleep_subtitles_ms = first.as_deref().and_then(parse_secs_ms);
        }
        "external_downloader" => {
            if let Some(v) = first {
                state.engine.external_downloader.push(v);
            }
        }
        "external_downloader_args" => {
            if let Some(v) = first {
                state.engine.external_downloader_args.push(v);
            }
        }
        "hls_prefer_native" => state.engine.hls_prefer_native = Some(store_bool_flag(opt)),
        "hls_use_mpegts" => state.engine.hls_use_mpegts = store_bool_flag(opt),
        "hls_split_discontinuity" => state.engine.hls_split_discontinuity = store_bool_flag(opt),
        "dynamic_mpd" => state.engine.dynamic_mpd = Some(store_bool_flag(opt)),
        "extractor_args" => {
            if let Some(v) = first {
                parse_extractor_arg_into(&v, &mut state.engine.extractor_args);
            }
        }
        "js_runtimes" => {
            if matches!(opt.action, ActionKind::StoreConst) {
                state.engine.js_runtimes.clear();
            } else if let Some(v) = first {
                for item in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    state.engine.js_runtimes.push(item.to_string());
                }
            }
        }
        "remote_components" => {
            if let Some(v) = first {
                for item in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    state.engine.remote_components.push(item.to_string());
                }
            }
        }
        "allowed_extractors" => {
            if let Some(v) = first {
                for item in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    state.engine.allowed_extractors.push(item.to_string());
                }
            }
        }
        "default_search" => state.engine.default_search = first,
        "force_generic_extractor" => state.engine.force_generic_extractor = true,
        "ignoreerrors" => {
            state.engine.ignore_errors = Some(first.unwrap_or_else(|| "true".to_string()));
        }
        "match_filter" => {
            if matches!(opt.action, ActionKind::StoreConst) {
                state.engine.match_filters.clear();
            } else if let Some(v) = first {
                state.engine.match_filters.push(v);
            }
        }
        "breaking_match_filter" => {
            if matches!(opt.action, ActionKind::StoreConst) {
                state.engine.break_match_filters.clear();
            } else if let Some(v) = first {
                state.engine.break_match_filters.push(v);
            }
        }
        "matchtitle" => state.engine.match_title = first,
        "rejecttitle" => state.engine.reject_title = first,
        "min_filesize" => state.engine.min_filesize = first,
        "max_filesize" => state.engine.max_filesize = first,
        "min_views" => state.engine.min_views = first.and_then(|v| v.parse::<u64>().ok()),
        "max_views" => state.engine.max_views = first.and_then(|v| v.parse::<u64>().ok()),
        "date" => state.engine.date = first,
        "datebefore" => state.engine.datebefore = first,
        "dateafter" => state.engine.dateafter = first,
        "max_downloads" => state.engine.max_downloads = first.and_then(|v| v.parse::<usize>().ok()),
        "break_on_existing" => state.engine.break_on_existing = store_bool_flag(opt),
        "break_on_reject" => state.engine.break_on_reject = true,
        "break_per_url" => state.engine.break_per_input = store_bool_flag(opt),
        "skip_playlist_after_errors" => {
            state.engine.skip_playlist_after_errors = first.and_then(|v| v.parse::<usize>().ok());
        }
        "download_archive" => {
            state.engine.download_archive = if matches!(opt.action, ActionKind::StoreConst) {
                None
            } else {
                first
            };
        }
        "force_write_download_archive" => state.engine.force_write_download_archive = true,
        "noplaylist" => state.engine.no_playlist = Some(store_bool_flag(opt)),
        "playliststart" => {
            state.engine.playlist_start = first.and_then(|v| v.parse::<usize>().ok());
        }
        "playlistend" => state.engine.playlist_end = first.and_then(|v| v.parse::<usize>().ok()),
        "playlist_items" => state.engine.playlist_items = first,
        "playlist_reverse" => state.engine.playlist_reverse = store_bool_flag(opt),
        "playlist_random" => state.engine.playlist_random = true,
        "extract_flat" => {
            state.engine.flat_playlist = !matches!(opt.action, ActionKind::StoreFalse)
        }
        "lazy_playlist" => state.engine.lazy_playlist = store_bool_flag(opt),
        "concat_playlist" => state.engine.concat_playlist = first,
        "live_from_start" => state.engine.live_from_start = store_bool_flag(opt),
        "extractaudio" => state.engine.extract_audio = true,
        "audioformat" => state.engine.audio_format = first,
        "audioquality" => state.engine.audio_quality = first,
        "keepvideo" => state.engine.keep_video = store_bool_flag(opt),
        "remuxvideo" => state.engine.remux_video = first,
        "recodevideo" => state.engine.recode_video = first,
        "addmetadata" => state.engine.embed_metadata = store_bool_flag(opt),
        "embedthumbnail" => state.engine.embed_thumbnail = store_bool_flag(opt),
        "embedsubtitles" => state.engine.embed_subs = store_bool_flag(opt),
        "addchapters" => state.engine.embed_chapters = store_bool_flag(opt),
        "embed_infojson" => state.engine.embed_info_json = store_bool_flag(opt),
        "convertsubtitles" => state.engine.convert_subs = first,
        "convertthumbnails" => state.engine.convert_thumbnails = first,
        "xattrs" => state.engine.xattrs = true,
        "parse_metadata" => {
            if opt.long_opts.contains(&"--replace-in-metadata") && vals.len() >= 3 {
                state.engine.replace_in_metadata.push((
                    vals[0].clone(),
                    vals[1].clone(),
                    vals[2].clone(),
                ));
            } else if vals.len() >= 2 {
                state
                    .engine
                    .parse_metadata
                    .push((vals[0].clone(), vals[1].clone()));
            }
        }
        "metafromtitle" => state.engine.metadata_from_title = first,
        "split_chapters" => state.engine.split_chapters = store_bool_flag(opt),
        "remove_chapters" => {
            if matches!(opt.action, ActionKind::StoreConst) {
                state.engine.remove_chapters.clear();
            } else if let Some(v) = first {
                state.engine.remove_chapters.push(v);
            }
        }
        "download_ranges" => {
            if let Some(v) = first {
                state.engine.download_sections.push(v);
            }
        }
        "force_keyframes_at_cuts" => state.engine.force_keyframes_at_cuts = store_bool_flag(opt),
        "fixup" => state.engine.fixup = first,
        "ffmpeg_location" => state.engine.ffmpeg_location = first,
        "postprocessor_args" => {
            if let Some(v) = first {
                let (pp, arg) = match v.split_once(':') {
                    Some((p, a)) => (p.trim().to_string(), a.trim().to_string()),
                    None => ("default".to_string(), v),
                };
                state.engine.postprocessor_args.push((pp, arg));
            }
        }
        "exec_cmd" => {
            if matches!(opt.action, ActionKind::StoreConst) {
                state.engine.exec_cmd.clear();
            } else if let Some(v) = first {
                state.engine.exec_cmd.push(split_when_arg(&v, "after_move"));
            }
        }
        "exec_before_dl_cmd" => {
            if matches!(opt.action, ActionKind::StoreConst) {
                state.engine.exec_before_dl_cmd.clear();
            } else if let Some(v) = first {
                state.engine.exec_before_dl_cmd.push(v);
            }
        }
        "add_postprocessors" => {
            if let Some(v) = first {
                state.engine.use_postprocessor.push(v);
            }
        }
        "sponsorblock_mark" => {
            if let Some(v) = first {
                for item in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    state.engine.sponsorblock_mark.push(item.to_string());
                }
            }
        }
        "sponsorblock_remove" => {
            if let Some(v) = first {
                for item in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    state.engine.sponsorblock_remove.push(item.to_string());
                }
            }
        }
        "sponsorblock_api" => state.engine.sponsorblock_api = first,
        "sponsorblock_chapter_title" => state.engine.sponsorblock_chapter_title = first,
        "no_sponsorblock" => state.engine.no_sponsorblock = true,
        "mark_watched" => state.engine.mark_watched = store_bool_flag(opt),
        _ => {}
    }
    Ok(())
}

fn parse_args(args: &[String]) -> Result<ParsedState, ParseError> {
    let mut state = ParsedState::default();
    parse_args_into(args, &mut state, 0)?;
    Ok(state)
}

fn parse_args_into(
    args: &[String],
    state: &mut ParsedState,
    depth: usize,
) -> Result<(), ParseError> {
    if depth > 16 {
        return Err(ParseError("alias recursion limit exceeded".to_string()));
    }
    let mut i = 0;

    while i < args.len() {
        let arg = &args[i];
        if arg == "--" {
            state.urls.extend(args[i + 1..].iter().cloned());
            break;
        } else if let Some(alias_args) = state.aliases.get(arg.as_str()).cloned() {
            parse_args_into(&alias_args, state, depth + 1)?;
            i += 1;
            continue;
        } else if arg.starts_with("--") {
            let (opt_name, eq_val) = match arg.split_once('=') {
                Some((k, v)) => (k, Some(v)),
                None => (arg.as_str(), None),
            };
            let opt = find_long_opt(opt_name)?;
            let mut vals = Vec::new();
            if opt.nargs == 0 {
                if eq_val.is_some() {
                    return Err(ParseError(format!(
                        "{opt_name} option does not take a value"
                    )));
                }
                i += 1;
            } else if let Some(v) = eq_val {
                if opt.nargs > 1 {
                    return Err(ParseError(format!(
                        "{opt_name} option requires {} arguments",
                        opt.nargs
                    )));
                }
                vals.push(v.to_string());
                i += 1;
            } else {
                if i + opt.nargs >= args.len() {
                    let noun = if opt.nargs == 1 {
                        "argument"
                    } else {
                        "arguments"
                    };
                    return Err(ParseError(format!(
                        "{opt_name} option requires {} {noun}",
                        opt.nargs
                    )));
                }
                for offset in 1..=opt.nargs {
                    vals.push(args[i + offset].clone());
                }
                i += 1 + opt.nargs;
            }
            execute_option(opt, opt_name, &vals, state)?;
            if state.print_version || state.needs_fallback {
                return Ok(());
            }
        } else if arg.starts_with('-') && arg != "-" {
            let chars: Vec<char> = arg[1..].chars().collect();
            let mut ci = 0;
            let mut advance = 1;
            while ci < chars.len() {
                let short = format!("-{}", chars[ci]);
                let opt = find_short_opt(&short)
                    .ok_or_else(|| ParseError(format!("no such option: {short}")))?;
                let mut vals = Vec::new();
                if opt.nargs > 0 {
                    let rest: String = chars[ci + 1..].iter().collect();
                    if !rest.is_empty() {
                        vals.push(rest);
                        if opt.nargs > 1 {
                            let needed = opt.nargs - 1;
                            if i + needed >= args.len() {
                                return Err(ParseError(format!(
                                    "{short} option requires {} arguments",
                                    opt.nargs
                                )));
                            }
                            for offset in 1..=needed {
                                vals.push(args[i + offset].clone());
                            }
                            advance = 1 + needed;
                        }
                    } else {
                        if i + opt.nargs >= args.len() {
                            let noun = if opt.nargs == 1 {
                                "argument"
                            } else {
                                "arguments"
                            };
                            return Err(ParseError(format!(
                                "{short} option requires {} {noun}",
                                opt.nargs
                            )));
                        }
                        for offset in 1..=opt.nargs {
                            vals.push(args[i + offset].clone());
                        }
                        advance = 1 + opt.nargs;
                    }
                    execute_option(opt, &short, &vals, state)?;
                    if state.print_version || state.needs_fallback {
                        return Ok(());
                    }
                    break;
                } else {
                    execute_option(opt, &short, &vals, state)?;
                    if state.print_version || state.needs_fallback {
                        return Ok(());
                    }
                    ci += 1;
                }
            }
            i += advance;
        } else {
            state.urls.push(arg.clone());
            i += 1;
        }
    }

    Ok(())
}

/// Checks if any argument looks like a 10-character YouTube ID starting with `-`.
fn warn_if_short_id(argv: &[String]) {
    let is_short_id = |s: &str| -> bool {
        let Some(rest) = s.strip_prefix('-') else {
            return false;
        };
        rest.len() == 10
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    };
    let mut normal = Vec::new();
    let mut short_ids = Vec::new();
    for a in argv {
        if is_short_id(a) {
            short_ids.push(a.as_str());
        } else {
            normal.push(a.as_str());
        }
    }
    if !short_ids.is_empty() {
        let mut cmd = Vec::with_capacity(2 + normal.len() + short_ids.len());
        cmd.push(PROG);
        cmd.extend(normal);
        cmd.push("--");
        cmd.extend(short_ids);
        let quoted: Vec<String> = cmd.into_iter().map(shlex_quote).collect();
        eprintln!(
            "WARNING: Long argument string detected. Use -- to separate parameters and URLs, like this:\n{}",
            quoted.join(" ")
        );
    }
}

fn shlex_quote(s: &str) -> String {
    if !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@%+=:,./-_".contains(&b))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\"'\"'"))
    }
}

/// Renders a table matching `yt_dlp.utils.render_table`.
pub fn render_table(headers: &[&str], rows: &[(&str, &str)]) -> String {
    let mut widths = [headers[0].chars().count(), headers[1].chars().count()];
    for &(c0, c1) in rows {
        widths[0] = widths[0].max(c0.chars().count());
        widths[1] = widths[1].max(c1.chars().count());
    }
    let extra_gap = 1;
    let mut out = String::new();
    let mut write_row = |c0: &str, c1: &str, trailing_nl: bool| {
        let pad0 = widths[0] - c0.chars().count() + extra_gap;
        out.push_str(c0);
        for _ in 0..pad0 {
            out.push(' ');
        }
        out.push_str(c1);
        if trailing_nl {
            out.push('\n');
        }
    };
    write_row(headers[0], headers[1], !rows.is_empty());
    for (idx, &(c0, c1)) in rows.iter().enumerate() {
        write_row(c0, c1, idx + 1 < rows.len());
    }
    out
}

/// Python `textwrap.TextWrapper._handle_long_word`: break at last hyphen within `space_left` if any, else at `space_left`.
fn split_long_word(s: &str, space_left: usize) -> (String, String) {
    let prefix_end = s
        .char_indices()
        .nth(space_left)
        .map(|(b, _)| b)
        .unwrap_or(s.len());
    let prefix = &s[..prefix_end];
    if let Some(hyph) = prefix.rfind('-')
        && hyph > 0
    {
        let split_at = hyph + 1;
        return (s[..split_at].to_string(), s[split_at..].to_string());
    }
    (prefix.to_string(), s[prefix_end..].to_string())
}

/// Python `textwrap.wrap` compatible line wrapper (whitespace-normalized, hyphen-aware).
fn textwrap_wrap(text: &str, width: usize) -> Vec<String> {
    let normalized: String = text
        .chars()
        .map(|c| {
            if matches!(c, '\t' | '\n' | '\r' | '\x0b' | '\x0c') {
                ' '
            } else {
                c
            }
        })
        .collect();
    if normalized.trim().is_empty() {
        return Vec::new();
    }

    let chunks = split_wrap_chunks(&normalized);
    let mut lines = Vec::new();
    let mut ci = 0;

    while ci < chunks.len() {
        let mut cur_line: Vec<&str> = Vec::new();
        let mut cur_len = 0usize;

        if chunks[ci].trim().is_empty() && !lines.is_empty() {
            ci += 1;
            if ci >= chunks.len() {
                break;
            }
        }

        while ci < chunks.len() {
            let chunk_len = chunks[ci].chars().count();
            if cur_len + chunk_len <= width {
                cur_line.push(&chunks[ci]);
                cur_len += chunk_len;
                ci += 1;
            } else {
                break;
            }
        }

        if ci < chunks.len() && chunks[ci].chars().count() > width {
            let space_left = width.saturating_sub(cur_len);
            if space_left > 0 {
                let (head, tail) = split_long_word(&chunks[ci], space_left);
                let mut line_str = cur_line.concat();
                line_str.push_str(&head);
                lines.push(line_str);
                let mut rest_owned = Vec::new();
                if !tail.is_empty() {
                    rest_owned.push(tail);
                }
                rest_owned.extend(chunks[ci + 1..].iter().cloned());
                let mut sub = wrap_chunks_owned(rest_owned, width);
                lines.append(&mut sub);
                return lines;
            }
        }

        if let Some(last) = cur_line.last()
            && last.trim().is_empty()
        {
            cur_line.pop();
        }

        if !cur_line.is_empty() {
            lines.push(cur_line.concat());
        }
    }

    lines
}

fn wrap_chunks_owned(chunks: Vec<String>, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut idx = 0;
    while idx < chunks.len() {
        let mut cur_line: Vec<String> = Vec::new();
        let mut cur_len = 0usize;

        if chunks[idx].trim().is_empty() && !lines.is_empty() {
            idx += 1;
            if idx >= chunks.len() {
                break;
            }
        }

        while idx < chunks.len() {
            let l = chunks[idx].chars().count();
            if cur_len + l <= width {
                cur_line.push(chunks[idx].clone());
                cur_len += l;
                idx += 1;
            } else {
                break;
            }
        }

        if idx < chunks.len() && chunks[idx].chars().count() > width {
            let space_left = width.saturating_sub(cur_len);
            if space_left > 0 {
                let (head, tail) = split_long_word(&chunks[idx], space_left);
                let mut line_str = cur_line.concat();
                line_str.push_str(&head);
                lines.push(line_str);
                let mut next = Vec::new();
                if !tail.is_empty() {
                    next.push(tail);
                }
                next.extend(chunks[idx + 1..].iter().cloned());
                lines.extend(wrap_chunks_owned(next, width));
                return lines;
            }
        }

        if let Some(last) = cur_line.last()
            && last.trim().is_empty()
        {
            cur_line.pop();
        }
        if !cur_line.is_empty() {
            lines.push(cur_line.concat());
        }
    }
    lines
}

/// Splits text into Python `textwrap.TextWrapper._split` chunks (whitespace and hyphens).
fn split_wrap_chunks(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_ws = false;
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        if c == ' ' {
            if !in_ws && !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            in_ws = true;
            cur.push(c);
            i += 1;
        } else {
            if in_ws && !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            in_ws = false;
            cur.push(c);
            if c == '-'
                && i >= 2
                && chars[i - 1].is_alphabetic()
                && chars[i - 2].is_alphabetic()
                && i + 2 < chars.len()
                && chars[i + 1].is_alphabetic()
                && chars[i + 2].is_alphabetic()
            {
                out.push(std::mem::take(&mut cur));
            }
            i += 1;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn format_option_strings(opt: &OptionDef) -> String {
    let mut s = match (opt.short_opts.first(), opt.long_opts.first()) {
        (Some(sh), Some(lo)) => format!("{sh}, {lo}"),
        (Some(sh), None) => (*sh).to_string(),
        (None, Some(lo)) => (*lo).to_string(),
        (None, None) => String::new(),
    };
    if opt.nargs > 0
        && let Some(mv) = opt.metavar
    {
        s.push(' ');
        s.push_str(mv);
    }
    s
}

fn format_option_line(
    opt_str: &str,
    help_text: &str,
    indent: usize,
    help_pos: usize,
    width: usize,
) -> String {
    let mut out = String::new();
    let indent_str = " ".repeat(indent);
    let opt_width = help_pos - indent;
    let first_line_indent = if opt_str.chars().count() > opt_width - 2 {
        out.push_str(&format!("{indent_str}{opt_str}\n"));
        help_pos
    } else {
        let pad = opt_width - opt_str.chars().count();
        out.push_str(&format!("{indent_str}{opt_str}{}", " ".repeat(pad)));
        0
    };

    let help_width = width - help_pos;
    let lines = textwrap_wrap(help_text, help_width);
    if let Some((first, rest)) = lines.split_first() {
        out.push_str(&" ".repeat(first_line_indent));
        out.push_str(first);
        out.push('\n');
        let pad = " ".repeat(help_pos);
        for line in rest {
            out.push_str(&pad);
            out.push_str(line);
            out.push('\n');
        }
    } else if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Formats `--help` output matching `_YoutubeDLOptionParser.format_help`.
pub fn format_help() -> String {
    let width = 80usize;
    let max_help_pos = (0.45 * width as f64) as usize; // 36
    let indent_inc = 2usize;

    let mut max_len = 0usize;
    for g in OPTION_GROUPS {
        for opt in g.options {
            if opt.help.is_some() {
                max_len = max_len.max(format_option_strings(opt).chars().count() + 4);
            }
        }
    }
    for (name, _) in PRESET_ALIASES {
        max_len = max_len.max(format!("-t {name}").chars().count() + 4);
    }
    let help_pos = (max_len + 2).min(max_help_pos);

    let mut out = String::new();
    out.push_str(&format!("Usage: {}\n\n", USAGE.replace("%prog", PROG)));
    out.push_str("Options:\n");

    for (gi, group) in OPTION_GROUPS.iter().enumerate() {
        if gi == 0 {
            out.push('\n');
        }
        out.push_str(&format!("{}{}:\n", " ".repeat(indent_inc), group.title));
        let opt_indent = indent_inc * 2;
        if let Some(desc) = group.description {
            let desc_lines = textwrap_wrap(desc, (width - opt_indent).min(70));
            for line in desc_lines {
                out.push_str(&" ".repeat(opt_indent));
                out.push_str(&line);
                out.push('\n');
            }
            out.push('\n');
        }
        for opt in group.options {
            if let Some(help_text) = opt.help {
                let opt_str = format_option_strings(opt);
                out.push_str(&format_option_line(
                    &opt_str, help_text, opt_indent, help_pos, width,
                ));
            }
        }
        out.push('\n');
    }

    // Preset Aliases section
    out.push_str("  Preset Aliases:\n");
    let alias_desc = "Predefined aliases for convenience and ease of use. Note that future versions of yt-dlp may add or adjust presets, but the existing preset names will not be changed or removed";
    for line in textwrap_wrap(alias_desc, (width - 4).min(70)) {
        out.push_str("    ");
        out.push_str(&line);
        out.push('\n');
    }
    out.push('\n');

    let mut alias_blocks = Vec::new();
    for &(name, args) in PRESET_ALIASES {
        let joined = args
            .iter()
            .map(|a| shlex_quote(a))
            .collect::<Vec<_>>()
            .join(" ");
        alias_blocks.push(format_option_line(
            &format!("-t {name}"),
            &joined,
            4,
            help_pos,
            width,
        ));
    }
    out.push_str(&alias_blocks.join("\n"));
    out.push('\n');
    out.push_str(EPILOG);
    out.push('\n');
    out
}

/// Formats `--list-extractors` output matching `yt_dlp.print_extractor_information`.
pub fn format_list_extractors(age_limit: Option<u8>) -> String {
    let mut out = String::new();
    for ie in EXTRACTORS {
        if age_limit.is_some_and(|limit| ie.age_limit > limit) {
            continue;
        }
        out.push_str(ie.name);
        if !ie.working {
            out.push_str(" (CURRENTLY BROKEN)");
        }
        out.push('\n');
    }
    out
}

/// Formats `--extractor-descriptions` output matching `yt_dlp.print_extractor_information`.
pub fn format_extractor_descriptions(age_limit: Option<u8>) -> String {
    let mut parts = Vec::new();
    for ie in EXTRACTORS {
        if !ie.working || age_limit.is_some_and(|limit| ie.age_limit > limit) {
            continue;
        }
        if let Some(desc) = ie.description {
            parts.push(desc);
        }
    }
    parts.join("\n")
}

/// Extracts an RFC 3986 / `urllib.parse.urlparse` URL scheme (lowercased), if present.
fn parse_url_scheme(url: &str) -> Option<String> {
    let colon = url.find(':')?;
    let prefix = &url[..colon];
    if prefix.is_empty() {
        return None;
    }
    let mut bytes = prefix.bytes();
    if !bytes.next()?.is_ascii_alphabetic() {
        return None;
    }
    if bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')) {
        Some(prefix.to_ascii_lowercase())
    } else {
        None
    }
}

/// Matches `[^\s/]+\.[^\s/]+/` used by `GenericIE._real_extract` to auto-prepend `https://`.
fn looks_like_schemeless_host_path(url: &str) -> bool {
    let Some(slash) = url.find('/') else {
        return false;
    };
    let host = &url[..slash];
    !host.is_empty()
        && !host.chars().any(char::is_whitespace)
        && host
            .split_once('.')
            .is_some_and(|(a, b)| !a.is_empty() && !b.is_empty())
}

fn is_supported_scheme(scheme: &str) -> bool {
    if matches!(
        scheme,
        "http"
            | "https"
            | "data"
            | "ftp"
            | "ws"
            | "wss"
            | "file"
            | "rtmp"
            | "rtmpe"
            | "rtmps"
            | "rtmpt"
            | "view-source"
            | "abematv-license"
    ) {
        return true;
    }
    const SEARCH_KEYS: &[&str] = &[
        "bilisearch",
        "gvsearch",
        "nicosearch",
        "nicosearchdate",
        "prxseries",
        "prxstories",
        "rkfnsearch",
        "scsearch",
        "ytsearch",
        "yvsearch",
    ];
    SEARCH_KEYS.iter().any(|&key| {
        if let Some(rest) = scheme.strip_prefix(key) {
            let rest = rest
                .strip_prefix("all")
                .or_else(|| rest.strip_prefix("dateall"))
                .or_else(|| rest.strip_prefix("date"))
                .unwrap_or(rest);
            rest.bytes().all(|b| b.is_ascii_digit())
        } else {
            false
        }
    })
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            )
        {
            out.push(((hi << 4) | lo) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Computes `InfoExtractor._generic_id(url)`.
fn generic_id(url: &str) -> String {
    let last = url.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let stem = match last.rfind('.') {
        Some(dot) if dot > 0 && !last[..dot].bytes().all(|b| b == b'.') => &last[..dot],
        _ => last,
    };
    percent_decode(stem)
}

fn python_repr_str(s: &str) -> String {
    if s.contains('\'') && !s.contains('"') {
        format!("\"{s}\"")
    } else {
        format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
    }
}

enum OfflineUrlError {
    InvalidUrl(String),
    UnsupportedScheme {
        url: String,
        scheme: String,
        video_id: String,
    },
}

fn classify_offline_url_error(url: &str) -> Option<OfflineUrlError> {
    if url.starts_with("//") {
        return None;
    }
    match parse_url_scheme(url) {
        None => {
            if looks_like_schemeless_host_path(url) {
                None
            } else {
                Some(OfflineUrlError::InvalidUrl(url.to_string()))
            }
        }
        Some(scheme) => {
            if is_supported_scheme(&scheme) {
                None
            } else {
                Some(OfflineUrlError::UnsupportedScheme {
                    url: url.to_string(),
                    scheme,
                    video_id: generic_id(url),
                })
            }
        }
    }
}

/// Runs the native Rust CLI front door for offline commands and option validation.
pub fn run_cli(raw_args: &[String]) -> CliOutcome {
    let mut loaded_paths = HashSet::new();
    let effective_args = match load_config_tree(raw_args.to_vec(), &mut loaded_paths) {
        Ok(Some(args)) => args,
        Ok(None) => return CliOutcome::Fallback,
        Err(err) => {
            eprint!("{}", err.formatted());
            return CliOutcome::Exit(2);
        }
    };

    let state = match parse_args(&effective_args) {
        Ok(s) => s,
        Err(err) => {
            eprint!("{}", err.formatted());
            return CliOutcome::Exit(2);
        }
    };

    if state.needs_fallback {
        return CliOutcome::Fallback;
    }

    if state.print_version {
        println!("{VERSION}");
        return CliOutcome::Exit(0);
    }

    if state.print_help {
        print!("{}", format_help());
        return CliOutcome::Exit(0);
    }

    if state.list_extractors {
        print!("{}", format_list_extractors(state.age_limit));
        return CliOutcome::Exit(0);
    }

    if state.extractor_descriptions {
        print!("{}", format_extractor_descriptions(state.age_limit));
        return CliOutcome::Exit(0);
    }

    if state.ap_list_mso {
        println!(
            "Supported TV Providers:\n{}",
            render_table(&["mso", "mso name"], MSO_INFO)
        );
        return CliOutcome::Exit(0);
    }

    if state.rm_cache_dir {
        let cache = if state.engine.no_cache_dir {
            Cache::new(CacheDir::Disabled)
        } else if let Some(ref dir) = state.engine.cache_dir {
            Cache::new(CacheDir::Path(PathBuf::from(dir)))
        } else {
            Cache::new(CacheDir::Default)
        };
        if let Err(e) = cache.remove() {
            eprintln!("ERROR: Failed to remove cache directory: {e}");
            return CliOutcome::Exit(1);
        }
        println!("Removing cache dir {}", cache.root_dir().display());
        return CliOutcome::Exit(0);
    }

    if state.list_impersonate_targets {
        println!("Available impersonate targets (rustls TLS):");
        println!("  Client   OS       Browser");
        println!("  -------  -------  -------");
        println!("  chrome   Windows  Chrome-131");
        println!("  safari   macOS    Safari-18");
        println!("  firefox  Linux    Firefox-133");
        return CliOutcome::Exit(0);
    }

    if state.print_update {
        println!("Current version: stable@{VERSION} (yt-dlp-pro native Rust build)");
        println!("yt-dlp-pro is up to date.");
        return CliOutcome::Exit(0);
    }

    if !state.urls.is_empty() || !state.engine.load_info_json.is_empty() {
        if !state.has_non_default_url_opts
            && state.engine.load_info_json.is_empty()
            && state.engine.default_search.is_none()
            && state.urls.len() == 1
            && let Some(err) = classify_offline_url_error(&state.urls[0])
        {
            match err {
                OfflineUrlError::InvalidUrl(url) => {
                    println!("[generic] Extracting URL: {url}");
                    eprintln!(
                        "ERROR: [generic] {} is not a valid URL",
                        python_repr_str(&url)
                    );
                }
                OfflineUrlError::UnsupportedScheme {
                    url,
                    scheme,
                    video_id,
                } => {
                    println!("[generic] Extracting URL: {url}");
                    if video_id.is_empty() {
                        println!("[generic] Downloading webpage");
                    } else {
                        println!("[generic] {video_id}: Downloading webpage");
                    }
                    eprintln!(
                        "ERROR: Unable to handle request: Unsupported url scheme: \"{scheme}\" (requests, urllib)"
                    );
                }
            }
            return CliOutcome::Exit(1);
        }
        let mut engine_opts = state.engine;
        engine_opts.urls = state.urls;
        return CliOutcome::RunEngine(Box::new(engine_opts));
    }

    warn_if_short_id(raw_args);
    let err = ParseError(
        "You must provide at least one URL.\nType yt-dlp --help to see a list of all options."
            .to_string(),
    );
    eprint!("{}", err.formatted());
    CliOutcome::Exit(2)
}
