//! Filesystem JSON cache matching `yt_dlp/cache.py`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use regex::Regex;
use serde_json::{Value, json};
use thiserror::Error;

use crate::format::version_tuple;

/// Current yt-dlp version tag written into cache entries.
pub const YT_DLP_VERSION: &str = "2026.11.23";

/// Errors returned by [`Cache`] operations.
#[derive(Debug, Error)]
pub enum CacheError {
    #[error("invalid cache section: {0:?}")]
    InvalidSection(String),
    #[error("refusing to remove directory {0:?} - this does not look like a cache dir")]
    UnsafeRemoveDir(PathBuf),
    #[error("cache I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("cache JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Cache directory configuration.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CacheDir {
    /// Use `$XDG_CACHE_HOME/yt-dlp` or `~/.cache/yt-dlp`.
    #[default]
    Default,
    /// Caching disabled (`--no-cache-dir`).
    Disabled,
    /// Explicit cache directory path (`--cache-dir <PATH>`).
    Path(PathBuf),
}

static SECTION_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[\w.-]+$").expect("valid static regex"));

/// Filesystem JSON cache matching `yt_dlp.cache.Cache`.
#[derive(Debug, Clone, Default)]
pub struct Cache {
    dir: CacheDir,
}

impl Cache {
    pub fn new(dir: CacheDir) -> Self {
        Self { dir }
    }

    /// Returns `true` unless caching is explicitly disabled.
    pub fn enabled(&self) -> bool {
        !matches!(self.dir, CacheDir::Disabled)
    }

    /// Resolve the root cache directory.
    pub fn root_dir(&self) -> PathBuf {
        match &self.dir {
            CacheDir::Path(p) => expand_tilde(p),
            CacheDir::Default | CacheDir::Disabled => {
                let xdg = env::var_os("XDG_CACHE_HOME")
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from);
                #[cfg(windows)]
                let base = xdg
                    .or_else(|| {
                        env::var_os("LOCALAPPDATA")
                            .or_else(|| env::var_os("APPDATA"))
                            .filter(|v| !v.is_empty())
                            .map(PathBuf::from)
                    })
                    .unwrap_or_else(|| expand_tilde(Path::new("~/.cache")));
                #[cfg(not(windows))]
                let base = xdg.unwrap_or_else(|| expand_tilde(Path::new("~/.cache")));
                base.join("yt-dlp")
            }
        }
    }

    fn cache_file_path(&self, section: &str, key: &str) -> Result<PathBuf, CacheError> {
        if !SECTION_RE.is_match(section) {
            return Err(CacheError::InvalidSection(section.to_string()));
        }
        // Encode non-ASCII / special characters like urllib.parse.quote(key, safe='').replace('%', ',')
        let encoded = utf8_percent_encode(key, NON_ALPHANUMERIC)
            .to_string()
            .replace('%', ",");
        Ok(self
            .root_dir()
            .join(section)
            .join(format!("{encoded}.json")))
    }

    /// Store `data` under `(section, key)` as JSON.
    pub fn store(&self, section: &str, key: &str, data: &Value) -> Result<(), CacheError> {
        if !self.enabled() {
            return Ok(());
        }
        let path = self.cache_file_path(section, key)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let payload = json!({
            "yt-dlp_version": YT_DLP_VERSION,
            "data": data,
        });
        let serialized = serde_json::to_string(&payload)?;
        fs::write(&path, serialized)?;
        Ok(())
    }

    /// Load cached JSON data for `(section, key)`, discarding entries older than `min_ver`.
    pub fn load(&self, section: &str, key: &str, min_ver: Option<&str>) -> Option<Value> {
        if !self.enabled() {
            return None;
        }
        let path = self.cache_file_path(section, key).ok()?;
        let content = fs::read_to_string(&path).ok()?;
        let parsed: Value = serde_json::from_str(&content).ok()?;

        let (data, version) = match parsed.get("yt-dlp_version").and_then(Value::as_str) {
            Some(v) => (parsed.get("data")?.clone(), v.to_string()),
            None => (parsed, "2022.08.19".to_string()),
        };

        if let Some(min_v) = min_ver {
            let cur = version_tuple(&version, false).ok()?;
            let req = version_tuple(min_v, false).ok()?;
            if cur < req {
                return None;
            }
        }
        Some(data)
    }

    /// Remove the entire cache directory, refusing if the path does not contain `"cache"` or `"tmp"`.
    pub fn remove(&self) -> Result<(), CacheError> {
        if !self.enabled() {
            return Ok(());
        }
        let root = self.root_dir();
        let root_str = root.to_string_lossy();
        if !root_str.contains("cache") && !root_str.contains("tmp") {
            return Err(CacheError::UnsafeRemoveDir(root));
        }
        if root.exists() {
            fs::remove_dir_all(&root)?;
        }
        Ok(())
    }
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

fn expand_tilde(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    if let Some(rest) = s.strip_prefix("~/")
        && let Some(home) = user_home_dir()
    {
        return PathBuf::from(home).join(rest);
    }
    if s == "~"
        && let Some(home) = user_home_dir()
    {
        return PathBuf::from(home);
    }
    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_load_version_and_remove() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cache_path = dir.path().join("yt-dlp-cache");
        let cache = Cache::new(CacheDir::Path(cache_path.clone()));

        let val = json!({"token": "xyz", "count": 3});
        cache
            .store("youtube-nsig", "key/with spaces?🎵", &val)
            .expect("store");

        assert_eq!(
            cache.load("youtube-nsig", "key/with spaces?🎵", None),
            Some(val.clone())
        );
        assert_eq!(
            cache.load("youtube-nsig", "key/with spaces?🎵", Some("2026.01.01")),
            Some(val)
        );
        assert_eq!(
            cache.load("youtube-nsig", "key/with spaces?🎵", Some("2099.01.01")),
            None
        );

        cache.remove().expect("remove");
        assert!(!cache_path.exists());
    }

    #[test]
    fn disabled_and_unsafe_remove() {
        let disabled = Cache::new(CacheDir::Disabled);
        assert!(!disabled.enabled());
        disabled.store("sec", "k", &json!(1)).expect("no-op");
        assert_eq!(disabled.load("sec", "k", None), None);

        let unsafe_cache = Cache::new(CacheDir::Path(PathBuf::from("/Users/someone/important")));
        assert!(matches!(
            unsafe_cache.remove(),
            Err(CacheError::UnsafeRemoveDir(_))
        ));
    }
}
