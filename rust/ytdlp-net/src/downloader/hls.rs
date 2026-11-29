use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aes::Aes128;
use async_trait::async_trait;
use bytes::Bytes;
use cbc::cipher::block_padding::NoPadding;
use cbc::cipher::{BlockModeDecrypt, KeyIvInit};
use futures::StreamExt;
use tokio::fs::{self, OpenOptions};
use tokio::io::AsyncWriteExt;
use tokio::sync::Mutex;
use url::Url;

use super::rate_limit::RateLimiter;
use super::types::{
    DownloadError, DownloadOptions, DownloadResult, DownloadStatus, FileDownloader,
    ProgressCallback, make_progress, temp_filename,
};
use crate::networking::{NetError, Request, RequestDirector};

type Aes128CbcDec = cbc::Decryptor<Aes128>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HlsKeyMethod {
    None,
    Aes128 { uri: String, iv: Option<[u8; 16]> },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ByteRange {
    pub length: u64,
    pub offset: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HlsSegment {
    pub url: String,
    pub sequence: u64,
    pub byte_range: Option<(u64, u64)>,
    pub key: Option<HlsKeyMethod>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HlsVariant {
    pub url: String,
    pub bandwidth: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum M3u8Playlist {
    Master {
        variants: Vec<HlsVariant>,
    },
    Media {
        media_sequence: u64,
        init_segment: Option<(String, Option<(u64, u64)>)>,
        segments: Vec<HlsSegment>,
    },
}

/// Parses M3U8 attribute lists like `METHOD=AES-128,URI="https://...",IV=0x0102...`.
pub fn parse_m3u8_attributes(input: &str) -> HashMap<String, String> {
    let mut attrs = HashMap::new();
    let mut rest = input.trim();
    while !rest.is_empty() {
        let Some(eq_idx) = rest.find('=') else {
            break;
        };
        let key = rest[..eq_idx].trim().to_string();
        rest = rest[eq_idx + 1..].trim_start();
        let val = if let Some(after_quote) = rest.strip_prefix('"') {
            if let Some(end_q) = after_quote.find('"') {
                let v = after_quote[..end_q].to_string();
                rest = after_quote[end_q + 1..].trim_start();
                rest = rest.strip_prefix(',').unwrap_or(rest).trim_start();
                v
            } else {
                let v = after_quote.to_string();
                rest = "";
                v
            }
        } else if let Some(comma_idx) = rest.find(',') {
            let v = rest[..comma_idx].trim().to_string();
            rest = rest[comma_idx + 1..].trim_start();
            v
        } else {
            let v = rest.trim().to_string();
            rest = "";
            v
        };
        attrs.insert(key, val);
    }
    attrs
}

fn parse_hex_iv(raw: &str) -> Result<[u8; 16], DownloadError> {
    let hex_str = raw
        .strip_prefix("0x")
        .or_else(|| raw.strip_prefix("0X"))
        .unwrap_or(raw);
    if hex_str.len() > 32 || hex_str.is_empty() {
        return Err(DownloadError::ManifestError(format!(
            "Invalid AES-128 IV: {raw}"
        )));
    }
    let padded = format!("{hex_str:0>32}");
    let mut iv = [0u8; 16];
    for (i, slot) in iv.iter_mut().enumerate() {
        let byte_str = &padded[i * 2..i * 2 + 2];
        *slot = u8::from_str_radix(byte_str, 16)
            .map_err(|_| DownloadError::ManifestError(format!("Invalid AES-128 IV hex: {raw}")))?;
    }
    Ok(iv)
}

fn parse_byte_range(raw: &str, prev_end: u64) -> Result<(u64, u64), DownloadError> {
    let raw = raw.trim();
    let (len_str, off_str) = match raw.split_once('@') {
        Some((l, o)) => (l, Some(o)),
        None => (raw, None),
    };
    let length = len_str
        .trim()
        .parse::<u64>()
        .map_err(|_| DownloadError::ManifestError(format!("Invalid BYTERANGE length: {raw}")))?;
    let offset = match off_str {
        Some(o) => o.trim().parse::<u64>().map_err(|_| {
            DownloadError::ManifestError(format!("Invalid BYTERANGE offset: {raw}"))
        })?,
        None => prev_end,
    };
    Ok((offset, length))
}

fn resolve_uri(base: &Url, rel: &str) -> Result<String, DownloadError> {
    base.join(rel.trim())
        .map(|u| u.to_string())
        .map_err(|e| DownloadError::ManifestError(format!("Invalid URI '{rel}': {e}")))
}

/// Parses an M3U8 master or media playlist.
pub fn parse_m3u8(manifest: &str, base_url: &str) -> Result<M3u8Playlist, DownloadError> {
    if manifest.contains("skd://")
        || manifest.contains("com.apple.streamingkeydelivery")
        || manifest.contains("com.microsoft.playready")
    {
        return Err(DownloadError::Unsupported(
            "HLS stream is DRM protected".to_string(),
        ));
    }

    let base = Url::parse(base_url)
        .map_err(|e| DownloadError::ManifestError(format!("Invalid base URL: {e}")))?;

    let lines: Vec<&str> = manifest.lines().map(str::trim).collect();
    if lines.iter().any(|l| l.starts_with("#EXT-X-STREAM-INF:")) {
        let mut variants = Vec::new();
        let mut pending_bw: Option<u64> = None;
        for line in lines {
            if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
                let attrs = parse_m3u8_attributes(rest);
                pending_bw = attrs.get("BANDWIDTH").and_then(|b| b.parse::<u64>().ok());
            } else if !line.is_empty()
                && !line.starts_with('#')
                && let Some(bw) = pending_bw.take()
            {
                variants.push(HlsVariant {
                    url: resolve_uri(&base, line)?,
                    bandwidth: bw,
                });
            }
        }
        return Ok(M3u8Playlist::Master { variants });
    }

    let mut media_sequence: u64 = 0;
    let mut current_key: Option<HlsKeyMethod> = None;
    let mut init_segment: Option<(String, Option<(u64, u64)>)> = None;
    let mut next_byte_range: Option<(u64, u64)> = None;
    let mut last_br_end: u64 = 0;
    let mut expect_segment = false;
    let mut segments = Vec::new();
    let mut seg_idx: u64 = 0;

    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXT-X-MEDIA-SEQUENCE:") {
            media_sequence = rest.trim().parse::<u64>().unwrap_or(0);
        } else if let Some(rest) = line.strip_prefix("#EXT-X-KEY:") {
            let attrs = parse_m3u8_attributes(rest);
            let method = attrs.get("METHOD").map(String::as_str).unwrap_or("NONE");
            match method {
                "NONE" => current_key = Some(HlsKeyMethod::None),
                "AES-128" => {
                    let uri = attrs.get("URI").ok_or_else(|| {
                        DownloadError::ManifestError("AES-128 key missing URI".to_string())
                    })?;
                    let iv = match attrs.get("IV") {
                        Some(raw_iv) => Some(parse_hex_iv(raw_iv)?),
                        None => None,
                    };
                    current_key = Some(HlsKeyMethod::Aes128 {
                        uri: resolve_uri(&base, uri)?,
                        iv,
                    });
                }
                other => {
                    return Err(DownloadError::Unsupported(format!(
                        "Unsupported HLS key method: {other}"
                    )));
                }
            }
        } else if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
            let attrs = parse_m3u8_attributes(rest);
            if let Some(uri) = attrs.get("URI") {
                let br = match attrs.get("BYTERANGE") {
                    Some(raw_br) => Some(parse_byte_range(raw_br, 0)?),
                    None => None,
                };
                init_segment = Some((resolve_uri(&base, uri)?, br));
            }
        } else if let Some(rest) = line.strip_prefix("#EXT-X-BYTERANGE:") {
            let (off, len) = parse_byte_range(rest, last_br_end)?;
            last_br_end = off.saturating_add(len);
            next_byte_range = Some((off, len));
        } else if line.starts_with("#EXTINF:") {
            expect_segment = true;
        } else if !line.starts_with('#') && expect_segment {
            let url = resolve_uri(&base, line)?;
            segments.push(HlsSegment {
                url,
                sequence: media_sequence.saturating_add(seg_idx),
                byte_range: next_byte_range.take(),
                key: current_key.clone(),
            });
            seg_idx += 1;
            expect_segment = false;
        }
    }

    Ok(M3u8Playlist::Media {
        media_sequence,
        init_segment,
        segments,
    })
}

/// Decrypts an AES-128-CBC encrypted HLS segment and removes PKCS#7 padding.
pub fn decrypt_aes128_cbc(
    ciphertext: &[u8],
    key: &[u8; 16],
    iv: &[u8; 16],
) -> Result<Vec<u8>, DownloadError> {
    if ciphertext.is_empty() {
        return Ok(Vec::new());
    }
    if !ciphertext.len().is_multiple_of(16) {
        return Err(DownloadError::Decryption(format!(
            "AES-128-CBC ciphertext length {} is not a multiple of 16",
            ciphertext.len()
        )));
    }
    let mut buf = ciphertext.to_vec();
    let dec = Aes128CbcDec::new(key.into(), iv.into());
    dec.decrypt_padded::<NoPadding>(&mut buf)
        .map_err(|e| DownloadError::Decryption(format!("AES-128-CBC decrypt failed: {e}")))?;

    // Unpad PKCS#7.
    let Some(&pad_len_byte) = buf.last() else {
        return Ok(buf);
    };
    let pad_len = usize::from(pad_len_byte);
    if pad_len == 0 || pad_len > 16 || pad_len > buf.len() {
        return Err(DownloadError::Decryption(format!(
            "Invalid PKCS#7 padding byte: {pad_len}"
        )));
    }
    let split_at = buf.len() - pad_len;
    if !buf[split_at..].iter().all(|&b| usize::from(b) == pad_len) {
        return Err(DownloadError::Decryption(
            "Invalid PKCS#7 padding bytes".to_string(),
        ));
    }
    buf.truncate(split_at);
    Ok(buf)
}

/// Native HLS (M3U8) downloader with concurrent segment fetch and AES-128-CBC decryption.
pub struct HlsDownloader {
    director: Arc<RequestDirector>,
}

impl HlsDownloader {
    pub fn new(director: Arc<RequestDirector>) -> Self {
        Self { director }
    }

    async fn fetch_bytes_with_retries(
        &self,
        url: &str,
        byte_range: Option<(u64, u64)>,
        opts: &DownloadOptions,
    ) -> Result<Bytes, DownloadError> {
        let mut attempt = 0u32;
        loop {
            let mut req = Request::get(url)?;
            req.timeout = opts.timeout;
            for (k, v) in &opts.headers {
                req = req.with_header(k, v)?;
            }
            if let Some((offset, len)) = byte_range
                && len > 0
            {
                let end = offset.saturating_add(len).saturating_sub(1);
                req = req.with_header("Range", &format!("bytes={offset}-{end}"))?;
            }

            match self.director.send(&req).await {
                Ok(resp) => match resp.bytes().await {
                    Ok(b) => return Ok(b),
                    Err(e) if is_retryable(&e) && attempt < opts.retries => {
                        attempt += 1;
                        tokio::time::sleep(Duration::from_millis(200 * u64::from(attempt))).await;
                    }
                    Err(e) => return Err(DownloadError::Network(e)),
                },
                Err(e) if is_retryable(&e) && attempt < opts.retries => {
                    attempt += 1;
                    tokio::time::sleep(Duration::from_millis(200 * u64::from(attempt))).await;
                }
                Err(e) => return Err(DownloadError::Network(e)),
            }
        }
    }
}

fn is_retryable(err: &NetError) -> bool {
    match err {
        NetError::TransportError(_) | NetError::IncompleteRead { .. } => true,
        NetError::HttpError { status, .. } => *status >= 500 || *status == 429,
        _ => false,
    }
}

#[async_trait]
impl FileDownloader for HlsDownloader {
    fn fd_name(&self) -> &str {
        "hlsnative"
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

        let mut manifest_url = url.to_string();
        let mut playlist = {
            let bytes = self
                .fetch_bytes_with_retries(&manifest_url, None, opts)
                .await?;
            let text = String::from_utf8_lossy(&bytes);
            parse_m3u8(&text, &manifest_url)?
        };

        if let M3u8Playlist::Master { variants } = playlist {
            let best = variants
                .into_iter()
                .max_by_key(|v| v.bandwidth)
                .ok_or_else(|| {
                    DownloadError::ManifestError("Master playlist has no variants".to_string())
                })?;
            manifest_url = best.url;
            let bytes = self
                .fetch_bytes_with_retries(&manifest_url, None, opts)
                .await?;
            let text = String::from_utf8_lossy(&bytes);
            playlist = parse_m3u8(&text, &manifest_url)?;
        }

        let M3u8Playlist::Media {
            init_segment,
            segments,
            ..
        } = playlist
        else {
            return Err(DownloadError::ManifestError(
                "Nested master playlists are not supported".to_string(),
            ));
        };

        let tmp_path = temp_filename(dest, opts.nopart);
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&tmp_path)
            .await?;

        let start_time = Instant::now();
        let limiter = Arc::new(RateLimiter::new(opts.rate_limit_bytes_per_sec));
        let mut total_written: u64 = 0;

        if let Some((init_url, init_br)) = init_segment {
            let data = self
                .fetch_bytes_with_retries(&init_url, init_br, opts)
                .await?;
            limiter.consume(data.len() as u64).await;
            file.write_all(&data).await?;
            total_written = total_written.saturating_add(data.len() as u64);
        }

        let total_frags = segments.len();
        let concurrency = opts.max_concurrent_fragments.max(1);
        let key_cache: Arc<Mutex<HashMap<String, [u8; 16]>>> = Arc::new(Mutex::new(HashMap::new()));

        let mut stream = futures::stream::iter(segments.into_iter().enumerate())
            .map(|(idx, seg)| {
                let key_cache = Arc::clone(&key_cache);
                let limiter = Arc::clone(&limiter);
                async move {
                    let raw = self
                        .fetch_bytes_with_retries(&seg.url, seg.byte_range, opts)
                        .await?;
                    limiter.consume(raw.len() as u64).await;

                    let plain = match seg.key {
                        Some(HlsKeyMethod::Aes128 { uri, iv }) => {
                            let key = {
                                let cached = key_cache.lock().await.get(&uri).copied();
                                if let Some(k) = cached {
                                    k
                                } else {
                                    let key_bytes =
                                        self.fetch_bytes_with_retries(&uri, None, opts).await?;
                                    if key_bytes.len() != 16 {
                                        return Err(DownloadError::Decryption(format!(
                                            "Expected 16-byte AES-128 key, got {} bytes",
                                            key_bytes.len()
                                        )));
                                    }
                                    let mut arr = [0u8; 16];
                                    arr.copy_from_slice(&key_bytes);
                                    key_cache.lock().await.insert(uri, arr);
                                    arr
                                }
                            };
                            let seg_iv = iv.unwrap_or_else(|| (seg.sequence as u128).to_be_bytes());
                            decrypt_aes128_cbc(&raw, &key, &seg_iv)?
                        }
                        _ => raw.to_vec(),
                    };

                    Ok::<(usize, Vec<u8>), DownloadError>((idx, plain))
                }
            })
            .buffered(concurrency);

        while let Some(res) = stream.next().await {
            let (idx, data) = res?;
            file.write_all(&data).await?;
            total_written = total_written.saturating_add(data.len() as u64);

            if let Some(cb) = &progress {
                cb(&make_progress(
                    DownloadStatus::Downloading,
                    total_written,
                    None,
                    start_time.elapsed().as_secs_f64(),
                    dest,
                    &tmp_path,
                    Some(idx + 1).zip(Some(total_frags)),
                ));
            }
        }

        file.flush().await?;
        drop(file);

        if tmp_path != dest {
            fs::rename(&tmp_path, dest).await?;
        }

        if let Some(cb) = &progress {
            cb(&make_progress(
                DownloadStatus::Finished,
                total_written,
                Some(total_written),
                start_time.elapsed().as_secs_f64(),
                dest,
                &tmp_path,
                Some((total_frags, total_frags)),
            ));
        }

        Ok(DownloadResult {
            filepath: dest.to_path_buf(),
            bytes_written: total_written,
            resumed_from: 0,
        })
    }
}
