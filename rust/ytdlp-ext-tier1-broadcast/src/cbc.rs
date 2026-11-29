//! CBC / CBC Gem extractors (`cbc.py`):
//! - `CBCIE`
//! - `CBCPlayerIE`
//! - `CBCGemIE`
//! - `CBCGemLiveIE`

use std::sync::OnceLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    Chapter, ExtractionContext, ExtractorError, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::util::{
    determine_ext, extract_html_meta, extract_nextjs_data, json_bool, json_f64, json_i64, json_str,
    make_format, parse_iso8601, parse_json_value, push_subtitle,
};

fn cbc_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^https?://(?:www\.)?cbc\.ca/(?P<rest>(?:[^/?#]+/)+(?P<id>[^/?#]+))")
            .expect("valid CBCIE regex")
    })
}

fn cbc_player_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:cbcplayer:|https?://(?:www\.)?cbc\.ca/(?:player/play/(?:video/)?|i/caffeine/syndicate/\?mediaId=))(?P<id>(?:\d\.)?\d+)",
        )
        .expect("valid CBCPlayerIE regex")
    })
}

fn cbc_gem_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^https?://gem\.cbc\.ca/(?:media/)?(?P<id>[0-9a-z-]+/s(?P<season>[0-9]+)[a-z][0-9]{2,4})/?(?:[?#]|$)",
        )
        .expect("valid CBCGemIE regex")
    })
}

fn cbc_gem_live_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^https?://gem\.cbc\.ca/live(?:-event)?/(?P<id>\d+)")
            .expect("valid CBCGemLiveIE regex")
    })
}

/// Extract article/page ID from a `CBCIE` URL (excluding `player/`, `listen/`, `i/caffeine/syndicate/`).
pub fn extract_cbc_id(url: &str) -> Option<String> {
    let caps = cbc_re().captures(url)?;
    let rest = caps.name("rest")?.as_str();
    if rest.starts_with("player/")
        || rest.starts_with("listen/")
        || rest.starts_with("i/caffeine/syndicate/")
    {
        return None;
    }
    caps.name("id").map(|m| m.as_str().to_owned())
}

/// Extract media ID from a `CBCPlayerIE` URL.
pub fn extract_cbc_player_id(url: &str) -> Option<String> {
    cbc_player_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract `(episode_id, season_number)` from a `CBCGemIE` URL.
pub fn extract_cbc_gem_id(url: &str) -> Option<(String, Option<u64>)> {
    let caps = cbc_gem_re().captures(url)?;
    let id = caps.name("id")?.as_str().to_owned();
    let season = caps
        .name("season")
        .and_then(|m| m.as_str().parse::<u64>().ok());
    Some((id, season))
}

/// Extract live event/channel ID from a `CBCGemLiveIE` URL.
pub fn extract_cbc_gem_live_id(url: &str) -> Option<String> {
    cbc_gem_live_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Parse CBC Player (`mediaplayer.cbc.ca` / `player.cbc.ca`) JSON into [`InfoDict`].
pub fn parse_cbc_player_json(json_input: &str, video_id: &str) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_input, "CBCPlayer JSON")?;
    let media = root.get("media").unwrap_or(&Value::Null);
    let is_live = json_bool(media, "isLive").unwrap_or(false);

    let mut formats = Vec::new();
    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();

    if let Some(assets) = media.get("assets").and_then(Value::as_array) {
        for (idx, asset) in assets.iter().enumerate() {
            let Some(asset_url) = json_str(asset, "url") else {
                continue;
            };
            let ext = determine_ext(asset_url).unwrap_or_else(|| "mp4".to_owned());
            let mut fmt = make_format(format!("asset-{idx}"), asset_url, ext.clone());
            if ext == "m3u8" {
                fmt.protocol = Some(if is_live { "m3u8" } else { "m3u8_native" }.to_owned());
            }
            formats.push(fmt);
        }
    }

    if let Some(subs) = media.get("captions").and_then(Value::as_array) {
        for sub in subs {
            if let Some(u) = json_str(sub, "url") {
                let lang = json_str(sub, "language").unwrap_or("en");
                let ext = determine_ext(u).unwrap_or_else(|| "vtt".to_owned());
                push_subtitle(
                    &mut subtitles,
                    lang,
                    Subtitle {
                        url: Some(u.to_owned()),
                        ext,
                        ..Subtitle::default()
                    },
                );
            }
        }
    }

    let mut thumbnails = Vec::new();
    if let Some(img) = root.pointer("/image/url").and_then(Value::as_str) {
        thumbnails.push(Thumbnail {
            url: img.to_owned(),
            ..Thumbnail::default()
        });
    }

    let mut chapters = Vec::new();
    if let Some(ch_arr) = media.get("chapters").and_then(Value::as_array) {
        for ch in ch_arr {
            if let Some(start_ms) = json_f64(ch, "startTime") {
                chapters.push(Chapter {
                    start_time: start_ms / 1000.0,
                    end_time: json_f64(ch, "endTime").unwrap_or(start_ms) / 1000.0,
                    title: json_str(ch, "name").map(str::to_owned),
                });
            }
        }
    }

    let mut extra = IndexMap::new();
    if let Some(series) = json_str(&root, "showName") {
        extra.insert("series".to_owned(), json!(series));
    }
    if let Some(season) = json_i64(media, "season") {
        extra.insert("season_number".to_owned(), json!(season));
    }

    Ok(InfoDict {
        id: video_id.to_owned(),
        title: json_str(&root, "title").unwrap_or(video_id).to_owned(),
        extractor: Some("CBCPlayer".to_owned()),
        extractor_key: Some("CBCPlayer".to_owned()),
        description: json_str(&root, "description").map(|s| s.trim().to_owned()),
        duration: if is_live {
            None
        } else {
            json_f64(media, "duration")
        },
        timestamp: json_f64(&root, "publishedAt").map(|ms| (ms / 1000.0) as i64),
        is_live: Some(is_live),
        live_status: Some(if is_live { "is_live" } else { "not_live" }.to_owned()),
        formats,
        subtitles,
        thumbnails,
        chapters,
        extra,
        ..InfoDict::default()
    })
}

/// Parse CBC Gem episode/show JSON into [`InfoDict`].
pub fn parse_cbc_gem_json(json_input: &str, video_id: &str) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_input, "CBCGem JSON")?;

    let title = json_str(&root, "title").unwrap_or(video_id).to_owned();
    let description = json_str(&root, "description").map(str::to_owned);
    let duration = json_f64(&root, "duration");
    let timestamp = json_str(&root, "publishDate").and_then(parse_iso8601);

    let mut formats = Vec::new();
    if let Some(stream_url) =
        json_str(&root, "url").or_else(|| root.pointer("/media/url").and_then(Value::as_str))
    {
        let ext = determine_ext(stream_url).unwrap_or_else(|| "m3u8".to_owned());
        let mut fmt = make_format("hls", stream_url, ext.clone());
        if ext == "m3u8" {
            fmt.protocol = Some("m3u8_native".to_owned());
        }
        formats.push(fmt);
    }

    let mut thumbnails = Vec::new();
    if let Some(img) = json_str(&root, "image") {
        thumbnails.push(Thumbnail {
            url: img.to_owned(),
            ..Thumbnail::default()
        });
    }

    let mut extra = IndexMap::new();
    if let Some(series) = json_str(&root, "series") {
        extra.insert("series".to_owned(), json!(series));
    }
    if let Some(ep_num) = json_i64(&root, "episodeNumber") {
        extra.insert("episode_number".to_owned(), json!(ep_num));
    }
    if let Some(s_num) = json_i64(&root, "seasonNumber") {
        extra.insert("season_number".to_owned(), json!(s_num));
    }

    Ok(InfoDict {
        id: video_id.to_owned(),
        title,
        extractor: Some("CBCGem".to_owned()),
        extractor_key: Some("CBCGem".to_owned()),
        description,
        duration,
        timestamp,
        formats,
        thumbnails,
        extra,
        ..InfoDict::default()
    })
}

/// `CBCIE` (`cbc.ca/<section>/.../<id>`).
pub struct CBCIE;

impl InfoExtractor for CBCIE {
    fn ie_key(&self) -> &'static str {
        "CBC"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_cbc_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let article_id =
            extract_cbc_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let html = ctx
            .webpage
            .as_deref()
            .ok_or_else(|| ExtractorError::MissingField("CBCIE requires webpage".to_owned()))?;
        static MEDIA_ID_RE: OnceLock<Regex> = OnceLock::new();
        let re = MEDIA_ID_RE.get_or_init(|| {
            Regex::new(r#"(?i)(?:mediaId|contentId)["']?\s*[:=]\s*["']?(?P<id>(?:\d\.)?\d+)"#)
                .expect("valid CBC mediaId regex")
        });
        let media_ids: Vec<Value> = re
            .captures_iter(html)
            .filter_map(|c| {
                c.name("id").map(
                    |m| json!({ "id": m.as_str(), "url": format!("cbcplayer:{}", m.as_str()) }),
                )
            })
            .collect();

        let mut extra = IndexMap::new();
        extra.insert("_type".to_owned(), json!("playlist"));
        extra.insert("entries".to_owned(), Value::Array(media_ids));

        Ok(InfoDict {
            id: article_id.clone(),
            title: extract_html_meta(html, "og:title").unwrap_or(article_id),
            description: extract_html_meta(html, "og:description"),
            webpage_url: Some(url.to_owned()),
            extractor: Some(self.ie_key().to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            extra,
            ..InfoDict::default()
        })
    }
}

/// `CBCPlayerIE` (`cbc.ca/player/play/...`, `cbcplayer:...`).
pub struct CBCPlayerIE;

impl InfoExtractor for CBCPlayerIE {
    fn ie_key(&self) -> &'static str {
        "CBCPlayer"
    }

    fn suitable(&self, url: &str) -> bool {
        cbc_player_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id = extract_cbc_player_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "CBCPlayerIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_cbc_player_json(json_body, &video_id)?;
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}

/// `CBCGemIE` (`gem.cbc.ca/.../sXXeYY`).
pub struct CBCGemIE;

impl InfoExtractor for CBCGemIE {
    fn ie_key(&self) -> &'static str {
        "CBCGem"
    }

    fn suitable(&self, url: &str) -> bool {
        cbc_gem_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (video_id, season) = extract_cbc_gem_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "CBCGemIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_cbc_gem_json(json_body, &video_id)?;
        if let Some(s) = season {
            info.extra
                .entry("season_number".to_owned())
                .or_insert_with(|| json!(s));
        }
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}

/// `CBCGemLiveIE` (`gem.cbc.ca/live/...`, `gem.cbc.ca/live-event/...`).
pub struct CBCGemLiveIE;

impl InfoExtractor for CBCGemLiveIE {
    fn ie_key(&self) -> &'static str {
        "CBCGemLive"
    }

    fn suitable(&self, url: &str) -> bool {
        cbc_gem_live_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let live_id = extract_cbc_gem_live_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;

        if let Some(json_body) = ctx.player_response_json.as_deref() {
            let mut info = parse_cbc_gem_json(json_body, &live_id)?;
            info.is_live = Some(true);
            info.live_status = Some("is_live".to_owned());
            info.extractor = Some(self.ie_key().to_owned());
            info.extractor_key = Some(self.ie_key().to_owned());
            info.webpage_url = Some(url.to_owned());
            return Ok(info);
        }

        let html = ctx.webpage.as_deref().ok_or_else(|| {
            ExtractorError::MissingField(
                "CBCGemLiveIE requires webpage or player_response_json".to_owned(),
            )
        })?;
        let next = extract_nextjs_data(html)
            .ok_or_else(|| ExtractorError::MissingField("__NEXT_DATA__".to_owned()))?;
        let data = next.pointer("/props/pageProps/data").unwrap_or(&next);
        let title = json_str(data, "title")
            .or_else(|| data.pointer("/event/title").and_then(Value::as_str))
            .unwrap_or(&live_id)
            .to_owned();
        let is_vod = json_bool(data, "isVodEnabled").unwrap_or(false);

        Ok(InfoDict {
            id: live_id,
            title,
            description: json_str(data, "description").map(str::to_owned),
            webpage_url: Some(url.to_owned()),
            extractor: Some(self.ie_key().to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            is_live: Some(!is_vod),
            live_status: Some(if is_vod { "was_live" } else { "is_live" }.to_owned()),
            ..InfoDict::default()
        })
    }
}
