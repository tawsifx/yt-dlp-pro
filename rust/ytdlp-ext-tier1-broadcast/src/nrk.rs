//! NRK extractors (`nrk.py`):
//! - `NRKIE`
//! - `NRKPlaylistIE`
//! - `NRKTVIE`
//! - `NRKTVEpisodeIE`
//! - `NRKTVSeriesIE`

use std::sync::OnceLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::util::{
    determine_ext, extract_html_meta, json_bool, json_f64, json_i64, json_str, json_u64,
    make_format, parse_duration_str, parse_json_value, push_subtitle,
};

fn nrk_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:nrk:|https?://(?:(?:www\.)?nrk\.no/video/(?:PS\*|[^_]+_)|v8[-.]psapi\.nrk\.no/mediaelement/))(?P<id>[^?#&]+)",
        )
        .expect("valid NRKIE regex")
    })
}

fn nrk_tv_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^https?://(?:tv|radio)\.nrk(?:super)?\.no/(?:[^/]+/)*(?P<id>[a-zA-Z]{4}\d{8})")
            .expect("valid NRKTVIE regex")
    })
}

fn nrk_tv_episode_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^https?://tv\.nrk\.no/serie/(?P<id>[^/?#]+/sesong/(?P<season_number>\d+)/episode/(?P<episode_number>\d+))",
        )
        .expect("valid NRKTVEpisodeIE regex")
    })
}

fn nrk_tv_series_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^https?://(?P<domain>(?:tv|radio)\.nrk|(?:tv\.)?nrksuper)\.no/(?P<serie_kind>serie|pod[ck]ast)/(?P<id>[^/]+)",
        )
        .expect("valid NRKTVSeriesIE regex")
    })
}

fn nrk_playlist_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^https?://(?:www\.)?nrk\.no/(?P<rest>(?:[^/]+/)+(?P<id>[^/]+))")
            .expect("valid NRKPlaylistIE regex")
    })
}

/// Extract media ID from an `NRKIE` URL.
pub fn extract_nrk_id(url: &str) -> Option<String> {
    let raw = nrk_re().captures(url)?.name("id")?.as_str();
    Some(raw.rsplit('/').next().unwrap_or(raw).to_owned())
}

/// Extract 12-char program ID (`[a-zA-Z]{4}\d{8}`) from an `NRKTVIE` URL.
pub fn extract_nrk_tv_id(url: &str) -> Option<String> {
    nrk_tv_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract `(id, season_number, episode_number)` from an `NRKTVEpisodeIE` URL.
pub fn extract_nrk_tv_episode_info(url: &str) -> Option<(String, u64, u64)> {
    let caps = nrk_tv_episode_re().captures(url)?;
    let id = caps.name("id")?.as_str().to_owned();
    let season = caps.name("season_number")?.as_str().parse::<u64>().ok()?;
    let episode = caps.name("episode_number")?.as_str().parse::<u64>().ok()?;
    Some((id, season, episode))
}

/// Extract series slug from an `NRKTVSeriesIE` URL (excluding episode URLs).
pub fn extract_nrk_tv_series_id(url: &str) -> Option<String> {
    if nrk_tv_re().is_match(url) || nrk_tv_episode_re().is_match(url) {
        return None;
    }
    nrk_tv_series_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract playlist ID from an `NRKPlaylistIE` URL (excluding `video/` and `skole/`).
pub fn extract_nrk_playlist_id(url: &str) -> Option<String> {
    let caps = nrk_playlist_re().captures(url)?;
    let rest = caps.name("rest")?.as_str();
    if rest.starts_with("video/") || rest.starts_with("skole/") {
        return None;
    }
    caps.name("id").map(|m| m.as_str().to_owned())
}

/// Parse NRK PSAPI playback manifest + metadata JSON into [`InfoDict`].
pub fn parse_nrk_playback_json(
    manifest_json: &str,
    metadata_json: Option<&str>,
    fallback_id: &str,
) -> Result<InfoDict, ExtractorError> {
    let manifest = parse_json_value(manifest_json, "NRK playback manifest")?;
    if json_str(&manifest, "playability") == Some("nonPlayable") {
        let reason = manifest
            .pointer("/nonPlayable/reason")
            .and_then(Value::as_str)
            .unwrap_or("Program is not playable");
        return Err(ExtractorError::extractor(reason, true));
    }

    let video_id = json_str(&manifest, "id").unwrap_or(fallback_id).to_owned();
    let playable = manifest.get("playable").unwrap_or(&manifest);

    let mut formats = Vec::new();
    if let Some(assets) = playable.get("assets").and_then(Value::as_array) {
        for (idx, asset) in assets.iter().enumerate() {
            if json_bool(asset, "encrypted") == Some(true) {
                continue;
            }
            let Some(fmt_url) = json_str(asset, "url") else {
                continue;
            };
            let asset_fmt = json_str(asset, "format").unwrap_or("").to_ascii_lowercase();
            let ext = if asset_fmt == "hls" || determine_ext(fmt_url).as_deref() == Some("m3u8") {
                "m3u8".to_owned()
            } else if !asset_fmt.is_empty() {
                asset_fmt.clone()
            } else {
                determine_ext(fmt_url).unwrap_or_else(|| "mp4".to_owned())
            };
            let mut fmt = make_format(format!("{asset_fmt}-{idx}"), fmt_url, ext.clone());
            if ext == "m3u8" {
                fmt.protocol = Some("m3u8_native".to_owned());
            } else if ext == "mp3" {
                fmt.vcodec = Some("none".to_owned());
            }
            formats.push(fmt);
        }
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(subs) = playable.get("subtitles").and_then(Value::as_array) {
        for sub in subs {
            if let Some(sub_url) = json_str(sub, "webVtt") {
                let lang = json_str(sub, "language").unwrap_or("nb");
                let key = match json_str(sub, "type") {
                    Some(t) => format!("{lang}-{t}"),
                    None => lang.to_owned(),
                };
                push_subtitle(
                    &mut subtitles,
                    &key,
                    Subtitle {
                        url: Some(sub_url.to_owned()),
                        ext: "vtt".to_owned(),
                        ..Subtitle::default()
                    },
                );
            }
        }
    }

    let duration = json_str(playable, "duration")
        .and_then(parse_duration_str)
        .or_else(|| json_f64(playable, "duration"));

    let mut info = InfoDict {
        id: video_id.clone(),
        title: video_id,
        extractor: Some("NRK".to_owned()),
        extractor_key: Some("NRK".to_owned()),
        duration,
        formats,
        subtitles,
        ..InfoDict::default()
    };

    if let Some(meta_str) = metadata_json {
        let meta = parse_json_value(meta_str, "NRK playback metadata")?;
        if let Some(t) = meta
            .pointer("/preplay/titles/title")
            .and_then(Value::as_str)
        {
            info.title = t.to_owned();
        }
        if let Some(desc) = meta.pointer("/preplay/description").and_then(Value::as_str) {
            info.description = Some(desc.replace('\r', "\n"));
        }
        if let Some(images) = meta
            .pointer("/preplay/poster/images")
            .and_then(Value::as_array)
        {
            for img in images {
                if let Some(u) = json_str(img, "url") {
                    info.thumbnails.push(Thumbnail {
                        url: u.to_owned(),
                        width: json_u64(img, "pixelWidth").and_then(|v| u32::try_from(v).ok()),
                        height: json_u64(img, "pixelHeight").and_then(|v| u32::try_from(v).ok()),
                        ..Thumbnail::default()
                    });
                }
            }
        }
        if let Some(rating) = meta
            .pointer("/legalAge/body/rating/code")
            .and_then(Value::as_str)
        {
            if rating == "A" {
                info.extra.insert("age_limit".to_owned(), json!(0));
            } else if let Ok(age) = rating.parse::<u64>() {
                info.extra.insert("age_limit".to_owned(), json!(age));
            }
        }
    }

    Ok(info)
}

/// `NRKIE` (`nrk:...`, `nrk.no/video/...`).
pub struct NRKIE;

impl InfoExtractor for NRKIE {
    fn ie_key(&self) -> &'static str {
        "NRK"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_nrk_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            extract_nrk_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let manifest = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "NRKIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let metadata = if ctx.player_response_json.is_some() {
            ctx.webpage.as_deref()
        } else {
            None
        };
        let mut info = parse_nrk_playback_json(manifest, metadata, &video_id)?;
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}

/// `NRKPlaylistIE` (`nrk.no/...` article/playlist pages).
pub struct NRKPlaylistIE;

impl InfoExtractor for NRKPlaylistIE {
    fn ie_key(&self) -> &'static str {
        "NRKPlaylist"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_nrk_playlist_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let playlist_id = extract_nrk_playlist_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let html = ctx.webpage.as_deref().ok_or_else(|| {
            ExtractorError::MissingField("NRKPlaylistIE requires webpage".to_owned())
        })?;
        static DATA_ID_RE: OnceLock<Regex> = OnceLock::new();
        let re = DATA_ID_RE.get_or_init(|| {
            Regex::new(r#"data-id=["'](?P<id>[^"']+)["']"#).expect("valid NRK data-id regex")
        });
        let entries: Vec<Value> = re
            .captures_iter(html)
            .filter_map(|c| {
                c.name("id")
                    .map(|m| json!({ "id": m.as_str(), "url": format!("nrk:{}", m.as_str()) }))
            })
            .collect();
        let mut extra = IndexMap::new();
        extra.insert("_type".to_owned(), json!("playlist"));
        extra.insert("entries".to_owned(), Value::Array(entries));

        Ok(InfoDict {
            id: playlist_id.clone(),
            title: extract_html_meta(html, "og:title").unwrap_or(playlist_id),
            description: extract_html_meta(html, "og:description"),
            webpage_url: Some(url.to_owned()),
            extractor: Some(self.ie_key().to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            extra,
            ..InfoDict::default()
        })
    }
}

/// `NRKTVIE` (`tv.nrk.no/program/...`, `radio.nrk.no/...`).
pub struct NRKTVIE;

impl InfoExtractor for NRKTVIE {
    fn ie_key(&self) -> &'static str {
        "NRKTV"
    }

    fn suitable(&self, url: &str) -> bool {
        nrk_tv_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            extract_nrk_tv_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let manifest = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "NRKTVIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_nrk_playback_json(manifest, None, &video_id)?;
        info.extractor = Some(self.ie_key().to_owned());
        info.extractor_key = Some(self.ie_key().to_owned());
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}

/// `NRKTVEpisodeIE` (`tv.nrk.no/serie/<series>/sesong/<n>/episode/<n>`).
pub struct NRKTVEpisodeIE;

impl InfoExtractor for NRKTVEpisodeIE {
    fn ie_key(&self) -> &'static str {
        "NRKTVEpisode"
    }

    fn suitable(&self, url: &str) -> bool {
        nrk_tv_episode_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (display_id, season_num, episode_num) = extract_nrk_tv_episode_info(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let manifest = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "NRKTVEpisodeIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_nrk_playback_json(manifest, None, &display_id)?;
        info.extractor = Some(self.ie_key().to_owned());
        info.extractor_key = Some(self.ie_key().to_owned());
        info.webpage_url = Some(url.to_owned());
        info.extra
            .insert("season_number".to_owned(), json!(season_num));
        info.extra
            .insert("episode_number".to_owned(), json!(episode_num));
        Ok(info)
    }
}

/// `NRKTVSeriesIE` (`tv.nrk.no/serie/<series>`, `radio.nrk.no/podkast/<series>`).
pub struct NRKTVSeriesIE;

impl InfoExtractor for NRKTVSeriesIE {
    fn ie_key(&self) -> &'static str {
        "NRKTVSeries"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_nrk_tv_series_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let series_id = extract_nrk_tv_series_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "NRKTVSeriesIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let root = parse_json_value(json_body, "NRKTVSeries JSON")?;
        let titles = root
            .pointer("/series/titles")
            .or_else(|| root.pointer("/titles"))
            .unwrap_or(&root);
        let title = json_str(titles, "title").unwrap_or(&series_id).to_owned();
        let description = json_str(titles, "subtitle").map(str::to_owned);

        let mut entries = Vec::new();
        if let Some(seasons) = root.pointer("/_embedded/seasons").and_then(Value::as_array) {
            for s in seasons {
                if let Some(name) = json_str(s, "name") {
                    entries.push(json!({
                        "id": json_i64(s, "seasonNumber").map(|n| n.to_string()).unwrap_or_else(|| name.to_owned()),
                        "title": name,
                    }));
                }
            }
        }

        let mut extra = IndexMap::new();
        extra.insert("_type".to_owned(), json!("playlist"));
        extra.insert("entries".to_owned(), Value::Array(entries));

        Ok(InfoDict {
            id: series_id,
            title,
            description,
            webpage_url: Some(url.to_owned()),
            extractor: Some(self.ie_key().to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            extra,
            ..InfoDict::default()
        })
    }
}
