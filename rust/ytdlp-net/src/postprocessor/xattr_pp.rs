use std::path::{Path, PathBuf};

use super::common::{MediaInfo, PostProcessor};
use super::error::{PostProcessError, XAttrErrorKind};

/// Formats `YYYYMMDD` as `YYYY-MM-DD` if 8 ASCII digits, otherwise returns unchanged.
pub fn hyphenate_date(raw: &str) -> String {
    if raw.len() == 8 && raw.bytes().all(|b| b.is_ascii_digit()) {
        format!("{}-{}-{}", &raw[..4], &raw[4..6], &raw[6..8])
    } else {
        raw.to_string()
    }
}

/// Formats an Apple `kMDItemWhereFroms` XML plist for macOS Spotlight metadata.
pub fn format_apple_where_froms_plist(url: &str) -> String {
    let escaped = url
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <array>\n\
         \t<string>{escaped}</string>\n\
         </array>\n\
         </plist>"
    )
}

/// Extended-attributes metadata postprocessor matching `yt_dlp/postprocessor/xattrpp.py`.
#[derive(Debug, Default)]
pub struct XAttrPostProcessor;

impl XAttrPostProcessor {
    pub fn new() -> Self {
        Self
    }
}

#[cfg(unix)]
fn classify_xattr_io_error(err: &std::io::Error) -> XAttrErrorKind {
    match err.raw_os_error() {
        Some(28) | Some(69) | Some(122) => XAttrErrorKind::NoSpace, // ENOSPC / EDQUOT (macOS/Linux)
        Some(7) | Some(34) | Some(93) => XAttrErrorKind::ValueTooLong, // E2BIG / ERANGE
        Some(45) | Some(95) => XAttrErrorKind::Unsupported,         // ENOTSUP / EOPNOTSUPP
        _ => XAttrErrorKind::Other,
    }
}

#[cfg(unix)]
fn write_single_xattr(path: &Path, key: &str, value: &[u8]) -> Result<(), PostProcessError> {
    xattr::set(path, key, value).map_err(|e| PostProcessError::XAttrError {
        key: key.to_string(),
        kind: classify_xattr_io_error(&e),
        message: e.to_string(),
    })
}

#[cfg(not(unix))]
fn write_single_xattr(_path: &Path, key: &str, _value: &[u8]) -> Result<(), PostProcessError> {
    Err(PostProcessError::XAttrUnavailable(format!(
        "xattr '{key}' is only supported on Unix platforms"
    )))
}

impl PostProcessor for XAttrPostProcessor {
    fn pp_name(&self) -> &str {
        "XAttrMetadata"
    }

    fn run(&self, info: &mut MediaInfo) -> Result<Vec<PathBuf>, PostProcessError> {
        let mtime = std::fs::metadata(&info.filepath)
            .and_then(|m| m.modified())
            .ok();

        let mut attrs: Vec<(&str, String)> = Vec::new();
        if let Some(url) = &info.webpage_url {
            attrs.push(("user.xdg.referrer.url", url.clone()));
        }
        if let Some(title) = &info.title {
            attrs.push(("user.dublincore.title", title.clone()));
        }
        if let Some(date) = &info.upload_date {
            attrs.push(("user.dublincore.date", hyphenate_date(date)));
        }
        if let Some(uploader) = &info.uploader {
            attrs.push(("user.dublincore.contributor", uploader.clone()));
        }
        if let Some(format) = &info.format {
            attrs.push(("user.dublincore.format", format.clone()));
        }
        if let Some(desc) = &info.description {
            attrs.push(("user.dublincore.description", desc.clone()));
        }
        #[cfg(target_os = "macos")]
        if let Some(url) = &info.webpage_url {
            attrs.push((
                "com.apple.metadata:kMDItemWhereFroms",
                format_apple_where_froms_plist(url),
            ));
        }

        for (key, val) in attrs {
            write_single_xattr(&info.filepath, key, val.as_bytes())?;
        }

        if let Some(t) = mtime
            && let Ok(f) = std::fs::OpenOptions::new().write(true).open(&info.filepath)
        {
            let times = std::fs::FileTimes::new().set_accessed(t).set_modified(t);
            let _ = f.set_times(times);
        }

        Ok(Vec::new())
    }
}
