//! Odnoklassniki (OK.ru) extractor (`OdnoklassnikiIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    dig, dig_f64, dig_id, dig_str, dig_u64, dig_url, make_subtitle, parse_json_value,
    require_json_from_ctx, simple_thumbnail,
};

static OK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.)?(?:odnoklassniki|ok)\.ru/(?:video(?:embed)?/|web-api/video/moviePlayer/|live/|dk\?.*?st\.mvId=)(?P<id>[\d-]+)",
    )
    .expect("valid OdnoklassnikiIE regex")
});

/// Odnoklassniki (ok.ru) video extractor (`odnoklassniki`).
#[derive(Debug, Default, Clone, Copy)]
pub struct OdnoklassnikiIE;

impl OdnoklassnikiIE {
    pub fn extract_id(url: &str) -> Option<String> {
        OK_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

/// Parse Odnoklassniki `flashvars.metadata` JSON into an `InfoDict`.
pub fn parse_odnoklassniki(
    raw_json: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "Odnoklassniki metadata JSON")?;
    let metadata = dig(&root, &["flashvars", "metadata"]).unwrap_or(&root);

    let movie = dig(metadata, &["movie"])
        .ok_or_else(|| ExtractorError::MissingField("movie".to_owned()))?;
    let title = dig_str(movie, &["title"])
        .map(str::to_owned)
        .ok_or_else(|| ExtractorError::MissingField("movie.title".to_owned()))?;

    let duration = dig_f64(movie, &["duration"]);
    let uploader = dig_str(metadata, &["author", "name"]).map(str::to_owned);
    let uploader_id = dig_id(metadata, &["author", "id"]);
    let like_count = dig_u64(metadata, &["likeCount"]);

    let mut thumbnails = Vec::new();
    if let Some(t_url) = dig_url(movie, &["poster"]) {
        thumbnails.push(simple_thumbnail(t_url));
    }

    let mut formats = Vec::new();
    if let Some(videos) = dig(metadata, &["videos"]).and_then(Value::as_array) {
        for f in videos {
            if let Some(f_url) = dig_url(f, &["url"]) {
                let format_id = dig_str(f, &["name"]).unwrap_or("mp4").to_owned();
                let height = match format_id.as_str() {
                    "mobile" => Some(144),
                    "lowest" => Some(240),
                    "low" => Some(360),
                    "medium" => Some(480),
                    "high" => Some(720),
                    "full" => Some(1080),
                    _ => None,
                };
                formats.push(Format {
                    format_id,
                    url: f_url,
                    ext: "mp4".to_owned(),
                    height,
                    ..Format::default()
                });
            }
        }
    }

    for key in ["hlsManifestUrl", "ondemandHls", "hlsMasterPlaylistUrl"] {
        if let Some(hls_url) = dig_url(metadata, &[key]) {
            formats.push(Format {
                format_id: "hls".to_owned(),
                url: hls_url,
                ext: "mp4".to_owned(),
                protocol: Some("m3u8_native".to_owned()),
                ..Format::default()
            });
        }
    }

    for (mpd_id, mpd_key) in [("dash", "ondemandDash"), ("webm", "metadataWebmUrl")] {
        if let Some(mpd_url) = dig_url(metadata, &[mpd_key]) {
            formats.push(Format {
                format_id: mpd_id.to_owned(),
                url: mpd_url,
                ext: if mpd_id == "webm" { "webm" } else { "mp4" }.to_owned(),
                protocol: Some("mpd".to_owned()),
                ..Format::default()
            });
        }
    }

    if let Some(rtmp_url) = dig_url(metadata, &["rtmpUrl"]) {
        formats.push(Format {
            format_id: "rtmp".to_owned(),
            url: rtmp_url,
            ext: "flv".to_owned(),
            protocol: Some("rtmp".to_owned()),
            ..Format::default()
        });
    }

    let mut info = InfoDict {
        id: video_id.to_owned(),
        title,
        webpage_url: Some(
            url.map(str::to_owned)
                .unwrap_or_else(|| format!("https://ok.ru/video/{video_id}")),
        ),
        extractor: Some("odnoklassniki".to_owned()),
        extractor_key: Some("Odnoklassniki".to_owned()),
        duration,
        uploader,
        uploader_id,
        like_count,
        ext: Some("mp4".to_owned()),
        formats,
        thumbnails,
        ..InfoDict::default()
    };

    if let Some(subs) = dig(movie, &["subtitleTracks"]).and_then(Value::as_array) {
        for sub in subs {
            if let Some(sub_url) = dig_url(sub, &["url"]) {
                let lang = dig_str(sub, &["language"]).unwrap_or("en").to_owned();
                info.subtitles
                    .entry(lang)
                    .or_default()
                    .push(make_subtitle(sub_url, "vtt", None));
            }
        }
    }

    Ok(info)
}

impl InfoExtractor for OdnoklassnikiIE {
    fn ie_key(&self) -> &'static str {
        "odnoklassniki"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "OdnoklassnikiIE")?;
        parse_odnoklassniki(raw, &video_id, Some(url))
    }
}
