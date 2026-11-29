use std::collections::HashMap;
use std::path::PathBuf;

use super::error::PostProcessError;

/// Media metadata and file state passed through a `PostProcessor` chain.
#[derive(Debug, Clone, Default)]
pub struct MediaInfo {
    pub filepath: PathBuf,
    pub ext: String,
    pub title: Option<String>,
    pub uploader: Option<String>,
    pub upload_date: Option<String>,
    pub description: Option<String>,
    pub webpage_url: Option<String>,
    pub format: Option<String>,
    pub album: Option<String>,
    pub artist: Option<String>,
    pub track_number: Option<u32>,
    pub thumbnail_path: Option<PathBuf>,
    pub extra: HashMap<String, String>,
}

/// Post-download processor trait matching `yt_dlp/postprocessor/common.py::PostProcessor`.
pub trait PostProcessor: Send + Sync {
    fn pp_name(&self) -> &str;

    /// Runs the postprocessor on `info`, returning any intermediate files to delete.
    fn run(&self, info: &mut MediaInfo) -> Result<Vec<PathBuf>, PostProcessError>;
}
