//! Kaltura extractor (`KalturaIE`).
//!
//! Mirrors `yt_dlp/extractor/kaltura.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::helpers::{
    clean_html, finalize_info, json_f64, json_i64, json_str, json_u32, json_u64,
    parse_context_json, parse_query_params, url_or_none,
};

static KALTURA_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:kaltura:(?P<partner_id>\w+):(?P<id>\w+)(?::(?P<player_type>\w+))?|https?://(?:(?:www|cdnapi(?:sec)?)\.)?kaltura\.com(?::\d+)?/(?:index\.php/(?:kwidget|extwidget/preview)|html5/html5lib/[^/]+/mwEmbedFrame\.php)(?:/(?P<path>[^?]+))?(?:\?(?P<query>.*))?)$",
    )
    .expect("valid KalturaIE regex")
});

static KALTURA_EMBED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?:https?:)?//(?:(?:www|cdnapi(?:sec)?)\.)?kaltura\.com(?::\d+)?/(?:index\.php/(?:kwidget|extwidget/preview)|html5/html5lib/[^/]+/mwEmbedFrame\.php)[^"'<\s]+"#,
    )
    .expect("valid Kaltura embed regex")
});

/// Map Kaltura caption type enum integer to file extension.
pub fn caption_type_ext(code: i64) -> &'static str {
    match code {
        1 => "srt",
        2 => "ttml",
        3 => "vtt",
        _ => "ttml",
    }
}

/// Build Kaltura widget ID (`_<partner_id>`).
pub fn build_kaltura_widget_id(partner_id: &str) -> String {
    format!("_{partner_id}")
}

/// Extract Kaltura embed URLs from an HTML webpage.
pub fn extract_kaltura_embed_urls(webpage: &str) -> Vec<String> {
    let mut out = Vec::new();
    for m in KALTURA_EMBED_RE.find_iter(webpage) {
        let u = m.as_str().to_owned();
        if !out.contains(&u) {
            out.push(u);
        }
    }
    out
}

/// Parse Kaltura multirequest or `kalturaIframePackageData` JSON into an [`InfoDict`].
///
/// Accepts either:
/// - `[ks, entry_info, context_data_or_flavors, captions]` (4-element multirequest array)
/// - `{"meta": ..., "contextData": {"flavorAssets": ...}}` (`entryResult` object)
pub fn parse_kaltura_video(
    json_data: &Value,
    entry_id_hint: Option<&str>,
    ks: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let (info_obj, flavor_assets, captions_obj) = if let Some(arr) = json_data.as_array() {
        let info = arr
            .get(1)
            .ok_or_else(|| ExtractorError::MissingField("kaltura[1] entry info".to_owned()))?;
        let ctx_or_flavors = arr.get(2);
        let flavors = ctx_or_flavors
            .and_then(|v| v.get("flavorAssets").or_else(|| v.as_array().map(|_| v)))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let captions = arr.get(3);
        (info, flavors, captions)
    } else if let Some(entry_res) = json_data.get("entryResult") {
        let info = entry_res
            .get("meta")
            .ok_or_else(|| ExtractorError::MissingField("entryResult.meta".to_owned()))?;
        let flavors = entry_res
            .get("contextData")
            .and_then(|c| c.get("flavorAssets"))
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        (info, flavors, None)
    } else {
        let info = json_data.get("meta").unwrap_or(json_data);
        let flavors = json_data
            .get("flavorAssets")
            .or_else(|| {
                json_data
                    .get("contextData")
                    .and_then(|c| c.get("flavorAssets"))
            })
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let captions = json_data.get("captions");
        (info, flavors, captions)
    };

    let entry_id = entry_id_hint
        .map(str::to_owned)
        .or_else(|| info_obj.get("id").and_then(json_str))
        .ok_or_else(|| ExtractorError::MissingField("id".to_owned()))?;

    let mut data_url = info_obj
        .get("dataUrl")
        .and_then(json_str)
        .unwrap_or_default();
    if let Some(pos) = data_url.find("/flvclipper/") {
        data_url.replace_range(pos.., "/serveFlavor");
    }

    let sign_url = |unsigned: &str| -> String {
        if let Some(k) = ks {
            format!("{unsigned}/ks/{k}")
        } else {
            unsigned.to_owned()
        }
    };

    let mut formats = Vec::new();
    for f in &flavor_assets {
        if f.get("status").and_then(json_i64) != Some(2) {
            continue;
        }
        let raw_ext = f.get("fileExt").and_then(json_str);
        if raw_ext.as_deref() == Some("chun") || raw_ext.as_deref() == Some("wvm") {
            continue;
        }
        let container = f.get("containerFormat").and_then(json_str);
        let ext = raw_ext.unwrap_or_else(|| {
            if container.as_deref() == Some("qt") {
                "mov".to_owned()
            } else {
                "mp4".to_owned()
            }
        });
        let Some(flavor_id) = f.get("id").and_then(json_str) else {
            continue;
        };
        let bitrate = f.get("bitrate").and_then(json_f64);
        let format_id = match bitrate {
            Some(b) => format!("{ext}-{}", b as u64),
            None => ext.clone(),
        };
        let video_url = if !data_url.is_empty() {
            sign_url(&format!("{data_url}/flavorId/{flavor_id}"))
        } else {
            continue;
        };
        let vcodec = if f.get("videoCodecId").is_none()
            && f.get("frameRate").and_then(json_i64) == Some(0)
        {
            Some("none".to_owned())
        } else {
            f.get("videoCodecId").and_then(json_str)
        };
        formats.push(Format {
            format_id,
            url: video_url,
            ext,
            tbr: bitrate,
            fps: f.get("frameRate").and_then(json_f64),
            filesize_approx: f.get("size").and_then(json_u64).map(|kb| kb * 1024),
            container,
            vcodec,
            width: f.get("width").and_then(json_u32),
            height: f.get("height").and_then(json_u32),
            ..Format::default()
        });
    }

    if data_url.contains("/playManifest/") {
        let m3u8_url = sign_url(&data_url.replace("format/url", "format/applehttp"));
        formats.push(Format {
            format_id: "hls".to_owned(),
            url: m3u8_url,
            ext: "mp4".to_owned(),
            protocol: Some("m3u8_native".to_owned()),
            ..Format::default()
        });
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(objects) = captions_obj
        .and_then(|c| c.get("objects"))
        .and_then(|v| v.as_array())
    {
        for cap in objects {
            if cap.get("status").and_then(json_i64) != Some(2) {
                continue;
            }
            let Some(cap_id) = cap.get("id").and_then(json_str) else {
                continue;
            };
            let lang = cap
                .get("languageCode")
                .and_then(json_str)
                .or_else(|| cap.get("language").and_then(json_str))
                .unwrap_or_else(|| "en".to_owned());
            let ext = cap.get("fileExt").and_then(json_str).unwrap_or_else(|| {
                cap.get("format")
                    .and_then(json_i64)
                    .map(caption_type_ext)
                    .unwrap_or("ttml")
                    .to_owned()
            });
            subtitles.entry(lang).or_default().push(Subtitle {
                url: Some(format!(
                    "http://cdnapi.kaltura.com/api_v3/service/caption_captionasset/action/serve/captionAssetId/{cap_id}"
                )),
                ext,
                ..Subtitle::default()
            });
        }
    }

    let title = info_obj
        .get("name")
        .and_then(json_str)
        .unwrap_or_else(|| entry_id.clone());
    let description = info_obj
        .get("description")
        .and_then(json_str)
        .map(|s| clean_html(&s));
    let mut thumbnails = Vec::new();
    if let Some(t) = info_obj
        .get("thumbnailUrl")
        .and_then(json_str)
        .and_then(|s| url_or_none(Some(&s)))
    {
        thumbnails.push(Thumbnail {
            url: t,
            ..Thumbnail::default()
        });
    }
    let uploader_id = info_obj
        .get("userId")
        .and_then(json_str)
        .filter(|s| s != "None");

    Ok(InfoDict {
        id: entry_id,
        title,
        description,
        uploader_id,
        duration: info_obj.get("duration").and_then(json_f64),
        timestamp: info_obj.get("createdAt").and_then(json_i64),
        view_count: info_obj.get("plays").and_then(json_u64),
        formats,
        subtitles,
        thumbnails,
        ..InfoDict::default()
    })
}

/// Extractor for `kaltura:<partner>:<id>` and `kaltura.com` player URLs (`KalturaIE`).
#[derive(Debug, Default, Clone, Copy)]
pub struct KalturaIe;

impl KalturaIe {
    pub fn new() -> Self {
        Self
    }

    /// Match a Kaltura URL and return `(partner_id, entry_id, ks)`.
    pub fn match_url(url: &str) -> Option<(String, String, Option<String>)> {
        let caps = KALTURA_URL_RE.captures(url)?;
        if let (Some(p), Some(id)) = (caps.name("partner_id"), caps.name("id")) {
            return Some((p.as_str().to_owned(), id.as_str().to_owned(), None));
        }

        let path = caps.name("path").map(|m| m.as_str()).unwrap_or("");
        let query = caps.name("query").map(|m| m.as_str()).unwrap_or("");
        if path.is_empty() && query.is_empty() {
            return None;
        }

        let mut params = if !query.is_empty() {
            parse_query_params(&format!("?{query}"))
        } else {
            IndexMap::new()
        };
        if !path.is_empty() {
            let parts: Vec<&str> = path.split('/').collect();
            for pair in parts.as_chunks::<2>().0 {
                params.insert(pair[0].to_owned(), pair[1].to_owned());
            }
        }

        let partner_id = params
            .get("wid")
            .map(|w| w.strip_prefix('_').unwrap_or(w).to_owned())
            .or_else(|| params.get("p").cloned())
            .or_else(|| params.get("partner_id").cloned())?;

        let entry_id = params
            .get("entry_id")
            .cloned()
            .or_else(|| params.get("flashvars[referenceId]").cloned())?;
        let ks = params.get("flashvars[ks]").cloned();
        Some((partner_id, entry_id, ks))
    }
}

impl InfoExtractor for KalturaIe {
    fn ie_key(&self) -> &'static str {
        "Kaltura"
    }

    fn suitable(&self, url: &str) -> bool {
        KALTURA_URL_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (_partner_id, entry_id, ks) =
            Self::match_url(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_data = parse_context_json(ctx, "Kaltura API")?;
        let info = parse_kaltura_video(&json_data, Some(&entry_id), ks.as_deref())?;
        Ok(finalize_info(info, self.ie_key(), url))
    }
}
