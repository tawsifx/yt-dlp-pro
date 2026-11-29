use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use futures::StreamExt;
use paradl_engine::{
    DownloadEngine, MAX_CONNECTIONS, NdEngine, ProgressSink, Snapshot, Target, clamp_connections,
};
use paradl_watchdog::WatchdogConfig;
use tokio::fs::{self, OpenOptions};
use tokio::io::AsyncWriteExt;
use url::Url;

use super::rate_limit::RateLimiter;
use super::types::{
    DownloadError, DownloadOptions, DownloadResult, DownloadStatus, FileDownloader,
    ProgressCallback, make_progress, temp_filename,
};
use crate::networking::{NetError, Request, RequestDirector};

/// Resumable HTTP/HTTPS file downloader matching `yt_dlp/downloader/http.py::HttpFD`.
pub struct HttpDownloader {
    director: Arc<RequestDirector>,
}

const PARALLEL_THRESHOLD_BYTES: u64 = 256 * 1024;

struct ParadlSink {
    dest: PathBuf,
    tmp: PathBuf,
    start_time: Instant,
    progress: Option<ProgressCallback>,
}

impl ProgressSink for ParadlSink {
    fn on_progress(&mut self, snapshot: &Snapshot) {
        if let Some(cb) = &self.progress {
            cb(&make_progress(
                DownloadStatus::Downloading,
                snapshot.downloaded,
                snapshot.total,
                self.start_time.elapsed().as_secs_f64(),
                &self.dest,
                &self.tmp,
                None,
            ));
        }
    }
}

impl HttpDownloader {
    pub fn new(director: Arc<RequestDirector>) -> Self {
        Self { director }
    }

    async fn try_paradl_engine_download(
        &self,
        url: &str,
        dest: &Path,
        tmp_path: &Path,
        opts: &DownloadOptions,
        progress: &Option<ProgressCallback>,
        start_time: Instant,
    ) -> Result<Option<DownloadResult>, DownloadError> {
        let Ok(parsed_url) = Url::parse(url) else {
            return Ok(None);
        };
        if !matches!(parsed_url.scheme(), "http" | "https") {
            return Ok(None);
        }

        let mut headers = http::HeaderMap::new();
        for (k, v) in &opts.headers {
            if let (Ok(name), Ok(val)) = (
                http::header::HeaderName::from_bytes(k.as_bytes()),
                http::header::HeaderValue::from_str(v),
            ) {
                headers.insert(name, val);
            }
        }

        let can_resume_pdl = opts.continuedl
            && paradl_engine::naming::state_path(dest).exists()
            && paradl_engine::naming::part_path(dest).exists();

        let target = Target {
            url: parsed_url,
            dest: dest.to_path_buf(),
            connections: clamp_connections(
                u32::try_from(opts.max_concurrent_fragments).unwrap_or(MAX_CONNECTIONS),
            ),
            headers,
            rate_limit_bps: opts.rate_limit_bytes_per_sec,
            resume: can_resume_pdl,
            proxy: opts.proxy.clone(),
            watchdog: Some(WatchdogConfig::default()),
            ..Target::default()
        };

        let engine = NdEngine::new();
        let Ok(plan) = engine.plan(&target).await else {
            return Ok(None);
        };
        if !plan.resumable || plan.size.is_none_or(|s| s < PARALLEL_THRESHOLD_BYTES) {
            return Ok(None);
        }

        let mut sink = ParadlSink {
            dest: dest.to_path_buf(),
            tmp: tmp_path.to_path_buf(),
            start_time,
            progress: progress.clone(),
        };
        let result = engine
            .download(plan, &mut sink)
            .await
            .map_err(|e| DownloadError::Unsupported(format!("paraDL engine failed: {e}")))?;

        if !result.success {
            return Err(DownloadError::Unsupported(
                result
                    .error
                    .unwrap_or_else(|| "paraDL transfer failed".to_owned()),
            ));
        }

        if let Some(cb) = progress {
            cb(&make_progress(
                DownloadStatus::Finished,
                result.bytes_downloaded,
                Some(result.bytes_downloaded),
                start_time.elapsed().as_secs_f64(),
                dest,
                tmp_path,
                None,
            ));
        }

        Ok(Some(DownloadResult {
            filepath: dest.to_path_buf(),
            bytes_written: result.bytes_downloaded,
            resumed_from: 0,
        }))
    }
}

/// Parses an HTTP `Content-Range` header like `bytes 100-199/500` or `bytes 100-199/*`.
/// Returns `(start, end, total_len)`.
pub fn parse_content_range(header: &str) -> Option<(u64, u64, Option<u64>)> {
    let rest = header.trim().strip_prefix("bytes")?.trim();
    let (range_part, total_part) = rest.split_once('/')?;
    let (start_s, end_s) = range_part.split_once('-')?;
    let start = start_s.trim().parse::<u64>().ok()?;
    let end = end_s.trim().parse::<u64>().ok()?;
    let total = if total_part.trim() == "*" {
        None
    } else {
        Some(total_part.trim().parse::<u64>().ok()?)
    };
    Some((start, end, total))
}

fn is_retryable_net_error(err: &NetError) -> bool {
    match err {
        NetError::TransportError(_) | NetError::IncompleteRead { .. } => true,
        NetError::HttpError { status, .. } => *status >= 500 || *status == 429,
        _ => false,
    }
}

#[async_trait]
impl FileDownloader for HttpDownloader {
    fn fd_name(&self) -> &str {
        "http"
    }

    async fn download(
        &self,
        url: &str,
        dest: &Path,
        opts: &DownloadOptions,
        progress: Option<ProgressCallback>,
    ) -> Result<DownloadResult, DownloadError> {
        if let Some(parent) = dest.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).await?;
        }

        let tmp_path = temp_filename(dest, opts.nopart);
        let mut resume_len = if opts.continuedl && tmp_path.exists() {
            fs::metadata(&tmp_path).await.map(|m| m.len()).unwrap_or(0)
        } else {
            0
        };
        let initial_resume_len = resume_len;
        let start_time = Instant::now();
        let limiter = RateLimiter::new(opts.rate_limit_bytes_per_sec);

        if resume_len == 0
            && opts.http_chunk_size.is_none()
            && let Some(result) = self
                .try_paradl_engine_download(url, dest, &tmp_path, opts, &progress, start_time)
                .await?
        {
            return Ok(result);
        }

        let mut attempt = 0u32;
        let mut total_expected: Option<u64> = None;

        loop {
            let mut req = Request::get(url)?;
            req.timeout = opts.timeout;
            // Disable transparent compression when downloading raw media unless overridden.
            req = req.with_header("Accept-Encoding", "identity")?;
            for (k, v) in &opts.headers {
                req = req.with_header(k, v)?;
            }

            let range_start = if resume_len > 0 {
                Some(resume_len)
            } else if opts.http_chunk_size.is_some() {
                Some(0)
            } else {
                None
            };

            let range_end = match (range_start, opts.http_chunk_size) {
                (Some(rs), Some(chunk)) if chunk > 0 => {
                    let end = rs.saturating_add(chunk).saturating_sub(1);
                    Some(match total_expected {
                        Some(total) if total > 0 => end.min(total - 1),
                        _ => end,
                    })
                }
                _ => None,
            };

            if let Some(rs) = range_start {
                let range_hdr = match range_end {
                    Some(re) => format!("bytes={rs}-{re}"),
                    None => format!("bytes={rs}-"),
                };
                req = req.with_header("Range", &range_hdr)?;
            }

            let resp = match self.director.send(&req).await {
                Ok(r) => r,
                Err(NetError::HttpError { status: 416, .. }) if resume_len > 0 => {
                    // Server says requested range is not satisfiable; assume file is complete
                    // if we already have bytes, and rename .part -> dest.
                    if tmp_path != dest {
                        fs::rename(&tmp_path, dest).await?;
                    }
                    if let Some(cb) = &progress {
                        cb(&make_progress(
                            DownloadStatus::Finished,
                            resume_len,
                            Some(resume_len),
                            start_time.elapsed().as_secs_f64(),
                            dest,
                            &tmp_path,
                            None,
                        ));
                    }
                    return Ok(DownloadResult {
                        filepath: dest.to_path_buf(),
                        bytes_written: resume_len,
                        resumed_from: initial_resume_len,
                    });
                }
                Err(err) if is_retryable_net_error(&err) && attempt < opts.retries => {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(200 * u64::from(attempt))).await;
                    continue;
                }
                Err(err) => return Err(DownloadError::Network(err)),
            };

            let mut append_mode = false;
            if let Some(rs) = range_start {
                if let Some(cr) = resp.get_header("Content-Range")
                    && let Some((cr_start, _cr_end, cr_total)) = parse_content_range(cr)
                    && cr_start == rs
                {
                    append_mode = rs > 0;
                    if let Some(t) = cr_total {
                        total_expected = Some(t);
                    }
                } else {
                    // Server ignored Range or returned mismatched Content-Range: restart from 0.
                    resume_len = 0;
                    append_mode = false;
                    total_expected = resp
                        .get_header("Content-Length")
                        .and_then(|s| s.trim().parse::<u64>().ok());
                }
            } else {
                total_expected = resp
                    .get_header("Content-Length")
                    .and_then(|s| s.trim().parse::<u64>().ok());
            }

            let mut file = if append_mode {
                OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&tmp_path)
                    .await?
            } else {
                OpenOptions::new()
                    .create(true)
                    .write(true)
                    .truncate(true)
                    .open(&tmp_path)
                    .await?
            };

            let mut stream = resp.into_stream();
            let mut stream_err: Option<NetError> = None;

            while let Some(item) = stream.next().await {
                match item {
                    Ok(chunk) => {
                        if chunk.is_empty() {
                            continue;
                        }
                        file.write_all(&chunk).await?;
                        resume_len = resume_len.saturating_add(chunk.len() as u64);
                        limiter.consume(chunk.len() as u64).await;

                        if let Some(cb) = &progress {
                            cb(&make_progress(
                                DownloadStatus::Downloading,
                                resume_len,
                                total_expected,
                                start_time.elapsed().as_secs_f64(),
                                dest,
                                &tmp_path,
                                None,
                            ));
                        }
                    }
                    Err(e) => {
                        stream_err = Some(e);
                        break;
                    }
                }
            }

            file.flush().await?;
            drop(file);

            if let Some(err) = stream_err {
                if is_retryable_net_error(&err) && attempt < opts.retries {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(200 * u64::from(attempt))).await;
                    continue;
                }
                return Err(DownloadError::Network(err));
            }

            if let Some(expected) = total_expected
                && resume_len < expected
            {
                if opts.http_chunk_size.is_some() {
                    // Fetch next chunk.
                    continue;
                }
                if attempt < opts.retries {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(200 * u64::from(attempt))).await;
                    continue;
                }
                return Err(DownloadError::ContentTooShort {
                    downloaded: resume_len,
                    expected,
                });
            }

            break;
        }

        if tmp_path != dest {
            fs::rename(&tmp_path, dest).await?;
        }

        if let Some(cb) = &progress {
            cb(&make_progress(
                DownloadStatus::Finished,
                resume_len,
                total_expected.or(Some(resume_len)),
                start_time.elapsed().as_secs_f64(),
                dest,
                &tmp_path,
                None,
            ));
        }

        Ok(DownloadResult {
            filepath: dest.to_path_buf(),
            bytes_written: resume_len,
            resumed_from: initial_resume_len,
        })
    }
}
