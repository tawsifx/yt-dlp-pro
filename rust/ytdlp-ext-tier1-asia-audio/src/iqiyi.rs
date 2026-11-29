//! iQIYI extractors (`IqiyiIE`, `IqIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    clean_html, dig, dig_f64, dig_id, dig_str, dig_url, parse_json_value, require_json_from_ctx,
};

static IQIYI_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:(?:[^.]+\.)?iqiyi\.com|www\.pps\.tv)/.+\.html")
        .expect("valid IqiyiIE regex")
});

static IQ_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:www\.)?iq\.com/play/(?:[\w%-]*-)?(?P<id>\w+)")
        .expect("valid IqIE regex")
});

/// iQIYI (`iqiyi.com`) extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct IqiyiIE;

/// International iQIYI (`iq.com`) extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct IqIE;

impl IqiyiIE {
    pub fn suitable_url(url: &str) -> bool {
        IQIYI_RE.is_match(url)
    }
}

impl IqIE {
    pub fn extract_id(url: &str) -> Option<String> {
        IQ_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

fn iqiyi_format_quality(vd: &str) -> f64 {
    match vd {
        "96" => 1.0,
        "1" => 2.0,
        "2" => 3.0,
        "21" => 4.0,
        "4" | "17" => 5.0,
        "5" => 6.0,
        "18" => 7.0,
        _ => -1.0,
    }
}

/// Parse an iQIYI `tmts` JSON response into an `InfoDict`.
pub fn parse_iqiyi_tmts(
    raw_json: &str,
    fallback_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let trimmed = raw_json
        .trim()
        .strip_prefix("var tvInfoJs=")
        .unwrap_or(raw_json);
    let root = parse_json_value(trimmed, "Iqiyi tmts")?;

    let code = dig_str(&root, &["code"]).unwrap_or("");
    if !code.is_empty() && code != "A00000" {
        return Err(ExtractorError::extractor(
            format!("Unable to load iQIYI data. Error code: {code}"),
            true,
        ));
    }

    let data = dig(&root, &["data"]).unwrap_or(&root);
    let video_id = dig_id(data, &["vid"]).unwrap_or_else(|| fallback_id.to_owned());
    let title = dig_str(data, &["vn"])
        .or_else(|| dig_str(data, &["title"]))
        .and_then(clean_html)
        .unwrap_or_else(|| video_id.clone());

    let mut formats = Vec::new();
    if let Some(vidl) = dig(data, &["vidl"]).and_then(Value::as_array) {
        for stream in vidl {
            if let Some(m3u8_url) =
                dig_url(stream, &["m3utx"]).or_else(|| dig_url(stream, &["m3u"]))
            {
                let vd = dig_id(stream, &["vd"]).unwrap_or_else(|| "0".to_owned());
                formats.push(Format {
                    format_id: vd.clone(),
                    url: m3u8_url,
                    ext: "mp4".to_owned(),
                    quality: Some(iqiyi_format_quality(&vd)),
                    protocol: Some("m3u8_native".to_owned()),
                    ..Format::default()
                });
            }
        }
    }

    Ok(InfoDict {
        id: video_id,
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("Iqiyi".to_owned()),
        extractor_key: Some("Iqiyi".to_owned()),
        duration: dig_f64(data, &["duration"]),
        ext: Some("mp4".to_owned()),
        formats,
        ..InfoDict::default()
    })
}

/// Parse an international `iq.com` DASH/play JSON payload into an `InfoDict`.
pub fn parse_iq_play(
    raw_json: &str,
    fallback_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Iq play")?;
    let data = dig(&root, &["data"]).unwrap_or(&root);
    let title = dig_str(data, &["name"])
        .or_else(|| dig_str(data, &["title"]))
        .and_then(clean_html)
        .unwrap_or_else(|| fallback_id.to_owned());

    let mut formats = Vec::new();
    if let Some(videos) = dig(data, &["program", "video"]).and_then(Value::as_array) {
        for v in videos {
            if let Some(m3u8) = dig_url(v, &["m3u8"]) {
                let bid = dig_id(v, &["bid"]).unwrap_or_else(|| "0".to_owned());
                formats.push(Format {
                    format_id: bid,
                    url: m3u8,
                    ext: "mp4".to_owned(),
                    protocol: Some("m3u8_native".to_owned()),
                    ..Format::default()
                });
            }
        }
    }

    Ok(InfoDict {
        id: fallback_id.to_owned(),
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("Iq".to_owned()),
        extractor_key: Some("Iq".to_owned()),
        description: dig_str(data, &["description"]).and_then(clean_html),
        duration: dig_f64(data, &["duration"]),
        ext: Some("mp4".to_owned()),
        formats,
        ..InfoDict::default()
    })
}

impl InfoExtractor for IqiyiIE {
    fn ie_key(&self) -> &'static str {
        "Iqiyi"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::suitable_url(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        if !Self::suitable_url(url) {
            return Err(ExtractorError::UnsupportedUrl(url.to_owned()));
        }
        let raw = require_json_from_ctx(ctx, "IqiyiIE")?;
        parse_iqiyi_tmts(raw, url, Some(url))
    }
}

impl InfoExtractor for IqIE {
    fn ie_key(&self) -> &'static str {
        "Iq"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "IqIE")?;
        parse_iq_play(raw, &id, Some(url))
    }
}
