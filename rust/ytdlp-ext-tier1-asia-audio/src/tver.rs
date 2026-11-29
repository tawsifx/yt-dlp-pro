//! TVer extractor (`TVerIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Thumbnail,
};

use crate::common::{
    build_playlist_info, clean_html, dig, dig_f64, dig_i64, dig_id, dig_str, dig_u64, dig_url,
    parse_json_value, require_json_from_ctx, set_unix_timestamp,
};

static TVER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.)?tver\.jp/(?:(?P<type>lp|corner|series|episodes?|feature)/)+(?P<id>[a-zA-Z0-9]+)",
    )
    .expect("valid TVerIE regex")
});

/// TVer episode and series extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct TVerIE;

impl TVerIE {
    pub fn extract_type_and_id(url: &str) -> Option<(String, String)> {
        let caps = TVER_RE.captures(url)?;
        let kind = caps.name("type")?.as_str().to_owned();
        let id = caps.name("id")?.as_str().to_owned();
        Some((kind, id))
    }

    pub fn extract_id(url: &str) -> Option<String> {
        Self::extract_type_and_id(url).map(|(_, id)| id)
    }
}

/// Parse a TVer episode JSON (`statics.tver.jp/content/episode/{id}.json` or combined `{ episode_content, video_info, streaks }` payload) into an `InfoDict`.
pub fn parse_tver_episode(
    raw_json: &str,
    video_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "TVer episode")?;
    let video_info = dig(&root, &["video_info"]).unwrap_or(&root);
    let episode_content = dig(&root, &["episode_content"])
        .or_else(|| dig(&root, &["result", "episode", "content"]))
        .unwrap_or(video_info);

    let series = dig_str(episode_content, &["seriesTitle"]).map(str::to_owned);
    let episode = dig_str(episode_content, &["title"]).and_then(clean_html);
    let title = match (&series, &episode) {
        (Some(s), Some(e)) => format!("{s} {e}"),
        (None, Some(e)) => e.clone(),
        _ => dig_str(video_info, &["title"])
            .and_then(clean_html)
            .unwrap_or_else(|| video_id.to_owned()),
    };

    let version = dig_id(episode_content, &["version"]).unwrap_or_else(|| "5".to_owned());
    let thumbnails = [
        ("small", 480, 270),
        ("medium", 640, 360),
        ("large", 960, 540),
        ("xlarge", 1280, 720),
    ]
    .into_iter()
    .map(|(quality, width, height)| Thumbnail {
        id: Some(quality.to_owned()),
        url: format!(
            "https://statics.tver.jp/images/content/thumbnail/episode/{quality}/{video_id}.jpg?v={version}"
        ),
        width: Some(width),
        height: Some(height),
        ..Thumbnail::default()
    })
    .collect();

    let mut formats = Vec::new();
    if let Some(sources) = dig(&root, &["streaks", "sources"])
        .or_else(|| dig(video_info, &["streaks", "sources"]))
        .and_then(Value::as_array)
    {
        for (idx, src) in sources.iter().enumerate() {
            if let Some(src_url) = dig_url(src, &["src"]) {
                let is_hls = src_url.contains(".m3u8");
                formats.push(Format {
                    format_id: format!("streaks-{idx}"),
                    url: src_url,
                    ext: "mp4".to_owned(),
                    protocol: is_hls.then(|| "m3u8_native".to_owned()),
                    ..Format::default()
                });
            }
        }
    } else if let Some(streaks_ref) = dig_str(video_info, &["streaks", "videoRefID"]) {
        let project_id = dig_str(video_info, &["streaks", "projectID"]).unwrap_or("tver");
        formats.push(Format {
            format_id: "streaks-hls".to_owned(),
            url: format!(
                "https://playback.api.streaks.jp/v1/projects/{project_id}/medias/ref:{streaks_ref}/master.m3u8"
            ),
            ext: "mp4".to_owned(),
            protocol: Some("m3u8_native".to_owned()),
            ..Format::default()
        });
    }

    let mut info = InfoDict {
        id: video_id.to_owned(),
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("TVer".to_owned()),
        extractor_key: Some("TVer".to_owned()),
        description: dig_str(video_info, &["description"]).and_then(clean_html),
        channel: dig_str(episode_content, &["productionProviderName"]).map(str::to_owned),
        duration: dig_f64(&root, &["streaks", "duration"]),
        live_status: Some("not_live".to_owned()),
        is_live: Some(false),
        ext: Some("mp4".to_owned()),
        thumbnails,
        formats,
        ..InfoDict::default()
    };

    if let Some(s) = series {
        info.extra.insert("series".to_owned(), Value::String(s));
    }
    if let Some(e) = episode {
        info.extra.insert("episode".to_owned(), Value::String(e));
    }
    if let Some(ep_no) = dig_u64(video_info, &["no"]) {
        info.extra
            .insert("episode_number".to_owned(), Value::Number(ep_no.into()));
    }
    if let Some(series_id) = dig_str(video_info, &["seriesID"]) {
        info.extra
            .insert("series_id".to_owned(), Value::String(series_id.to_owned()));
    }
    if let Some(season_id) = dig_str(video_info, &["seasonID"]) {
        info.extra
            .insert("season_id".to_owned(), Value::String(season_id.to_owned()));
    }
    set_unix_timestamp(&mut info, dig_i64(&root, &["viewStatus", "startAt"]));
    Ok(info)
}

/// Parse a TVer series JSON (`callSeries` / `callSeasonEpisodes`) into a playlist `InfoDict`.
pub fn parse_tver_series(
    raw_json: &str,
    series_id: &str,
    url: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "TVer series")?;
    let title = dig_str(&root, &["result", "content", "content", "title"])
        .or_else(|| dig_str(&root, &["title"]))
        .and_then(clean_html)
        .unwrap_or_else(|| series_id.to_owned());

    let contents = dig(&root, &["result", "contents"])
        .or_else(|| dig(&root, &["contents"]))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut entries = Vec::new();
    for item in contents {
        let ep_id = dig_str(item, &["content", "id"]).or_else(|| dig_str(item, &["id"]));
        if let Some(id) = ep_id {
            let ep_url = format!("https://tver.jp/episodes/{id}");
            let ep_title = dig_str(item, &["content", "title"])
                .or_else(|| dig_str(item, &["title"]))
                .unwrap_or(id)
                .to_owned();
            entries.push(InfoDict {
                id: id.to_owned(),
                title: ep_title,
                url: Some(ep_url.clone()),
                webpage_url: Some(ep_url),
                extractor: Some("TVer".to_owned()),
                extractor_key: Some("TVer".to_owned()),
                ..InfoDict::default()
            });
        }
    }

    Ok(build_playlist_info(
        series_id.to_owned(),
        title,
        "TVer",
        url,
        entries,
    ))
}

impl InfoExtractor for TVerIE {
    fn ie_key(&self) -> &'static str {
        "TVer"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (kind, id) = Self::extract_type_and_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "TVerIE")?;
        if kind == "series" {
            parse_tver_series(raw, &id, url)
        } else {
            parse_tver_episode(raw, &id, Some(url))
        }
    }
}
