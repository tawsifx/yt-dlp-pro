use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

use super::common::{MediaInfo, PostProcessor};
use super::error::PostProcessError;

/// Supported audio codecs for `FFmpegExtractAudioPP`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioCodec {
    Mp3,
    Aac,
    M4a,
    Opus,
    Vorbis,
    Flac,
    Alac,
    Wav,
}

impl AudioCodec {
    pub fn spec(self) -> (&'static str, Option<&'static str>, &'static [&'static str]) {
        match self {
            Self::Mp3 => ("mp3", Some("libmp3lame"), &[]),
            Self::Aac => ("m4a", Some("aac"), &["-f", "adts"]),
            Self::M4a => ("m4a", Some("aac"), &["-bsf:a", "aac_adtstoasc"]),
            Self::Opus => ("opus", Some("libopus"), &[]),
            Self::Vorbis => ("ogg", Some("libvorbis"), &[]),
            Self::Flac => ("flac", Some("flac"), &[]),
            Self::Alac => ("m4a", None, &["-acodec", "alac"]),
            Self::Wav => ("wav", None, &["-f", "wav"]),
        }
    }
}

/// Stream mapping specification for `FFmpegMergerPP`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeStream {
    pub filepath: PathBuf,
    pub has_audio: bool,
    pub has_video: bool,
    pub is_m3u8_aac: bool,
}

/// Discovered `ffmpeg` and `ffprobe` executables and version info.
#[derive(Debug, Clone)]
pub struct FFmpegPostProcessor {
    pub ffmpeg_path: Option<PathBuf>,
    pub ffprobe_path: Option<PathBuf>,
    pub version: Option<String>,
    pub extra_args: Vec<String>,
}

impl FFmpegPostProcessor {
    /// Discovers `ffmpeg` and `ffprobe` from an optional custom location or `PATH`.
    pub fn discover(location: Option<&Path>) -> Self {
        let (ffmpeg_path, ffprobe_path) = match location {
            Some(loc) if loc.is_dir() => (find_in_dir(loc, "ffmpeg"), find_in_dir(loc, "ffprobe")),
            Some(loc) if loc.exists() => {
                let parent = loc.parent().unwrap_or_else(|| Path::new("."));
                let fname = loc.file_name().and_then(|s| s.to_str()).unwrap_or("ffmpeg");
                if fname.contains("ffprobe") {
                    let ff = find_in_dir(parent, "ffmpeg");
                    (ff, Some(loc.to_path_buf()))
                } else {
                    let fp = find_in_dir(parent, "ffprobe");
                    (Some(loc.to_path_buf()), fp)
                }
            }
            Some(_) => (None, None),
            None => (find_in_path("ffmpeg"), find_in_path("ffprobe")),
        };

        let version = ffmpeg_path.as_deref().and_then(detect_ffmpeg_version);

        Self {
            ffmpeg_path,
            ffprobe_path,
            version,
            extra_args: Vec::new(),
        }
    }

    /// Creates an `FFmpegPostProcessor` with explicit paths (useful for testing arg generation).
    pub fn with_paths(
        ffmpeg_path: Option<PathBuf>,
        ffprobe_path: Option<PathBuf>,
        version: Option<String>,
    ) -> Self {
        Self {
            ffmpeg_path,
            ffprobe_path,
            version,
            extra_args: Vec::new(),
        }
    }

    pub fn is_available(&self) -> bool {
        self.ffmpeg_path.is_some() && self.version.is_some()
    }

    pub fn is_probe_available(&self) -> bool {
        self.ffprobe_path.is_some()
    }

    /// Verifies `ffmpeg` is available and meets the minimum version requirement (`1.0`).
    pub fn check_version(&self) -> Result<(), PostProcessError> {
        if self.ffmpeg_path.is_none() {
            return Err(PostProcessError::FFmpegNotFound);
        }
        if let Some(ver) = &self.version
            && is_outdated_version(ver, "1.0")
        {
            return Err(PostProcessError::FFmpegFailed {
                code: None,
                message: format!("ffmpeg version {ver} is older than required 1.0"),
            });
        }
        Ok(())
    }

    /// Formats a filename argument with `file:` prefix (matching `yt_dlp`'s `_ffmpeg_filename_argument`).
    pub fn filename_argument(path: &Path) -> String {
        let s = path.to_string_lossy();
        if s == "-" || s.starts_with("http://") || s.starts_with("https://") {
            s.into_owned()
        } else {
            format!("file:{s}")
        }
    }

    /// Common stream copy flags matching `FFmpegPostProcessor.stream_copy_opts`.
    pub fn stream_copy_opts(copy: bool, target_ext: Option<&str>) -> Vec<String> {
        let mut args = vec![
            "-map".to_string(),
            "0".to_string(),
            "-dn".to_string(),
            "-ignore_unknown".to_string(),
        ];
        if copy {
            args.extend(["-c".to_string(), "copy".to_string()]);
        }
        if matches!(target_ext, Some("mp4" | "mov" | "m4a")) {
            args.extend(["-c:s".to_string(), "mov_text".to_string()]);
        }
        args
    }

    /// Builds `ffmpeg` CLI arguments for remuxing `input` to `output`.
    pub fn build_remux_args(&self, input: &Path, output: &Path, target_ext: &str) -> Vec<String> {
        let mut args = vec![
            "-y".to_string(),
            "-loglevel".to_string(),
            "repeat+info".to_string(),
            "-i".to_string(),
            Self::filename_argument(input),
        ];
        args.extend(Self::stream_copy_opts(true, Some(target_ext)));
        args.extend(["-movflags".to_string(), "+faststart".to_string()]);
        args.extend(self.extra_args.clone());
        args.push(Self::filename_argument(output));
        args
    }

    /// Builds `ffmpeg` CLI arguments for merging multiple streams into `output`.
    pub fn build_merge_args(&self, streams: &[MergeStream], output: &Path) -> Vec<String> {
        let mut args = vec![
            "-y".to_string(),
            "-loglevel".to_string(),
            "repeat+info".to_string(),
        ];
        for s in streams {
            args.push("-i".to_string());
            args.push(Self::filename_argument(&s.filepath));
        }
        args.extend(["-c".to_string(), "copy".to_string()]);
        let mut audio_idx = 0usize;
        for (i, s) in streams.iter().enumerate() {
            if s.has_audio {
                args.extend(["-map".to_string(), format!("{i}:a:0")]);
                if s.is_m3u8_aac {
                    args.extend([format!("-bsf:a:{audio_idx}"), "aac_adtstoasc".to_string()]);
                }
                audio_idx += 1;
            }
            if s.has_video {
                args.extend(["-map".to_string(), format!("{i}:v:0")]);
            }
        }
        args.extend(["-movflags".to_string(), "+faststart".to_string()]);
        args.extend(self.extra_args.clone());
        args.push(Self::filename_argument(output));
        args
    }

    /// Builds `ffmpeg` CLI arguments for audio extraction (`FFmpegExtractAudioPP`).
    pub fn build_extract_audio_args(
        &self,
        input: &Path,
        output: &Path,
        codec: AudioCodec,
        quality: Option<f64>,
    ) -> Vec<String> {
        let (_ext, enc, more_opts) = codec.spec();
        let mut args = vec![
            "-y".to_string(),
            "-loglevel".to_string(),
            "repeat+info".to_string(),
            "-i".to_string(),
            Self::filename_argument(input),
            "-vn".to_string(),
        ];
        if let Some(c) = enc {
            args.extend(["-acodec".to_string(), c.to_string()]);
            if let Some(q_args) = quality.and_then(|q| quality_args_for_codec(c, q)) {
                args.extend(q_args);
            }
        }
        args.extend(more_opts.iter().map(|s| (*s).to_string()));
        args.extend(["-movflags".to_string(), "+faststart".to_string()]);
        args.extend(self.extra_args.clone());
        args.push(Self::filename_argument(output));
        args
    }

    /// Executes `ffmpeg` with `args`, preserving the oldest input mtime on `output`.
    pub fn run_ffmpeg(
        &self,
        args: &[String],
        inputs: &[&Path],
        output: Option<&Path>,
    ) -> Result<String, PostProcessError> {
        self.check_version()?;
        let exe = self
            .ffmpeg_path
            .as_ref()
            .ok_or(PostProcessError::FFmpegNotFound)?;

        let oldest_mtime = inputs
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok()?.modified().ok())
            .min();

        let out = Command::new(exe).args(args).output()?;
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        if !out.status.success() {
            let last_line = stderr
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("ffmpeg exited with non-zero status")
                .to_string();
            return Err(PostProcessError::FFmpegFailed {
                code: out.status.code(),
                message: last_line,
            });
        }

        if let (Some(out_path), Some(mtime)) = (output, oldest_mtime)
            && let Ok(f) = std::fs::OpenOptions::new().write(true).open(out_path)
        {
            let times = std::fs::FileTimes::new()
                .set_accessed(mtime)
                .set_modified(mtime);
            let _ = f.set_times(times);
        }
        Ok(stderr)
    }

    /// Queries the first audio stream codec via `ffprobe`.
    pub fn get_audio_codec(&self, path: &Path) -> Result<Option<String>, PostProcessError> {
        let probe = self
            .ffprobe_path
            .as_ref()
            .ok_or(PostProcessError::FFprobeNotFound)?;
        let out = Command::new(probe)
            .arg("-show_streams")
            .arg(Self::filename_argument(path))
            .output()?;
        if !out.status.success() {
            return Ok(None);
        }
        let stdout = String::from_utf8_lossy(&out.stdout);
        let mut current_codec: Option<String> = None;
        for line in stdout.lines() {
            let line = line.trim();
            if let Some(val) = line.strip_prefix("codec_name=") {
                current_codec = Some(val.trim().to_string());
            } else if line == "codec_type=audio"
                && let Some(codec) = current_codec.take()
            {
                return Ok(Some(codec));
            }
        }
        Ok(None)
    }
}

impl PostProcessor for FFmpegPostProcessor {
    fn pp_name(&self) -> &str {
        "FFmpeg"
    }

    fn run(&self, info: &mut MediaInfo) -> Result<Vec<PathBuf>, PostProcessError> {
        self.check_version()?;
        let Some(target_ext) = info.extra.get("target_ext").cloned() else {
            return Ok(Vec::new());
        };
        if target_ext.eq_ignore_ascii_case(&info.ext) {
            return Ok(Vec::new());
        }
        let orig = info.filepath.clone();
        let out_path = orig.with_extension(&target_ext);
        let args = self.build_remux_args(&orig, &out_path, &target_ext);
        self.run_ffmpeg(&args, &[orig.as_path()], Some(out_path.as_path()))?;
        info.filepath = out_path;
        info.ext = target_ext;
        Ok(vec![orig])
    }
}

fn quality_args_for_codec(codec: &str, quality: f64) -> Option<Vec<String>> {
    if quality > 10.0 {
        return Some(vec!["-b:a".to_string(), format!("{quality}k")]);
    }
    let (low, high) = match codec {
        "libmp3lame" => (10.0, 0.0),
        "libvorbis" => (0.0, 10.0),
        "aac" => (0.1, 4.0),
        "libfdk_aac" => (1.0, 5.0),
        _ => return None,
    };
    let q = high + (low - high) * (quality / 10.0);
    if codec == "libfdk_aac" {
        Some(vec!["-vbr".to_string(), format!("{}", q as i64)])
    } else {
        Some(vec!["-q:a".to_string(), format!("{q}")])
    }
}

fn find_in_dir(dir: &Path, name: &str) -> Option<PathBuf> {
    let candidate = dir.join(exe_name(name));
    if candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let bin = exe_name(name);
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(&bin);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn exe_name(base: &str) -> String {
    if cfg!(windows) {
        format!("{base}.exe")
    } else {
        base.to_string()
    }
}

fn detect_ffmpeg_version(exe: &Path) -> Option<String> {
    let out = Command::new(exe).arg("-version").output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let first_line = text.lines().next()?;
    parse_ffmpeg_version_line(first_line)
}

/// Parses version strings from `ffmpeg -version` output (handling Ubuntu/Arch prefixes).
pub fn parse_ffmpeg_version_line(line: &str) -> Option<String> {
    let token = line.split_whitespace().find(|w| {
        w.chars().next().is_some_and(|c| c.is_ascii_digit())
            || w.starts_with('n') && w[1..].chars().next().is_some_and(|c| c.is_ascii_digit())
    })?;
    let trimmed = token.strip_prefix('n').unwrap_or(token);
    let no_epoch = trimmed.split_once(':').map(|(_, r)| r).unwrap_or(trimmed);
    let ver = no_epoch.split('-').next().unwrap_or(no_epoch);
    if ver.is_empty() {
        None
    } else {
        Some(ver.to_string())
    }
}

fn is_outdated_version(actual: &str, required: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.split('.')
            .map(|p| {
                p.chars()
                    .take_while(|c| c.is_ascii_digit())
                    .collect::<String>()
                    .parse::<u64>()
                    .unwrap_or(0)
            })
            .collect()
    };
    let a = parse(actual);
    let r = parse(required);
    let max_len = a.len().max(r.len());
    for i in 0..max_len {
        let av = a.get(i).copied().unwrap_or(0);
        let rv = r.get(i).copied().unwrap_or(0);
        if av < rv {
            return true;
        }
        if av > rv {
            return false;
        }
    }
    false
}

#[allow(dead_code)]
fn _now_system_time() -> SystemTime {
    SystemTime::now()
}
