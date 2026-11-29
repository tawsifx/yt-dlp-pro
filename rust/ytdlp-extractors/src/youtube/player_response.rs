//! `ytInitialPlayerResponse` JSON parser for YouTube.

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use url::form_urlencoded;

use crate::model::{Chapter, ExtractorError, Format, InfoDict, Subtitle, Thumbnail};

/// Extract the `ytInitialPlayerResponse` JSON object from a YouTube watch HTML page.
pub fn extract_initial_player_response_from_html(html: &str) -> Option<String> {
    let re = Regex::new(
        r"(?s)(?:var\s+ytInitialPlayerResponse\s*=|window\[['\x22]ytInitialPlayerResponse['\x22]\]\s*=)\s*(?P<json>\{)",
    )
    .ok()?;
    let m = re.captures(html)?.name("json")?;
    extract_balanced_json(&html[m.start()..])
}

fn extract_balanced_json(s: &str) -> Option<String> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    for (idx, ch) in s.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' && in_string {
            escaped = true;
            continue;
        }
        if ch == '"' {
            in_string = !in_string;
            continue;
        }
        if in_string {
            continue;
        }
        if ch == '{' {
            depth += 1;
        } else if ch == '}' {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(s[..=idx].to_owned());
            }
        }
    }
    None
}

/// Parse a `ytInitialPlayerResponse` JSON string into an [`InfoDict`].
pub fn parse_player_response(
    json_str: &str,
    video_id_hint: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root: Value = serde_json::from_str(json_str)
        .map_err(|e| ExtractorError::parse("ytInitialPlayerResponse", e.to_string()))?;

    // Check playabilityStatus
    if let Some(playability) = root.get("playabilityStatus").and_then(Value::as_object) {
        let status = playability
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("OK");
        if status != "OK" && status != "LIVE_STREAM_OFFLINE" {
            let reason = playability
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("Video unavailable");
            return Err(ExtractorError::extractor(
                format!("{status}: {reason}"),
                true,
            ));
        }
    }

    let video_details = root.get("videoDetails").and_then(Value::as_object);
    let id = video_details
        .and_then(|v| v.get("videoId"))
        .and_then(Value::as_str)
        .or(video_id_hint)
        .ok_or_else(|| ExtractorError::MissingField("videoDetails.videoId".to_owned()))?
        .to_owned();

    let title = video_details
        .and_then(|v| v.get("title"))
        .and_then(Value::as_str)
        .unwrap_or(&id)
        .to_owned();

    let description = video_details
        .and_then(|v| v.get("shortDescription"))
        .and_then(Value::as_str)
        .map(str::to_owned);

    let channel = video_details
        .and_then(|v| v.get("author"))
        .and_then(Value::as_str)
        .map(str::to_owned);

    let channel_id = video_details
        .and_then(|v| v.get("channelId"))
        .and_then(Value::as_str)
        .map(str::to_owned);

    let channel_url = channel_id
        .as_deref()
        .map(|cid| format!("https://www.youtube.com/channel/{cid}"));

    let duration = video_details
        .and_then(|v| v.get("lengthSeconds"))
        .and_then(json_to_f64);

    let view_count = video_details
        .and_then(|v| v.get("viewCount"))
        .and_then(json_to_u64);

    let is_live = video_details
        .and_then(|v| v.get("isLiveContent"))
        .and_then(Value::as_bool);

    let tags = video_details
        .and_then(|v| v.get("keywords"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let thumbnails = parse_thumbnails(video_details);

    let microformat = root
        .get("microformat")
        .and_then(|m| m.get("playerMicroformatRenderer"))
        .and_then(Value::as_object);

    let upload_date = microformat
        .and_then(|m| m.get("uploadDate").or_else(|| m.get("publishDate")))
        .and_then(Value::as_str)
        .and_then(normalize_upload_date);

    let categories = microformat
        .and_then(|m| m.get("category"))
        .and_then(Value::as_str)
        .map(|c| vec![c.to_owned()])
        .unwrap_or_default();

    let mut formats = Vec::new();
    if let Some(streaming_data) = root.get("streamingData").and_then(Value::as_object) {
        if let Some(muxed) = streaming_data.get("formats").and_then(Value::as_array) {
            for f in muxed {
                if let Some(parsed) = parse_streaming_format(f, false) {
                    formats.push(parsed);
                }
            }
        }
        if let Some(adaptive) = streaming_data
            .get("adaptiveFormats")
            .and_then(Value::as_array)
        {
            for f in adaptive {
                if let Some(parsed) = parse_streaming_format(f, true) {
                    formats.push(parsed);
                }
            }
        }
        if let Some(hls_url) = streaming_data.get("hlsManifestUrl").and_then(Value::as_str) {
            formats.push(Format {
                format_id: "hls".to_owned(),
                url: hls_url.to_owned(),
                ext: "mp4".to_owned(),
                protocol: Some("m3u8_native".to_owned()),
                format_note: Some("HLS manifest".to_owned()),
                ..Format::default()
            });
        }
        if let Some(dash_url) = streaming_data
            .get("dashManifestUrl")
            .and_then(Value::as_str)
        {
            formats.push(Format {
                format_id: "dash".to_owned(),
                url: dash_url.to_owned(),
                ext: "mpd".to_owned(),
                protocol: Some("http_dash_segments".to_owned()),
                format_note: Some("DASH manifest".to_owned()),
                ..Format::default()
            });
        }
    }

    let (subtitles, automatic_captions) = parse_captions(&root);
    let chapters = parse_chapters(&root, duration);

    Ok(InfoDict {
        id: id.clone(),
        title,
        webpage_url: Some(format!("https://www.youtube.com/watch?v={id}")),
        extractor: Some("youtube".to_owned()),
        extractor_key: Some("Youtube".to_owned()),
        description,
        uploader: channel.clone(),
        channel,
        channel_id,
        channel_url,
        duration,
        view_count,
        upload_date,
        is_live,
        live_status: Some(if is_live == Some(true) {
            "is_live".to_owned()
        } else {
            "not_live".to_owned()
        }),
        formats,
        subtitles,
        automatic_captions,
        chapters,
        thumbnails,
        tags,
        categories,
        ..InfoDict::default()
    })
}

fn parse_thumbnails(video_details: Option<&serde_json::Map<String, Value>>) -> Vec<Thumbnail> {
    let Some(arr) = video_details
        .and_then(|v| v.get("thumbnail"))
        .and_then(|t| t.get("thumbnails"))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };

    arr.iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            let obj = item.as_object()?;
            let url = obj.get("url").and_then(Value::as_str)?.to_owned();
            let width = obj.get("width").and_then(json_to_u64).map(|v| v as u32);
            let height = obj.get("height").and_then(json_to_u64).map(|v| v as u32);
            let resolution = match (width, height) {
                (Some(w), Some(h)) => Some(format!("{w}x{h}")),
                _ => None,
            };
            Some(Thumbnail {
                url,
                id: Some(idx.to_string()),
                width,
                height,
                preference: None,
                resolution,
            })
        })
        .collect()
}

fn parse_streaming_format(val: &Value, is_adaptive: bool) -> Option<Format> {
    let obj = val.as_object()?;
    let itag = obj.get("itag").and_then(|v| {
        v.as_u64()
            .map(|n| n.to_string())
            .or_else(|| v.as_str().map(str::to_owned))
    })?;

    let direct_url = obj.get("url").and_then(Value::as_str).map(str::to_owned);
    let (cipher_url, cipher_s, cipher_sp) = obj
        .get("signatureCipher")
        .or_else(|| obj.get("cipher"))
        .and_then(Value::as_str)
        .and_then(parse_signature_cipher)
        .map(|(u, s, sp)| (Some(u), s, sp))
        .unwrap_or((None, None, None));

    let url = direct_url.or(cipher_url).unwrap_or_default();
    if url.is_empty() {
        return None;
    }

    let mime_raw = obj.get("mimeType").and_then(Value::as_str).unwrap_or("");
    let (ext, vcodec, acodec) = parse_mime_type(mime_raw);

    let is_drc = obj.get("isDrc").and_then(Value::as_bool).unwrap_or(false);
    let format_id = if is_drc { format!("{itag}-drc") } else { itag };

    let width = obj.get("width").and_then(json_to_u64).map(|v| v as u32);
    let height = obj.get("height").and_then(json_to_u64).map(|v| v as u32);
    let fps = obj.get("fps").and_then(json_to_f64).filter(|&f| f > 1.0);
    let tbr = obj
        .get("averageBitrate")
        .or_else(|| obj.get("bitrate"))
        .and_then(json_to_f64)
        .map(|b| b / 1000.0);
    let asr = obj
        .get("audioSampleRate")
        .and_then(json_to_u64)
        .map(|v| v as u32);
    let audio_channels = obj
        .get("audioChannels")
        .and_then(json_to_u64)
        .map(|v| v as u32);
    let filesize = obj.get("contentLength").and_then(json_to_u64);
    let has_drm = obj
        .get("drmFamilies")
        .and_then(Value::as_array)
        .is_some_and(|a| !a.is_empty());

    let quality_label = obj
        .get("qualityLabel")
        .and_then(Value::as_str)
        .map(str::to_owned);

    let audio_track = obj.get("audioTrack").and_then(Value::as_object);
    let language = audio_track
        .and_then(|at| at.get("id"))
        .and_then(Value::as_str)
        .and_then(|id| id.split('.').next())
        .map(str::to_owned);
    let language_preference = audio_track
        .and_then(|at| at.get("audioIsDefault"))
        .and_then(Value::as_bool)
        .map(|is_def| if is_def { 10 } else { -1 });

    let container = if is_adaptive {
        Some(format!("{ext}_dash"))
    } else {
        None
    };

    Some(Format {
        format_id,
        url,
        ext,
        format_note: quality_label,
        vcodec,
        acodec,
        width,
        height,
        fps,
        tbr,
        asr,
        audio_channels,
        filesize,
        protocol: Some("https".to_owned()),
        language,
        language_preference,
        has_drm,
        container,
        cipher_s,
        cipher_sp,
        ..Format::default()
    })
}

fn parse_signature_cipher(cipher: &str) -> Option<(String, Option<String>, Option<String>)> {
    let mut url: Option<String> = None;
    let mut s: Option<String> = None;
    let mut sp: Option<String> = None;

    for (k, v) in form_urlencoded::parse(cipher.as_bytes()) {
        match k.as_ref() {
            "url" => url = Some(v.into_owned()),
            "s" => s = Some(v.into_owned()),
            "sp" => sp = Some(v.into_owned()),
            _ => {}
        }
    }

    let url = url?;
    if s.is_some() && sp.is_none() {
        sp = Some("sig".to_owned());
    }
    Some((url, s, sp))
}

/// Extract the YouTube player JavaScript URL (`/s/player/.../base.js`) from watch page HTML.
pub fn extract_player_js_url(html: &str) -> Option<String> {
    let patterns = [
        r#""jsUrl"\s*:\s*"([^"]+)""#,
        r#""PLAYER_JS_URL"\s*:\s*"([^"]+)""#,
        r#"<script[^>]+src=["']([^"']*?/s/player/[^"']+?\.js)["']"#,
    ];

    for pat in patterns {
        if let Ok(re) = Regex::new(pat)
            && let Some(caps) = re.captures(html)
        {
            let raw = caps[1].replace(r"\/", "/");
            if raw.starts_with("http://") || raw.starts_with("https://") {
                return Some(raw);
            }
            if raw.starts_with("//") {
                return Some(format!("https:{raw}"));
            }
            if raw.starts_with('/') {
                return Some(format!("https://www.youtube.com{raw}"));
            }
            return Some(raw);
        }
    }
    None
}

/// Extract `visitorData` / `VISITOR_DATA` from YouTube HTML or player response JSON.
pub fn extract_visitor_data(html_or_json: &str) -> Option<String> {
    let patterns = [
        r#""VISITOR_DATA"\s*:\s*"([^"]+)""#,
        r#""visitorData"\s*:\s*"([^"]+)""#,
    ];
    for pat in patterns {
        if let Ok(re) = Regex::new(pat)
            && let Some(caps) = re.captures(html_or_json)
        {
            return Some(caps[1].to_owned());
        }
    }
    None
}

/// Extract 5-digit `signatureTimestamp` (`"STS": 20xxx`) from watch-page HTML `ytcfg`.
pub fn extract_sts_from_html(html: &str) -> Option<u64> {
    let re = Regex::new(r#""STS"\s*:\s*([0-9]{5,})"#).ok()?;
    let caps = re.captures(html)?;
    let digits = &caps[1];
    // Match upstream yt-dlp `_extract_signature_timestamp`: take first 5 digits of `ytcfg.STS`.
    digits.get(..5)?.parse().ok()
}

/// Extract 5-digit `signatureTimestamp` / `sts` from player JS (`base.js`).
pub fn extract_sts_from_player_js(player_js: &str) -> Option<u64> {
    let re = Regex::new(r"(?:signatureTimestamp|sts)\s*:\s*([0-9]{5})").ok()?;
    let caps = re.captures(player_js)?;
    caps[1].parse().ok()
}

/// Extract the `n` throttling challenge query parameter from a playback URL, if present.
pub fn extract_n_param(raw_url: &str) -> Option<String> {
    let parsed = url::Url::parse(raw_url).ok()?;
    parsed
        .query_pairs()
        .find(|(k, _)| k == "n")
        .map(|(_, v)| v.into_owned())
}

fn set_query_param(raw_url: &str, key: &str, val: &str) -> String {
    let Ok(mut parsed) = url::Url::parse(raw_url) else {
        return raw_url.to_owned();
    };
    let mut pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| k.as_ref() != key)
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    pairs.push((key.to_owned(), val.to_owned()));
    {
        let mut qp = parsed.query_pairs_mut();
        qp.clear();
        for (k, v) in &pairs {
            qp.append_pair(k, v);
        }
    }
    parsed.into()
}

/// Replace the `n` query parameter in a YouTube playback URL with the solved value.
pub fn replace_n_param(raw_url: &str, new_n: &str) -> String {
    set_query_param(raw_url, "n", new_n)
}

/// Apply a decrypted signature parameter (`sp`, defaulting to `"sig"`) to a playback URL.
pub fn apply_signature(raw_url: &str, sp: Option<&str>, sig: &str) -> String {
    let param_name = sp.map(str::trim).filter(|s| !s.is_empty()).unwrap_or("sig");
    set_query_param(raw_url, param_name, sig)
}

/// Append or replace the `pot` Proof-of-Origin query parameter on a YouTube playback URL.
pub fn append_pot_param(raw_url: &str, pot: &str) -> String {
    set_query_param(raw_url, "pot", pot)
}

fn parse_mime_type(mime: &str) -> (String, Option<String>, Option<String>) {
    let re = Regex::new(r#"^([^/]+)/([^;]+)(?:;\s*codecs="([^"]+)")?"#).ok();
    let Some(caps) = re.and_then(|r| r.captures(mime)) else {
        return ("mp4".to_owned(), None, None);
    };
    let media_type = &caps[1];
    let subtype = &caps[2];
    let ext = match subtype {
        "mp4" => {
            if media_type == "audio" {
                "m4a".to_owned()
            } else {
                "mp4".to_owned()
            }
        }
        "webm" => "webm".to_owned(),
        "3gpp" => "3gp".to_owned(),
        other => other.to_owned(),
    };

    let codecs_str = caps.get(3).map(|m| m.as_str()).unwrap_or("");
    let codecs: Vec<&str> = codecs_str
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    match (media_type, codecs.as_slice()) {
        ("audio", [ac]) => (ext, Some("none".to_owned()), Some((*ac).to_owned())),
        ("audio", []) => (ext, Some("none".to_owned()), None),
        ("video", [vc]) => (ext, Some((*vc).to_owned()), Some("none".to_owned())),
        ("video", [vc, ac, ..]) => (ext, Some((*vc).to_owned()), Some((*ac).to_owned())),
        _ => (ext, None, None),
    }
}

fn parse_captions(
    root: &Value,
) -> (
    IndexMap<String, Vec<Subtitle>>,
    IndexMap<String, Vec<Subtitle>>,
) {
    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    let mut automatic_captions: IndexMap<String, Vec<Subtitle>> = IndexMap::new();

    let Some(tracks) = root
        .get("captions")
        .and_then(|c| c.get("playerCaptionsTracklistRenderer"))
        .and_then(|r| r.get("captionTracks"))
        .and_then(Value::as_array)
    else {
        return (subtitles, automatic_captions);
    };

    for track in tracks {
        let Some(obj) = track.as_object() else {
            continue;
        };
        let Some(base_url) = obj.get("baseUrl").and_then(Value::as_str) else {
            continue;
        };
        let lang = obj
            .get("languageCode")
            .and_then(Value::as_str)
            .unwrap_or("und")
            .to_owned();
        let name = obj
            .get("name")
            .and_then(|n| {
                n.get("simpleText").and_then(Value::as_str).or_else(|| {
                    n.get("runs")
                        .and_then(Value::as_array)
                        .and_then(|r| r.first())
                        .and_then(|r| r.get("text"))
                        .and_then(Value::as_str)
                })
            })
            .map(str::to_owned);

        let is_asr = obj.get("kind").and_then(Value::as_str) == Some("asr");
        let target = if is_asr {
            &mut automatic_captions
        } else {
            &mut subtitles
        };

        let entries = target.entry(lang).or_default();
        for ext in ["vtt", "srt", "ttml", "srv3", "json3"] {
            let sep = if base_url.contains('?') { '&' } else { '?' };
            entries.push(Subtitle {
                url: Some(format!("{base_url}{sep}fmt={ext}")),
                ext: ext.to_owned(),
                name: name.clone(),
                data: None,
                protocol: None,
            });
        }
    }

    (subtitles, automatic_captions)
}

fn parse_chapters(root: &Value, total_duration: Option<f64>) -> Vec<Chapter> {
    let markers_map = root
        .get("playerOverlays")
        .and_then(|p| p.get("playerOverlayRenderer"))
        .and_then(|p| p.get("decoratedPlayerBarRenderer"))
        .and_then(|p| p.get("decoratedPlayerBarRenderer"))
        .and_then(|p| p.get("playerBar"))
        .and_then(|p| p.get("multiMarkersPlayerBarRenderer"))
        .and_then(|p| p.get("markersMap"))
        .and_then(Value::as_array);

    let Some(maps) = markers_map else {
        return Vec::new();
    };

    for entry in maps {
        let key = entry.get("key").and_then(Value::as_str).unwrap_or("");
        if key != "DESCRIPTION_CHAPTERS" && key != "AUTO_CHAPTERS" {
            continue;
        }
        let Some(chapters_arr) = entry
            .get("value")
            .and_then(|v| v.get("chapters"))
            .and_then(Value::as_array)
        else {
            continue;
        };

        let mut raw_chapters: Vec<(f64, Option<String>)> = Vec::new();
        for ch in chapters_arr {
            let Some(r) = ch.get("chapterRenderer").and_then(Value::as_object) else {
                continue;
            };
            let start_ms = r
                .get("timeRangeStartMillis")
                .and_then(json_to_f64)
                .unwrap_or(0.0);
            let title = r
                .get("title")
                .and_then(|t| t.get("simpleText"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            raw_chapters.push((start_ms / 1000.0, title));
        }

        if raw_chapters.is_empty() {
            continue;
        }

        let mut out = Vec::with_capacity(raw_chapters.len());
        for i in 0..raw_chapters.len() {
            let (start_time, ref title) = raw_chapters[i];
            let end_time = raw_chapters
                .get(i + 1)
                .map(|(next_start, _)| *next_start)
                .or(total_duration)
                .unwrap_or(start_time);
            out.push(Chapter {
                start_time,
                end_time,
                title: title.clone(),
            });
        }
        return out;
    }

    Vec::new()
}

fn normalize_upload_date(raw: &str) -> Option<String> {
    let date_part = raw.split('T').next().unwrap_or(raw).trim();
    let digits: String = date_part.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() >= 8 {
        Some(digits[..8].to_owned())
    } else {
        None
    }
}

fn json_to_u64(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

fn json_to_f64(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}
