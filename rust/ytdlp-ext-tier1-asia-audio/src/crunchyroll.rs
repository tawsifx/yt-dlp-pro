//! Crunchyroll extractors (`CrunchyrollBetaIE`, `CrunchyrollBetaShowIE`, `CrunchyrollMusicIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    build_playlist_info, clean_html, dig, dig_f64, dig_id, dig_str, dig_u64, dig_url,
    make_subtitle, parse_json_value, require_json_from_ctx, set_iso8601_timestamp,
    simple_thumbnail,
};

static CRUNCHYROLL_MUSIC_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.|beta\.)?crunchyroll\.com/(?:[a-z]{2}(?:-[a-z]{2})?/)?watch/(?:musicvideo|concert)/(?P<id>[A-Za-z0-9]+)(?:/[^/?#]+)?",
    )
    .expect("valid CrunchyrollMusicIE regex")
});

static CRUNCHYROLL_EPISODE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.|beta\.)?crunchyroll\.com/(?:[a-z]{2}(?:-[a-z]{2})?/)?watch/(?P<id>[A-Za-z0-9]+)(?:/[^/?#]+)?",
    )
    .expect("valid CrunchyrollBetaIE regex")
});

static CRUNCHYROLL_SHOW_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.|beta\.)?crunchyroll\.com/(?:[a-z]{2}(?:-[a-z]{2})?/)?series/(?P<id>[A-Za-z0-9]+)(?:/[^/?#]+)?",
    )
    .expect("valid CrunchyrollBetaShowIE regex")
});

/// Crunchyroll episode/movie extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct CrunchyrollBetaIE;

/// Crunchyroll series/show playlist extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct CrunchyrollBetaShowIE;

/// Crunchyroll music video / concert extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct CrunchyrollMusicIE;

impl CrunchyrollMusicIE {
    pub fn extract_id(url: &str) -> Option<String> {
        CRUNCHYROLL_MUSIC_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl CrunchyrollBetaIE {
    pub fn extract_id(url: &str) -> Option<String> {
        if CrunchyrollMusicIE::extract_id(url).is_some() {
            return None;
        }
        CRUNCHYROLL_EPISODE_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl CrunchyrollBetaShowIE {
    pub fn extract_id(url: &str) -> Option<String> {
        CRUNCHYROLL_SHOW_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

fn extract_cr_streams(data: &Value) -> Vec<Format> {
    let mut formats = Vec::new();
    let streams = dig(data, &["streams"]).or_else(|| {
        dig(data, &["data"])
            .and_then(|d| d.get(0))
            .and_then(|d| d.get("streams"))
    });
    if let Some(streams_obj) = streams.and_then(Value::as_object) {
        for (stream_type, lang_map) in streams_obj {
            let Some(langs) = lang_map.as_object() else {
                continue;
            };
            for (audio_lang, entry) in langs {
                if let Some(stream_url) = dig_url(entry, &["url"]) {
                    let hardsub = dig_str(entry, &["hardsub_locale"]).unwrap_or("");
                    let fmt_id = if hardsub.is_empty() {
                        format!("{stream_type}-{audio_lang}")
                    } else {
                        format!("{stream_type}-{audio_lang}-hardsub-{hardsub}")
                    };
                    let protocol = if stream_type.contains("hls") {
                        Some("m3u8_native".to_owned())
                    } else if stream_type.contains("dash") {
                        Some("http_dash_segments".to_owned())
                    } else {
                        None
                    };
                    formats.push(Format {
                        format_id: fmt_id,
                        url: stream_url,
                        ext: "mp4".to_owned(),
                        language: (!audio_lang.is_empty()).then(|| audio_lang.clone()),
                        protocol,
                        ..Format::default()
                    });
                }
            }
        }
    }
    formats
}

/// Parse a Crunchyroll episode/CMS JSON payload into an `InfoDict`.
pub fn parse_crunchyroll_episode(
    raw_json: &str,
    fallback_id: &str,
    extractor_key: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, extractor_key)?;
    let item = dig(&root, &["data"])
        .and_then(|d| d.get(0))
        .unwrap_or(&root);

    let id = dig_id(item, &["id"]).unwrap_or_else(|| fallback_id.to_owned());
    let title = dig_str(item, &["title"])
        .and_then(clean_html)
        .unwrap_or_else(|| id.clone());

    let formats = extract_cr_streams(&root);

    let mut thumbnails = Vec::new();
    if let Some(poster_tall) = dig(item, &["images", "thumbnail"])
        .and_then(|t| t.get(0))
        .and_then(Value::as_array)
    {
        for img in poster_tall {
            if let Some(u) = dig_url(img, &["source"]) {
                thumbnails.push(simple_thumbnail(u));
            }
        }
    } else if let Some(u) = dig_url(item, &["thumbnail", "url"]) {
        thumbnails.push(simple_thumbnail(u));
    }

    let mut info = InfoDict {
        id,
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some(extractor_key.to_owned()),
        extractor_key: Some(extractor_key.to_owned()),
        description: dig_str(item, &["description"]).and_then(clean_html),
        channel: dig_str(item, &["series_title"]).map(str::to_owned),
        channel_id: dig_id(item, &["series_id"]),
        duration: dig_f64(item, &["duration_ms"]).map(|ms| ms / 1000.0),
        ext: Some("mp4".to_owned()),
        thumbnails,
        formats,
        ..InfoDict::default()
    };

    if let Some(subs) = dig(&root, &["subtitles"]).and_then(Value::as_object) {
        for (lang, sub_obj) in subs {
            if let Some(sub_url) = dig_url(sub_obj, &["url"]) {
                let ext = dig_str(sub_obj, &["format"]).unwrap_or("ass");
                info.subtitles
                    .entry(lang.clone())
                    .or_default()
                    .push(make_subtitle(sub_url, ext, Some(lang.clone())));
            }
        }
    }

    if let Some(ep_num) = dig_u64(item, &["episode_number"]) {
        info.extra
            .insert("episode_number".to_owned(), Value::Number(ep_num.into()));
    }
    if let Some(season_num) = dig_u64(item, &["season_number"]) {
        info.extra
            .insert("season_number".to_owned(), Value::Number(season_num.into()));
    }
    set_iso8601_timestamp(&mut info, dig_str(item, &["episode_air_date"]));
    Ok(info)
}

/// Parse a Crunchyroll series/show CMS JSON payload into a playlist `InfoDict`.
pub fn parse_crunchyroll_show(
    raw_json: &str,
    fallback_id: &str,
    url: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "CrunchyrollBetaShow")?;
    let series = dig(&root, &["series"]).unwrap_or(&root);
    let id = dig_id(series, &["id"]).unwrap_or_else(|| fallback_id.to_owned());
    let title = dig_str(series, &["title"])
        .and_then(clean_html)
        .unwrap_or_else(|| id.clone());

    let episodes = dig(&root, &["episodes"])
        .or_else(|| dig(&root, &["data"]))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut entries = Vec::new();
    for ep in episodes {
        let ep_id = dig_id(ep, &["id"]).unwrap_or_default();
        if ep_id.is_empty() {
            continue;
        }
        let ep_url = format!("https://www.crunchyroll.com/watch/{ep_id}");
        entries.push(InfoDict {
            id: ep_id,
            title: dig_str(ep, &["title"]).unwrap_or("").to_owned(),
            url: Some(ep_url.clone()),
            webpage_url: Some(ep_url),
            extractor: Some("CrunchyrollBeta".to_owned()),
            extractor_key: Some("CrunchyrollBeta".to_owned()),
            ..InfoDict::default()
        });
    }

    let mut info = build_playlist_info(id, title, "CrunchyrollBetaShow", url, entries);
    info.description = dig_str(series, &["description"]).and_then(clean_html);
    Ok(info)
}

impl InfoExtractor for CrunchyrollBetaIE {
    fn ie_key(&self) -> &'static str {
        "CrunchyrollBeta"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "CrunchyrollBetaIE")?;
        parse_crunchyroll_episode(raw, &id, "CrunchyrollBeta", Some(url))
    }
}

impl InfoExtractor for CrunchyrollBetaShowIE {
    fn ie_key(&self) -> &'static str {
        "CrunchyrollBetaShow"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "CrunchyrollBetaShowIE")?;
        parse_crunchyroll_show(raw, &id, url)
    }
}

impl InfoExtractor for CrunchyrollMusicIE {
    fn ie_key(&self) -> &'static str {
        "CrunchyrollMusic"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "CrunchyrollMusicIE")?;
        parse_crunchyroll_episode(raw, &id, "CrunchyrollMusic", Some(url))
    }
}
