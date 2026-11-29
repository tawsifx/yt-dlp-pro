use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use thiserror::Error;

use crate::networking::NetError;

/// Errors returned by downloaders.
#[derive(Debug, Error)]
pub enum DownloadError {
    #[error("Network error: {0}")]
    Network(#[from] NetError),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Content too short: downloaded {downloaded} bytes, expected {expected}")]
    ContentTooShort { downloaded: u64, expected: u64 },

    #[error("Manifest parse error: {0}")]
    ManifestError(String),

    #[error("Unsupported stream: {0}")]
    Unsupported(String),

    #[error("Decryption error: {0}")]
    Decryption(String),

    #[error("Retries exhausted ({attempts} attempts): {last_error}")]
    RetriesExhausted { attempts: u32, last_error: String },
}

/// Download configuration matching `yt_dlp/downloader/common.py::FileDownloader` options.
#[derive(Debug, Clone)]
pub struct DownloadOptions {
    pub retries: u32,
    pub rate_limit_bytes_per_sec: Option<u64>,
    pub buffer_size: usize,
    pub continuedl: bool,
    pub nopart: bool,
    pub http_chunk_size: Option<u64>,
    pub max_concurrent_fragments: usize,
    pub headers: HashMap<String, String>,
    pub proxy: Option<String>,
    pub timeout: Option<Duration>,
}

impl Default for DownloadOptions {
    fn default() -> Self {
        Self {
            retries: 10,
            rate_limit_bytes_per_sec: None,
            buffer_size: 64 * 1024,
            continuedl: true,
            nopart: false,
            http_chunk_size: None,
            max_concurrent_fragments: 4,
            headers: HashMap::new(),
            proxy: None,
            timeout: None,
        }
    }
}

/// Current state of a download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadStatus {
    Downloading,
    Finished,
    Error,
}

/// Progress snapshot passed to `ProgressCallback`.
#[derive(Debug, Clone)]
pub struct ProgressInfo {
    pub status: DownloadStatus,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub elapsed_secs: f64,
    pub speed_bytes_per_sec: Option<f64>,
    pub eta_secs: Option<f64>,
    pub filename: PathBuf,
    pub tmpfilename: PathBuf,
    pub fragment_index: Option<usize>,
    pub fragment_count: Option<usize>,
}

/// Callback invoked on download progress updates.
pub type ProgressCallback = Arc<dyn Fn(&ProgressInfo) + Send + Sync>;

/// Summary returned after a successful download.
#[derive(Debug, Clone)]
pub struct DownloadResult {
    pub filepath: PathBuf,
    pub bytes_written: u64,
    pub resumed_from: u64,
}

/// Trait implemented by all downloaders (`HttpDownloader`, `HlsDownloader`, `DashDownloader`).
#[async_trait]
pub trait FileDownloader: Send + Sync {
    fn fd_name(&self) -> &str;

    async fn download(
        &self,
        url: &str,
        dest: &Path,
        opts: &DownloadOptions,
        progress: Option<ProgressCallback>,
    ) -> Result<DownloadResult, DownloadError>;
}

/// Computes the `.part` temporary path for `dest` (unless `nopart` is set).
pub(crate) fn temp_filename(dest: &Path, nopart: bool) -> PathBuf {
    if nopart {
        return dest.to_path_buf();
    }
    let mut os = dest.as_os_str().to_os_string();
    os.push(".part");
    PathBuf::from(os)
}

pub(crate) fn make_progress(
    status: DownloadStatus,
    downloaded_bytes: u64,
    total_bytes: Option<u64>,
    elapsed_secs: f64,
    filename: &Path,
    tmpfilename: &Path,
    fragment: Option<(usize, usize)>,
) -> ProgressInfo {
    let speed = if elapsed_secs > 0.001 && downloaded_bytes > 0 {
        Some(downloaded_bytes as f64 / elapsed_secs)
    } else {
        None
    };
    let eta = match (total_bytes, speed) {
        (Some(total), Some(spd)) if spd > 0.0 && total >= downloaded_bytes => {
            Some((total - downloaded_bytes) as f64 / spd)
        }
        _ => None,
    };
    ProgressInfo {
        status,
        downloaded_bytes,
        total_bytes,
        elapsed_secs,
        speed_bytes_per_sec: speed,
        eta_secs: eta,
        filename: filename.to_path_buf(),
        tmpfilename: tmpfilename.to_path_buf(),
        fragment_index: fragment.map(|(i, _)| i),
        fragment_count: fragment.map(|(_, c)| c),
    }
}
