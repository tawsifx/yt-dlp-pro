//! NHK extractors (`NhkVodIE`, `NhkVodProgramIE`, `NhkForSchoolBangumiIE`, `NhkRadioNewsPageIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    Chapter, ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Thumbnail,
};

use crate::common::{
    build_playlist_info, clean_html, dig, dig_f64, dig_id, dig_str, dig_u32, dig_url,
    parse_duration, parse_json_value, require_json_from_ctx, require_webpage,
    set_iso8601_timestamp, unescape_html,
};

static NHK_VOD_SHOWS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://www3\.nhk\.or\.jp/nhkworld/(?P<lang>[a-z]{2})/shows/(?:(?P<type>video)/)?(?P<id>\d{4}[\da-z]\d+)/?(?:$|[?#])",
    )
    .expect("valid NhkVodIE shows regex")
});

static NHK_VOD_AUDIO_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://www3\.nhk\.or\.jp/nhkworld/(?P<lang>[a-z]{2})/(?:ondemand|shows)/(?P<type>audio)/(?P<id>[^/?#]+?-\d{8}-[\da-z]+)",
    )
    .expect("valid NhkVodIE audio regex")
});

static NHK_VOD_ONDEMAND_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://www3\.nhk\.or\.jp/nhkworld/(?P<lang>[a-z]{2})/ondemand/(?P<type>video)/(?P<id>\d{4}[\da-z]\d+)",
    )
    .expect("valid NhkVodIE ondemand regex")
});

static NHK_VOD_PROGRAM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://www3\.nhk\.or\.jp/nhkworld/(?P<lang>[a-z]{2})/(?:shows|tv)/(?:(?P<type>audio)/programs/)?(?P<id>\w+)/?(?:\?(?:[^#]+&)?type=(?P<episode_type>clip|(?:radio|tv)Episode))?",
    )
    .expect("valid NhkVodProgramIE regex")
});

static NHK_SCHOOL_BANGUMI_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://www2\.nhk\.or\.jp/school/movie/(?P<type>bangumi|clip)\.cgi\?das_id=(?P<id>[a-zA-Z0-9_-]+)",
    )
    .expect("valid NhkForSchoolBangumiIE regex")
});

static NHK_RADIO_NEWS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://www\.nhk\.or\.jp/radionews/?(?:$|[?#])")
        .expect("valid NhkRadioNewsPageIE regex")
});

static VAR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"var\s+([a-zA-Z_]+)\s*=\s*"([^"]+?)";"#).expect("valid var regex")
});

static PROG_OBJ_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:program|clip)Obj\.([a-zA-Z_]+)\s*=\s*["']([^"']+?)["'];"#)
        .expect("valid programObj regex")
});

static CHAPTER_TIME_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"chapterTime\.push\('([0-9:]+?)'\);").expect("valid chapterTime regex")
});

static CHAPTER_TITLE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"<div class="cpTitle"><span>(scene\s*\d+)?</span>([^<]+?)</div>"#)
        .expect("valid chapterTitle regex")
});

/// NHK World VOD episode/clip/audio extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct NhkVodIE;

/// NHK World VOD program/series playlist extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct NhkVodProgramIE;

/// NHK for School bangumi/clip extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct NhkForSchoolBangumiIE;

/// NHK Radio News page extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct NhkRadioNewsPageIE;

impl NhkVodIE {
    pub fn extract_parts(url: &str) -> Option<(String, bool, String)> {
        if let Some(caps) = NHK_VOD_SHOWS_RE
            .captures(url)
            .or_else(|| NHK_VOD_ONDEMAND_RE.captures(url))
        {
            let lang = caps.name("lang")?.as_str().to_owned();
            let id = caps.name("id")?.as_str().to_owned();
            return Some((lang, true, id));
        }
        if let Some(caps) = NHK_VOD_AUDIO_RE.captures(url) {
            let lang = caps.name("lang")?.as_str().to_owned();
            let id = caps.name("id")?.as_str().to_owned();
            return Some((lang, false, id));
        }
        None
    }

    pub fn extract_id(url: &str) -> Option<String> {
        Self::extract_parts(url).map(|(lang, _, id)| format!("{id}-{lang}"))
    }
}

impl NhkVodProgramIE {
    pub fn extract_id(url: &str) -> Option<String> {
        if NhkVodIE::extract_id(url).is_some() {
            return None;
        }
        NHK_VOD_PROGRAM_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl NhkForSchoolBangumiIE {
    pub fn extract_id(url: &str) -> Option<String> {
        NHK_SCHOOL_BANGUMI_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl NhkRadioNewsPageIE {
    pub fn suitable_url(url: &str) -> bool {
        NHK_RADIO_NEWS_RE.is_match(url)
    }
}

/// Parse an NHK World `showsapi/v1/...` episode JSON into an `InfoDict`.
pub fn parse_nhk_vod(
    raw_json: &str,
    lang: &str,
    is_video: bool,
    fallback_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let ep = parse_json_value(raw_json, "NhkVod")?;
    let ep_id = dig_id(&ep, &["id"]).unwrap_or_else(|| fallback_id.to_owned());
    let ep_lang = dig_str(&ep, &["lang"]).unwrap_or(lang);
    let video_id = format!("{ep_id}-{ep_lang}");

    let ep_title = dig_str(&ep, &["title"]).and_then(clean_html);
    let series = dig_str(&ep, &["video_program", "title"])
        .or_else(|| dig_str(&ep, &["audio_program", "title"]))
        .and_then(clean_html);

    let title = match (&series, &ep_title) {
        (Some(s), Some(t)) => format!("{s} - {t}"),
        (Some(s), None) => s.clone(),
        (None, Some(t)) => t.clone(),
        (None, None) => video_id.clone(),
    };

    let stream = dig(&ep, &["video"])
        .or_else(|| dig(&ep, &["audio"]))
        .ok_or_else(|| {
            ExtractorError::extractor("Stream not found; it has most likely expired", true)
        })?;
    let stream_url = dig_str(stream, &["url"]).ok_or_else(|| {
        ExtractorError::extractor("Stream not found; it has most likely expired", true)
    })?;

    let (formats, ext) = if is_video {
        (
            vec![Format {
                format_id: "hls".to_owned(),
                url: stream_url.to_owned(),
                ext: "mp4".to_owned(),
                protocol: Some("m3u8_native".to_owned()),
                ..Format::default()
            }],
            "mp4",
        )
    } else {
        let stripped = stream_url.strip_suffix(".m4a").unwrap_or(stream_url);
        let m3u8 = if stripped.starts_with("http") {
            format!("{stripped}/index.m3u8")
        } else {
            format!("https://vod-stream.nhk.jp{stripped}/index.m3u8")
        };
        (
            vec![Format {
                format_id: "hls".to_owned(),
                url: m3u8,
                ext: "m4a".to_owned(),
                vcodec: Some("none".to_owned()),
                language: Some(ep_lang.to_owned()),
                protocol: Some("m3u8_native".to_owned()),
                ..Format::default()
            }],
            "m4a",
        )
    };

    let thumbnails = dig(&ep, &["images"])
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|img| {
                    let u = dig_url(img, &["url"])?;
                    Some(Thumbnail {
                        url: u,
                        width: dig_u32(img, &["width"]),
                        height: dig_u32(img, &["height"]),
                        ..Thumbnail::default()
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let categories = dig(&ep, &["categories"])
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|c| dig_str(c, &["name"]).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();

    let tags = dig(&ep, &["tags"])
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|t| dig_str(t, &["name"]).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();

    let mut info = InfoDict {
        id: video_id,
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("NhkVod".to_owned()),
        extractor_key: Some("NhkVod".to_owned()),
        description: dig_str(&ep, &["description"]).and_then(clean_html),
        duration: dig_f64(stream, &["duration"]),
        ext: Some(ext.to_owned()),
        thumbnails,
        categories,
        tags,
        formats,
        ..InfoDict::default()
    };
    if let Some(s) = series {
        info.extra.insert("series".to_owned(), Value::String(s));
    }
    if let Some(e) = ep_title {
        info.extra.insert("episode".to_owned(), Value::String(e));
    }
    set_iso8601_timestamp(&mut info, dig_str(stream, &["published_at"]));
    Ok(info)
}

/// Parse an NHK World program `items` JSON into a playlist `InfoDict`.
pub fn parse_nhk_vod_program(
    raw_json: &str,
    program_id: &str,
    url: &str,
) -> Result<InfoDict, ExtractorError> {
    let data = parse_json_value(raw_json, "NhkVodProgram")?;
    let items = dig(&data, &["items"])
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let mut entries = Vec::new();
    for item in items {
        if let Some(ep_url) = dig_str(item, &["url"]) {
            let full_url = if ep_url.starts_with("http") {
                ep_url.to_owned()
            } else {
                format!("https://www3.nhk.or.jp{ep_url}")
            };
            let id = dig_id(item, &["id"]).unwrap_or_else(|| full_url.clone());
            entries.push(InfoDict {
                id,
                title: dig_str(item, &["title"]).unwrap_or("").to_owned(),
                url: Some(full_url.clone()),
                webpage_url: Some(full_url),
                extractor: Some("NhkVod".to_owned()),
                extractor_key: Some("NhkVod".to_owned()),
                ..InfoDict::default()
            });
        }
    }

    let title = dig_str(&data, &["title"]).unwrap_or(program_id).to_owned();
    Ok(build_playlist_info(
        program_id.to_owned(),
        title,
        "NhkVodProgram",
        url,
        entries,
    ))
}

/// Parse an NHK for School bangumi/clip HTML page into an `InfoDict`.
pub fn parse_nhk_school_bangumi(
    html: &str,
    fallback_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let mut vars = std::collections::HashMap::new();
    for cap in VAR_RE.captures_iter(html) {
        if let (Some(k), Some(v)) = (cap.get(1), cap.get(2)) {
            vars.insert(k.as_str(), v.as_str());
        }
    }
    let mut prog = std::collections::HashMap::new();
    for cap in PROG_OBJ_RE.captures_iter(html) {
        if let (Some(k), Some(v)) = (cap.get(1), cap.get(2)) {
            prog.insert(k.as_str(), v.as_str());
        }
    }

    let video_id = match vars
        .get("r_version")
        .copied()
        .or_else(|| prog.get("version").copied())
    {
        Some(ver) => {
            let prefix = fallback_id.split('_').next().unwrap_or(fallback_id);
            format!("{prefix}_{ver}")
        }
        None => fallback_id.to_owned(),
    };

    let prefix8 = video_id.get(0..8).unwrap_or(&video_id);
    let m3u8_url =
        format!("https://nhks-vh.akamaihd.net/i/das/{prefix8}/{video_id}_V_000.f4v/master.m3u8");

    let duration = vars.get("r_duration").and_then(|d| parse_duration(d));

    let chapter_times: Vec<f64> = CHAPTER_TIME_RE
        .captures_iter(html)
        .filter_map(|c| c.get(1).and_then(|m| parse_duration(m.as_str())))
        .collect();
    let chapter_titles: Vec<String> = CHAPTER_TITLE_RE
        .captures_iter(html)
        .map(|c| {
            let p1 = c.get(1).map(|m| m.as_str()).unwrap_or("");
            let p2 = c
                .get(2)
                .map(|m| unescape_html(m.as_str()))
                .unwrap_or_default();
            format!("{p1} {p2}").trim().to_owned()
        })
        .collect();

    let mut chapters = Vec::new();
    if !chapter_times.is_empty() && chapter_times.len() == chapter_titles.len() {
        for i in 0..chapter_times.len() {
            let start = chapter_times[i];
            let end = if i + 1 < chapter_times.len() {
                chapter_times[i + 1]
            } else {
                duration.unwrap_or(start)
            };
            chapters.push(Chapter {
                start_time: start,
                end_time: end,
                title: Some(chapter_titles[i].clone()),
            });
        }
    }

    let title = prog
        .get("name")
        .copied()
        .and_then(clean_html)
        .unwrap_or_else(|| video_id.clone());

    let mut info = InfoDict {
        id: video_id,
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("NhkForSchoolBangumi".to_owned()),
        extractor_key: Some("NhkForSchoolBangumi".to_owned()),
        duration,
        ext: Some("mp4".to_owned()),
        chapters,
        formats: vec![Format {
            format_id: "hls".to_owned(),
            url: m3u8_url,
            ext: "mp4".to_owned(),
            protocol: Some("m3u8_native".to_owned()),
            ..Format::default()
        }],
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut info, vars.get("r_upload").copied());
    Ok(info)
}

/// Parse NHK Radio News JSON (or redirect metadata) into a playlist `InfoDict`.
pub fn parse_nhk_radio_news(raw_json: &str, url: &str) -> Result<InfoDict, ExtractorError> {
    let data = parse_json_value(raw_json, "NhkRadioNewsPage")?;
    let id = dig_id(&data, &["id"]).unwrap_or_else(|| "18439M2W42_01".to_owned());
    let title = dig_str(&data, &["title"])
        .unwrap_or("NHKラジオニュース")
        .to_owned();
    let episodes = dig(&data, &["episodes"])
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);

    let entries = episodes
        .iter()
        .filter_map(|ep| {
            let stream_url = dig_url(ep, &["stream_url"])?;
            let ep_id = dig_id(ep, &["id"]).unwrap_or_else(|| stream_url.clone());
            Some(InfoDict {
                id: ep_id,
                title: dig_str(ep, &["title"])
                    .unwrap_or("NHK Radio News")
                    .to_owned(),
                url: Some(stream_url.clone()),
                extractor: Some("NhkRadioNewsPage".to_owned()),
                extractor_key: Some("NhkRadioNewsPage".to_owned()),
                ext: Some("m4a".to_owned()),
                formats: vec![Format {
                    format_id: "hls".to_owned(),
                    url: stream_url,
                    ext: "m4a".to_owned(),
                    vcodec: Some("none".to_owned()),
                    protocol: Some("m3u8_native".to_owned()),
                    ..Format::default()
                }],
                ..InfoDict::default()
            })
        })
        .collect();

    Ok(build_playlist_info(
        id,
        title,
        "NhkRadioNewsPage",
        url,
        entries,
    ))
}

impl InfoExtractor for NhkVodIE {
    fn ie_key(&self) -> &'static str {
        "NhkVod"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_parts(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (lang, is_video, id) = Self::extract_parts(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "NhkVodIE")?;
        parse_nhk_vod(raw, &lang, is_video, &id, Some(url))
    }
}

impl InfoExtractor for NhkVodProgramIE {
    fn ie_key(&self) -> &'static str {
        "NhkVodProgram"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "NhkVodProgramIE")?;
        parse_nhk_vod_program(raw, &id, url)
    }
}

impl InfoExtractor for NhkForSchoolBangumiIE {
    fn ie_key(&self) -> &'static str {
        "NhkForSchoolBangumi"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let html = require_webpage(ctx, "NhkForSchoolBangumiIE")?;
        parse_nhk_school_bangumi(html, &id, Some(url))
    }
}

impl InfoExtractor for NhkRadioNewsPageIE {
    fn ie_key(&self) -> &'static str {
        "NhkRadioNewsPage"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::suitable_url(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        if !Self::suitable_url(url) {
            return Err(ExtractorError::UnsupportedUrl(url.to_owned()));
        }
        let raw = require_json_from_ctx(ctx, "NhkRadioNewsPageIE")?;
        parse_nhk_radio_news(raw, url)
    }
}
