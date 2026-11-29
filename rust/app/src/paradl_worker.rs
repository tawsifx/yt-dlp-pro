//! Pure-Rust `paradl-media/1` one-shot JSON-lines worker (`--paradl-worker`).
//!
//! Reads a single JSON request line from stdin, emits zero or more `progress`
//! frames followed by exactly one terminal `result` or `error` frame on stdout.
//! Human diagnostics are never written to stdout.

use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::runtime::Runtime;
use ytdlp_extractors::{Format, InfoDict};
use ytdlp_net::downloader::{ProgressCallback, ProgressInfo};
use ytdlp_net::postprocessor::{
    AudioCodec, FFmpegPostProcessor, MediaInfo, MetadataPostProcessor, PostProcessor,
};
use ytdlp_utils::sanitize::sanitize_filename;

use crate::engine::{RouteKind, YoutubeDl, classify_url};
use crate::options_data::VERSION;
use crate::optparse::EngineOptions;

const PROTOCOL_ID: &str = "paradl-media/1";
const PROTOCOL_PREFIX: &str = "paradl-media/";
const PROTOCOL_MAJOR: u32 = 1;
const WORKER_VERSION: &str = "1.0.0-rs";
const MAX_FILENAME_CHARS: usize = 200;

#[derive(Debug, Default)]
struct WorkerOptions {
    audio_only: bool,
    format: Option<String>,
    cookies_from_browser: Option<String>,
}

impl WorkerOptions {
    fn from_value(v: &Value) -> Result<Self, WorkerError> {
        let obj = v
            .as_object()
            .ok_or_else(|| WorkerError::usage("request 'options' must be an object"))?;
        let audio_only = obj
            .get("audio_only")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let format = match obj.get("format") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => {
                return Err(WorkerError::usage(
                    "options.format must be a string or null",
                ));
            }
        };
        let cookies_from_browser = match obj.get("cookies_from_browser") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => {
                return Err(WorkerError::usage(
                    "options.cookies_from_browser must be a string or null",
                ));
            }
        };
        Ok(Self {
            audio_only,
            format,
            cookies_from_browser,
        })
    }
}

struct WorkerError {
    kind: &'static str,
    message: String,
    exit_code: u8,
}

impl WorkerError {
    fn dependency(message: impl Into<String>) -> Self {
        Self {
            kind: "dependency",
            message: message.into(),
            exit_code: 4,
        }
    }

    fn usage(message: impl Into<String>) -> Self {
        Self {
            kind: "usage",
            message: message.into(),
            exit_code: 2,
        }
    }

    fn metadata(message: impl Into<String>) -> Self {
        Self {
            kind: "metadata",
            message: message.into(),
            exit_code: 1,
        }
    }

    fn download(message: impl Into<String>) -> Self {
        Self {
            kind: "download",
            message: message.into(),
            exit_code: 1,
        }
    }

    fn conversion(message: impl Into<String>) -> Self {
        Self {
            kind: "conversion",
            message: message.into(),
            exit_code: 1,
        }
    }
}

struct VersionsAndCaps {
    versions: Value,
    caps: Vec<String>,
    ffmpeg: FFmpegPostProcessor,
}

fn collect_versions_and_caps() -> VersionsAndCaps {
    let ffmpeg = FFmpegPostProcessor::discover(None);
    let ffmpeg_version = ffmpeg.version.clone().unwrap_or_default();
    let yt_dlp_version = format!("{VERSION}-rs");

    let mut caps = vec!["rust".to_string(), "lofty".to_string()];
    if !ffmpeg_version.is_empty() {
        caps.push("ffmpeg".to_string());
    }
    if has_any_js_runtime() {
        caps.push("ejs".to_string());
    }

    let versions = json!({
        "worker_version": WORKER_VERSION,
        "yt_dlp_version": yt_dlp_version,
        "mutagen_version": "lofty-rs",
        "ffmpeg_version": ffmpeg_version,
    });

    VersionsAndCaps {
        versions,
        caps,
        ffmpeg,
    }
}

fn has_any_js_runtime() -> bool {
    const RUNTIMES: &[&str] = &["deno", "node", "bun", "quickjs", "qjs"];
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path_var) {
        for bin in RUNTIMES {
            if dir.join(bin).is_file() {
                return true;
            }
            #[cfg(windows)]
            if dir.join(format!("{bin}.exe")).is_file() {
                return true;
            }
        }
    }
    false
}

fn validate_protocol(protocol: Option<&str>) -> Result<(), WorkerError> {
    let raw = protocol.ok_or_else(|| WorkerError::dependency("protocol version missing"))?;
    let rest = raw
        .strip_prefix(PROTOCOL_PREFIX)
        .ok_or_else(|| WorkerError::dependency(format!("unparseable protocol version: {raw:?}")))?;
    let major_text = rest.split('.').next().unwrap_or_default();
    let major: u32 = major_text
        .parse()
        .map_err(|_| WorkerError::dependency(format!("unparseable protocol version: {raw:?}")))?;
    if major != PROTOCOL_MAJOR {
        return Err(WorkerError::dependency(format!(
            "unsupported protocol major version: {major} (expected {PROTOCOL_MAJOR})"
        )));
    }
    Ok(())
}

fn emit_json(out: &Arc<Mutex<Box<dyn Write + Send>>>, value: &Value) {
    if let Ok(line) = serde_json::to_string(value)
        && let Ok(mut guard) = out.lock()
    {
        let _ = writeln!(guard, "{line}");
        let _ = guard.flush();
    }
}

fn emit_error(
    out: &Arc<Mutex<Box<dyn Write + Send>>>,
    request_id: &str,
    err: &WorkerError,
    versions: &Value,
) {
    let frame = json!({
        "protocol": PROTOCOL_ID,
        "request_id": request_id,
        "frame": "error",
        "ok": false,
        "error": {
            "kind": err.kind,
            "message": err.message,
        },
        "versions": versions,
    });
    emit_json(out, &frame);
}

fn emit_result(
    out: &Arc<Mutex<Box<dyn Write + Send>>>,
    request_id: &str,
    versions: &Value,
    caps: &[String],
    data: Value,
) {
    let frame = json!({
        "protocol": PROTOCOL_ID,
        "request_id": request_id,
        "frame": "result",
        "ok": true,
        "versions": versions,
        "caps": caps,
        "data": data,
    });
    emit_json(out, &frame);
}

/// Entry point for `yt-dlp-rs --paradl-worker`.
pub fn run() -> ExitCode {
    let stdin = io::stdin();
    let mut line = String::new();
    let read_res = stdin.lock().read_line(&mut line);
    let out: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(Box::new(io::stdout())));
    let env_info = collect_versions_and_caps();

    if read_res.is_err() || line.trim().is_empty() {
        let err = WorkerError::dependency("protocol version missing");
        emit_error(&out, "", &err, &env_info.versions);
        return ExitCode::from(err.exit_code);
    }

    let req_val: Value = match serde_json::from_str::<Value>(line.trim()) {
        Ok(v) if v.is_object() => v,
        _ => {
            let err = WorkerError::dependency("unparseable protocol version");
            emit_error(&out, "", &err, &env_info.versions);
            return ExitCode::from(err.exit_code);
        }
    };

    let request_id = req_val
        .get("request_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let protocol = req_val.get("protocol").and_then(Value::as_str);
    if let Err(err) = validate_protocol(protocol) {
        emit_error(&out, &request_id, &err, &env_info.versions);
        return ExitCode::from(err.exit_code);
    }

    match handle_request(&req_val, &request_id, &out, &env_info) {
        Ok(data) => {
            emit_result(&out, &request_id, &env_info.versions, &env_info.caps, data);
            ExitCode::from(0)
        }
        Err(err) => {
            emit_error(&out, &request_id, &err, &env_info.versions);
            ExitCode::from(err.exit_code)
        }
    }
}

fn handle_request(
    req_val: &Value,
    request_id: &str,
    out: &Arc<Mutex<Box<dyn Write + Send>>>,
    env_info: &VersionsAndCaps,
) -> Result<Value, WorkerError> {
    let op = req_val
        .get("op")
        .and_then(Value::as_str)
        .ok_or_else(|| WorkerError::usage("request 'op' must be a string"))?;
    if !matches!(op, "claims" | "resolve" | "download_managed" | "finalize") {
        return Err(WorkerError::usage(format!("unsupported op: {op:?}")));
    }

    let target = req_val
        .get("target")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| WorkerError::usage("request 'target' must be a non-empty string"))?;

    let out_dir_str = req_val
        .get("out_dir")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| WorkerError::usage("request 'out_dir' must be a non-empty absolute path"))?;
    let out_dir = Path::new(out_dir_str);
    if !out_dir.is_absolute() {
        return Err(WorkerError::usage(
            "request 'out_dir' must be a non-empty absolute path",
        ));
    }

    let options = match req_val.get("options") {
        None | Some(Value::Null) => WorkerOptions::default(),
        Some(v) => WorkerOptions::from_value(v)?,
    };

    match op {
        "claims" => Ok(op_claims(target)),
        "resolve" => op_resolve(target, &options),
        "download_managed" => {
            op_download_managed(target, out_dir, &options, request_id, out, &env_info.ffmpeg)
        }
        "finalize" => op_finalize(target, out_dir, &options),
        _ => unreachable!(),
    }
}

fn op_claims(target: &str) -> Value {
    let claimed = target.starts_with("ytsearch")
        || matches!(
            classify_url(target),
            RouteKind::Youtube | RouteKind::HandPorted(_) | RouteKind::Catalog(_)
        );
    json!({
        "filename": "",
        "http_headers": {},
        "audio_format_produced": null,
        "paths": [],
        "claims": claimed,
    })
}

fn build_engine(options: &WorkerOptions) -> Result<(YoutubeDl, Runtime), WorkerError> {
    let default_fmt = if options.audio_only {
        "ba/b".to_string()
    } else {
        "bv*+ba/b".to_string()
    };
    let engine_opts = EngineOptions {
        quiet: true,
        format: Some(options.format.clone().unwrap_or(default_fmt)),
        ..EngineOptions::default()
    };
    if let Some(ref browser) = options.cookies_from_browser {
        eprintln!("[paradl-worker] cookies_from_browser={browser} noted");
    }
    let ydl = YoutubeDl::new(engine_opts).map_err(WorkerError::metadata)?;
    let rt = Runtime::new()
        .map_err(|e| WorkerError::metadata(format!("Failed to initialize async runtime: {e}")))?;
    Ok((ydl, rt))
}

fn sanitize_stem(raw: &str) -> String {
    let sanitized = sanitize_filename(raw, false, None);
    let trimmed: String = sanitized.chars().take(MAX_FILENAME_CHARS).collect();
    if trimmed.is_empty() {
        "download".to_string()
    } else {
        trimmed
    }
}

fn collect_headers(info: &InfoDict, chosen: Option<&Format>) -> BTreeMap<String, String> {
    let mut headers: BTreeMap<String, String> = info
        .http_headers
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if let Some(fmt) = chosen {
        for (k, v) in &fmt.http_headers {
            headers.insert(k.clone(), v.clone());
        }
    }
    headers
}

fn op_resolve(target: &str, options: &WorkerOptions) -> Result<Value, WorkerError> {
    let (ydl, rt) = build_engine(options)?;
    let mut info = rt
        .block_on(ydl.extract_info(target))
        .map_err(WorkerError::metadata)?;

    let chosen = if info.formats.is_empty() {
        None
    } else {
        Some(
            ydl.select_format(&mut info)
                .map_err(WorkerError::metadata)?,
        )
    };

    let ext = chosen
        .as_ref()
        .map(|f| f.ext.as_str())
        .or(info.ext.as_deref())
        .unwrap_or("mp4");
    let base = if info.title.is_empty() {
        &info.id
    } else {
        &info.title
    };
    let filename = format!("{}.{ext}", sanitize_stem(base));
    let http_headers = collect_headers(&info, chosen.as_ref());

    let thumbnail = info.thumbnails.last().map(|t| t.url.clone());

    Ok(json!({
        "filename": filename,
        "http_headers": http_headers,
        "audio_format_produced": null,
        "paths": [],
        "duration": info.duration,
        "webpage_url": info.webpage_url.clone().unwrap_or_else(|| target.to_string()),
        "thumbnail": thumbnail,
        "uploader": info.uploader,
        "title": info.title,
    }))
}

fn op_download_managed(
    target: &str,
    out_dir: &Path,
    options: &WorkerOptions,
    request_id: &str,
    out: &Arc<Mutex<Box<dyn Write + Send>>>,
    ffmpeg: &FFmpegPostProcessor,
) -> Result<Value, WorkerError> {
    std::fs::create_dir_all(out_dir)
        .map_err(|e| WorkerError::download(format!("Failed to create output directory: {e}")))?;

    let (ydl, rt) = build_engine(options)?;
    let mut info = rt
        .block_on(ydl.extract_info(target))
        .map_err(WorkerError::metadata)?;
    let chosen = ydl
        .select_format(&mut info)
        .map_err(WorkerError::metadata)?;

    let base = if info.title.is_empty() {
        &info.id
    } else {
        &info.title
    };
    let stem = sanitize_stem(base);
    let raw_filename = format!("{stem}.{}", chosen.ext);
    let dest = out_dir.join(&raw_filename);

    let req_id = request_id.to_string();
    let out_cb = Arc::clone(out);
    let progress_cb: ProgressCallback = Arc::new(move |p: &ProgressInfo| {
        let speed_bps = p.speed_bytes_per_sec.unwrap_or(0.0).max(0.0) as u64;
        let frame = json!({
            "protocol": PROTOCOL_ID,
            "request_id": req_id,
            "frame": "progress",
            "downloaded_bytes": p.downloaded_bytes,
            "total_bytes": p.total_bytes,
            "speed_bps": speed_bps,
            "eta_seconds": p.eta_secs,
        });
        emit_json(&out_cb, &frame);
    });

    rt.block_on(ydl.download_selected(&info, &chosen, &dest, Some(progress_cb)))
        .map_err(WorkerError::download)?;

    let mut final_path = dest;
    let mut audio_format_produced: Option<String> = None;

    if options.audio_only {
        let (codec, target_ext, codec_name) = requested_audio_codec(options.format.as_deref());
        let needs_convert = chosen.has_video() || !chosen.ext.eq_ignore_ascii_case(target_ext);

        if needs_convert && ffmpeg.is_available() {
            let converted_path = out_dir.join(format!("{stem}.{target_ext}"));
            let args = ffmpeg.build_extract_audio_args(&final_path, &converted_path, codec, None);
            ffmpeg
                .run_ffmpeg(&args, &[final_path.as_path()], Some(&converted_path))
                .map_err(|e| {
                    WorkerError::conversion(format!("FFmpeg audio extraction failed: {e}"))
                })?;
            if final_path != converted_path {
                let _ = std::fs::remove_file(&final_path);
            }
            final_path = converted_path;
            let mode = if codec == AudioCodec::Alac {
                "alac"
            } else {
                "transcode"
            };
            audio_format_produced = Some(classify_audio_production(
                codec_name,
                chosen.acodec.as_deref(),
                mode,
            ));
        } else {
            audio_format_produced = Some(classify_audio_production(
                "native",
                chosen.acodec.as_deref(),
                "passthrough_aac",
            ));
        }
    }

    let final_filename = final_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&raw_filename)
        .to_string();
    let http_headers = collect_headers(&info, Some(&chosen));

    Ok(json!({
        "filename": final_filename,
        "http_headers": http_headers,
        "audio_format_produced": audio_format_produced,
        "paths": [final_path.to_string_lossy()],
    }))
}

fn requested_audio_codec(format: Option<&str>) -> (AudioCodec, &'static str, &'static str) {
    let lower = format.unwrap_or("").to_ascii_lowercase();
    if lower.contains("flac") {
        (AudioCodec::Flac, "flac", "flac")
    } else if lower.contains("wav") {
        (AudioCodec::Wav, "wav", "wav")
    } else if lower.contains("mp3") {
        (AudioCodec::Mp3, "mp3", "mp3")
    } else if lower.contains("opus") {
        (AudioCodec::Opus, "opus", "opus")
    } else if lower.contains("alac") {
        (AudioCodec::Alac, "m4a", "alac")
    } else {
        (AudioCodec::M4a, "m4a", "aac")
    }
}

fn classify_audio_production(
    requested_codec: &str,
    source_acodec: Option<&str>,
    conversion_mode: &str,
) -> String {
    let src_raw = source_acodec.unwrap_or("unknown").to_ascii_lowercase();
    let src = src_raw.split('.').next().unwrap_or("unknown");
    let is_src_lossless = matches!(
        src,
        "flac" | "alac" | "wav" | "pcm_s16le" | "pcm_s24le" | "pcm_f32le" | "ape" | "wv"
    );

    if conversion_mode == "passthrough_aac" {
        return format!("passthrough AAC (from {src} source, no re-encode)");
    }
    if conversion_mode == "alac" {
        if is_src_lossless {
            return format!("true lossless ALAC (from lossless {src} source)");
        }
        return format!("ALAC-wrapped lossy (transcoded from lossy {src} source)");
    }
    if requested_codec == "flac" {
        if is_src_lossless {
            return format!("true lossless FLAC (from {src} source)");
        }
        return format!("FLAC (transcoded from lossy {src} source)");
    }
    if requested_codec == "wav" {
        return format!("uncompressed WAV PCM (from {src} source)");
    }
    format!(
        "{} (from {src} source)",
        requested_codec.to_ascii_uppercase()
    )
}

fn op_finalize(
    target: &str,
    out_dir: &Path,
    _options: &WorkerOptions,
) -> Result<Value, WorkerError> {
    let mut paths: Vec<PathBuf> = Vec::new();
    let target_path = Path::new(target);

    if target_path.is_file() {
        paths.push(target_path.to_path_buf());
    } else if out_dir.is_dir() {
        let entries = std::fs::read_dir(out_dir)
            .map_err(|e| WorkerError::usage(format!("Failed to read out_dir: {e}")))?;
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() {
                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if !name.ends_with(".part") && !name.ends_with(".aria2") {
                    paths.push(p);
                }
            }
        }
        paths.sort();
    }

    if paths.is_empty() {
        return Err(WorkerError::usage(format!(
            "No finalized media files found for target {target:?} in {}",
            out_dir.display()
        )));
    }

    let pp = MetadataPostProcessor::new();
    for p in &paths {
        let meta = std::fs::metadata(p)
            .map_err(|e| WorkerError::usage(format!("Cannot stat {}: {e}", p.display())))?;
        if meta.len() == 0 {
            return Err(WorkerError::usage(format!(
                "Finalized file is empty: {}",
                p.display()
            )));
        }
        let ext = p
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(
            ext.as_str(),
            "mp3" | "m4a" | "mp4" | "flac" | "ogg" | "opus"
        ) {
            let mut info = MediaInfo {
                filepath: p.clone(),
                ext,
                ..MediaInfo::default()
            };
            let _ = pp.run(&mut info);
        }
    }

    let filename = paths[0]
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    let path_strings: Vec<String> = paths
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();

    Ok(json!({
        "filename": filename,
        "http_headers": {},
        "audio_format_produced": null,
        "paths": path_strings,
    }))
}
