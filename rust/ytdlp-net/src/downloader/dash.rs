use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bytes::Bytes;
use futures::StreamExt;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use tokio::fs::{self, OpenOptions};
use tokio::io::AsyncWriteExt;
use url::Url;

use super::rate_limit::RateLimiter;
use super::types::{
    DownloadError, DownloadOptions, DownloadResult, DownloadStatus, FileDownloader,
    ProgressCallback, make_progress, temp_filename,
};
use crate::networking::{NetError, Request, RequestDirector};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DashSegment {
    pub url: String,
    pub byte_range: Option<(u64, u64)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DashRepresentation {
    pub id: String,
    pub bandwidth: u64,
    pub mime_type: Option<String>,
    pub init_segment: Option<DashSegment>,
    pub segments: Vec<DashSegment>,
}

#[derive(Debug, Clone, Default)]
struct SegmentTemplate {
    initialization: Option<String>,
    media: Option<String>,
    timescale: u64,
    duration: Option<u64>,
    start_number: u64,
    timeline: Vec<(Option<u64>, u64, u64)>, // (t, d, r)
}

/// Parses ISO 8601 duration strings like `PT1M30.5S` into seconds.
pub fn parse_iso8601_duration(raw: &str) -> Option<f64> {
    let s = raw.trim().strip_prefix("PT")?;
    let mut total = 0.0;
    let mut num_buf = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() || ch == '.' {
            num_buf.push(ch);
        } else {
            let val: f64 = num_buf.parse().ok()?;
            num_buf.clear();
            match ch {
                'H' => total += val * 3600.0,
                'M' => total += val * 60.0,
                'S' => total += val,
                _ => return None,
            }
        }
    }
    Some(total)
}

/// Expands DASH SegmentTemplate variables (`$RepresentationID$`, `$Number$`, `$Number%0Nd$`, `$Time$`, `$$`).
pub fn expand_dash_template(template: &str, rep_id: &str, number: u64, time: u64) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find('$') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('$') else {
            out.push('$');
            out.push_str(after);
            return out;
        };
        let token = &after[..end];
        if token.is_empty() {
            out.push('$');
        } else if token == "RepresentationID" {
            out.push_str(rep_id);
        } else if let Some(fmt_spec) = token.strip_prefix("Number") {
            out.push_str(&format_dash_u64(number, fmt_spec));
        } else if let Some(fmt_spec) = token.strip_prefix("Time") {
            out.push_str(&format_dash_u64(time, fmt_spec));
        } else {
            out.push('$');
            out.push_str(token);
            out.push('$');
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

fn format_dash_u64(val: u64, fmt_spec: &str) -> String {
    if let Some(width_s) = fmt_spec
        .strip_prefix("%0")
        .and_then(|s| s.strip_suffix('d'))
        && let Ok(width) = width_s.parse::<usize>()
    {
        return format!("{val:0width$}");
    }
    val.to_string()
}

fn attr_val(e: &BytesStart<'_>, name: &str) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.as_ref() == name)
        .map(|a| a.value.into_owned())
}

fn resolve_dash_url(base: &Url, rel: &str) -> Result<String, DownloadError> {
    base.join(rel.trim())
        .map(|u| u.to_string())
        .map_err(|e| DownloadError::ManifestError(format!("Invalid DASH URL '{rel}': {e}")))
}

fn parse_dash_range(raw: &str) -> Option<(u64, u64)> {
    let (s, e) = raw.trim().split_once('-')?;
    let start = s.trim().parse::<u64>().ok()?;
    let end = e.trim().parse::<u64>().ok()?;
    if end >= start {
        Some((start, end - start + 1))
    } else {
        None
    }
}

/// Parses a DASH MPD manifest into a list of `DashRepresentation`s.
pub fn parse_mpd(mpd_xml: &str, base_url: &str) -> Result<Vec<DashRepresentation>, DownloadError> {
    let mut reader = Reader::from_str(mpd_xml);
    reader.config_mut().trim_text(true);

    let root_base = Url::parse(base_url)
        .map_err(|e| DownloadError::ManifestError(format!("Invalid base URL: {e}")))?;

    let mut mpd_duration_secs: Option<f64> = None;
    let mut base_urls: Vec<String> = vec![root_base.to_string()];
    let mut in_base_url = false;
    let mut in_segment_timeline = false;

    let mut adapt_tmpl: Option<SegmentTemplate> = None;
    let mut rep_tmpl: Option<SegmentTemplate> = None;
    let mut current_rep: Option<(String, u64, Option<String>)> = None;
    let mut current_init: Option<DashSegment> = None;
    let mut current_segments: Vec<DashSegment> = Vec::new();
    let mut in_rep = false;
    let mut in_adapt = false;

    let mut representations = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = e.name();
                match name.as_ref() {
                    "MPD" => {
                        if let Some(d) = attr_val(&e, "mediaPresentationDuration") {
                            mpd_duration_secs = parse_iso8601_duration(&d);
                        }
                    }
                    "BaseURL" => {
                        in_base_url = true;
                    }
                    "AdaptationSet" => {
                        in_adapt = true;
                        adapt_tmpl = None;
                    }
                    "Representation" => {
                        in_rep = true;
                        rep_tmpl = None;
                        current_init = None;
                        current_segments.clear();
                        let id = attr_val(&e, "id").unwrap_or_else(|| "0".to_string());
                        let bw = attr_val(&e, "bandwidth")
                            .and_then(|s| s.parse::<u64>().ok())
                            .unwrap_or(0);
                        let mime = attr_val(&e, "mimeType");
                        current_rep = Some((id, bw, mime));
                    }
                    "SegmentTemplate" => {
                        let tmpl = parse_segment_template_attrs(&e);
                        if in_rep {
                            rep_tmpl = Some(tmpl);
                        } else if in_adapt {
                            adapt_tmpl = Some(tmpl);
                        }
                    }
                    "SegmentTimeline" => {
                        in_segment_timeline = true;
                    }
                    "S" if in_segment_timeline => {
                        if let Some(tmpl) = rep_tmpl.as_mut().or(adapt_tmpl.as_mut()) {
                            let t = attr_val(&e, "t").and_then(|s| s.parse::<u64>().ok());
                            let d = attr_val(&e, "d")
                                .and_then(|s| s.parse::<u64>().ok())
                                .unwrap_or(0);
                            let r = attr_val(&e, "r")
                                .and_then(|s| s.parse::<u64>().ok())
                                .unwrap_or(0);
                            tmpl.timeline.push((t, d, r));
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                let name = e.name();
                match name.as_ref() {
                    "Representation" => {
                        let id = attr_val(&e, "id").unwrap_or_else(|| "0".to_string());
                        let bw = attr_val(&e, "bandwidth")
                            .and_then(|s| s.parse::<u64>().ok())
                            .unwrap_or(0);
                        let mime = attr_val(&e, "mimeType");
                        let cur_base = effective_base(&base_urls, &root_base)?;
                        let (init_seg, segs) = if let Some(tmpl) = adapt_tmpl.as_ref() {
                            build_template_segments(tmpl, &id, &cur_base, mpd_duration_secs)?
                        } else if base_urls.len() > 1 {
                            (
                                None,
                                vec![DashSegment {
                                    url: cur_base.to_string(),
                                    byte_range: None,
                                }],
                            )
                        } else {
                            (None, Vec::new())
                        };
                        representations.push(DashRepresentation {
                            id,
                            bandwidth: bw,
                            mime_type: mime,
                            init_segment: init_seg,
                            segments: segs,
                        });
                    }
                    "SegmentTemplate" => {
                        let tmpl = parse_segment_template_attrs(&e);
                        if in_rep {
                            rep_tmpl = Some(tmpl);
                        } else if in_adapt {
                            adapt_tmpl = Some(tmpl);
                        }
                    }
                    "S" if in_segment_timeline => {
                        if let Some(tmpl) = rep_tmpl.as_mut().or(adapt_tmpl.as_mut()) {
                            let t = attr_val(&e, "t").and_then(|s| s.parse::<u64>().ok());
                            let d = attr_val(&e, "d")
                                .and_then(|s| s.parse::<u64>().ok())
                                .unwrap_or(0);
                            let r = attr_val(&e, "r")
                                .and_then(|s| s.parse::<u64>().ok())
                                .unwrap_or(0);
                            tmpl.timeline.push((t, d, r));
                        }
                    }
                    "Initialization" if in_rep => {
                        if let Some(src) = attr_val(&e, "sourceURL") {
                            let cur_base = effective_base(&base_urls, &root_base)?;
                            let br = attr_val(&e, "range").and_then(|r| parse_dash_range(&r));
                            current_init = Some(DashSegment {
                                url: resolve_dash_url(&cur_base, &src)?,
                                byte_range: br,
                            });
                        }
                    }
                    "SegmentURL" if in_rep => {
                        if let Some(media) = attr_val(&e, "media") {
                            let cur_base = effective_base(&base_urls, &root_base)?;
                            let br = attr_val(&e, "mediaRange").and_then(|r| parse_dash_range(&r));
                            current_segments.push(DashSegment {
                                url: resolve_dash_url(&cur_base, &media)?,
                                byte_range: br,
                            });
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Text(t)) if in_base_url => {
                let text = t.xml_content(quick_xml::XmlVersion::Implicit1_0);
                let cur_base = effective_base(&base_urls, &root_base)?;
                let resolved = resolve_dash_url(&cur_base, text.as_ref())?;
                base_urls.push(resolved);
            }
            Ok(Event::End(e)) => {
                let name = e.name();
                match name.as_ref() {
                    "BaseURL" => in_base_url = false,
                    "SegmentTimeline" => in_segment_timeline = false,
                    "AdaptationSet" => {
                        in_adapt = false;
                        adapt_tmpl = None;
                    }
                    "Representation" => {
                        in_rep = false;
                        if let Some((id, bandwidth, mime_type)) = current_rep.take() {
                            let cur_base = effective_base(&base_urls, &root_base)?;
                            let mut init_seg = current_init.take();
                            let mut segs = std::mem::take(&mut current_segments);

                            if segs.is_empty()
                                && let Some(tmpl) = rep_tmpl.take().or_else(|| adapt_tmpl.clone())
                            {
                                let (i_seg, t_segs) = build_template_segments(
                                    &tmpl,
                                    &id,
                                    &cur_base,
                                    mpd_duration_secs,
                                )?;
                                if init_seg.is_none() {
                                    init_seg = i_seg;
                                }
                                segs = t_segs;
                            } else if segs.is_empty() && base_urls.len() > 1 {
                                segs.push(DashSegment {
                                    url: cur_base.to_string(),
                                    byte_range: None,
                                });
                            }

                            representations.push(DashRepresentation {
                                id,
                                bandwidth,
                                mime_type,
                                init_segment: init_seg,
                                segments: segs,
                            });
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(DownloadError::ManifestError(format!(
                    "MPD XML parse error: {e}"
                )));
            }
            _ => {}
        }
    }

    Ok(representations)
}

fn parse_segment_template_attrs(e: &BytesStart<'_>) -> SegmentTemplate {
    SegmentTemplate {
        initialization: attr_val(e, "initialization"),
        media: attr_val(e, "media"),
        timescale: attr_val(e, "timescale")
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(1),
        duration: attr_val(e, "duration").and_then(|s| s.parse::<u64>().ok()),
        start_number: attr_val(e, "startNumber")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(1),
        timeline: Vec::new(),
    }
}

fn effective_base(stack: &[String], fallback: &Url) -> Result<Url, DownloadError> {
    match stack.last() {
        Some(s) => Url::parse(s)
            .map_err(|e| DownloadError::ManifestError(format!("Invalid BaseURL '{s}': {e}"))),
        None => Ok(fallback.clone()),
    }
}

fn build_template_segments(
    tmpl: &SegmentTemplate,
    rep_id: &str,
    base: &Url,
    mpd_duration_secs: Option<f64>,
) -> Result<(Option<DashSegment>, Vec<DashSegment>), DownloadError> {
    let init = match &tmpl.initialization {
        Some(raw) => {
            let expanded = expand_dash_template(raw, rep_id, tmpl.start_number, 0);
            Some(DashSegment {
                url: resolve_dash_url(base, &expanded)?,
                byte_range: None,
            })
        }
        None => None,
    };

    let mut segs = Vec::new();
    let Some(media_tmpl) = &tmpl.media else {
        return Ok((init, segs));
    };

    if !tmpl.timeline.is_empty() {
        let mut cur_time: u64 = 0;
        let mut cur_num: u64 = tmpl.start_number;
        for &(t, d, r) in &tmpl.timeline {
            if let Some(explicit_t) = t {
                cur_time = explicit_t;
            }
            for _ in 0..=r {
                let expanded = expand_dash_template(media_tmpl, rep_id, cur_num, cur_time);
                segs.push(DashSegment {
                    url: resolve_dash_url(base, &expanded)?,
                    byte_range: None,
                });
                cur_time = cur_time.saturating_add(d);
                cur_num = cur_num.saturating_add(1);
            }
        }
    } else if let (Some(seg_dur), Some(total_secs)) = (tmpl.duration, mpd_duration_secs)
        && seg_dur > 0
    {
        let total_ticks = (total_secs * tmpl.timescale as f64).ceil() as u64;
        let count = total_ticks.div_ceil(seg_dur).max(1);
        for i in 0..count {
            let num = tmpl.start_number.saturating_add(i);
            let time = i.saturating_mul(seg_dur);
            let expanded = expand_dash_template(media_tmpl, rep_id, num, time);
            segs.push(DashSegment {
                url: resolve_dash_url(base, &expanded)?,
                byte_range: None,
            });
        }
    }

    Ok((init, segs))
}

/// Native DASH (MPD) segment downloader.
pub struct DashDownloader {
    director: Arc<RequestDirector>,
}

impl DashDownloader {
    pub fn new(director: Arc<RequestDirector>) -> Self {
        Self { director }
    }

    async fn fetch_segment(
        &self,
        seg: &DashSegment,
        opts: &DownloadOptions,
    ) -> Result<Bytes, DownloadError> {
        let mut attempt = 0u32;
        loop {
            let mut req = Request::get(&seg.url)?;
            req.timeout = opts.timeout;
            for (k, v) in &opts.headers {
                req = req.with_header(k, v)?;
            }
            if let Some((off, len)) = seg.byte_range
                && len > 0
            {
                let end = off.saturating_add(len).saturating_sub(1);
                req = req.with_header("Range", &format!("bytes={off}-{end}"))?;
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
impl FileDownloader for DashDownloader {
    fn fd_name(&self) -> &str {
        "dashsegments"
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

        let mpd_bytes = self
            .fetch_segment(
                &DashSegment {
                    url: url.to_string(),
                    byte_range: None,
                },
                opts,
            )
            .await?;
        let mpd_xml = String::from_utf8_lossy(&mpd_bytes);
        let reps = parse_mpd(&mpd_xml, url)?;
        let best = reps
            .into_iter()
            .max_by_key(|r| r.bandwidth)
            .ok_or_else(|| {
                DownloadError::ManifestError("MPD manifest contains no representations".to_string())
            })?;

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

        if let Some(init) = &best.init_segment {
            let data = self.fetch_segment(init, opts).await?;
            limiter.consume(data.len() as u64).await;
            file.write_all(&data).await?;
            total_written = total_written.saturating_add(data.len() as u64);
        }

        let total_frags = best.segments.len();
        let concurrency = opts.max_concurrent_fragments.max(1);

        let mut stream = futures::stream::iter(best.segments.into_iter().enumerate())
            .map(|(idx, seg)| {
                let limiter = Arc::clone(&limiter);
                async move {
                    let data = self.fetch_segment(&seg, opts).await?;
                    limiter.consume(data.len() as u64).await;
                    Ok::<(usize, Bytes), DownloadError>((idx, data))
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
                    Some((idx + 1, total_frags)),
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
