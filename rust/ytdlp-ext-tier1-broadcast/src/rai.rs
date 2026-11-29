//! RAI / RaiPlay extractors (`rai.py`):
//! - `RaiPlayIE`
//! - `RaiPlayLiveIE`
//! - `RaiPlayPlaylistIE`
//! - `RaiNewsIE`

use std::sync::OnceLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::util::{
    determine_ext, extract_html_meta, html_unescape, json_str, make_format, parse_duration_str,
    parse_json_value, push_subtitle,
};

const UUID_RE: &str = r"[\da-f]{8}-[\da-f]{4}-[\da-f]{4}-[\da-f]{4}-[\da-f]{12}";

fn raiplay_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"(?P<base>https?://(?:www\.)?raiplay\.it/.+?-(?P<id>{UUID_RE}))\.(?:html|json)"
        ))
        .expect("valid RaiPlayIE regex")
    })
}

fn raiplay_live_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?P<base>https?://(?:www\.)?raiplay\.it/dirette/(?P<id>[^/?#&]+))")
            .expect("valid RaiPlayLiveIE regex")
    })
}

fn raiplay_playlist_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?P<base>https?://(?:www\.)?raiplay\.it/programmi/(?P<id>[^/?#&]+))(?:/(?P<extra_id>[^?#&]+))?",
        )
        .expect("valid RaiPlayPlaylistIE regex")
    })
}

fn rainews_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"^https?://(?:www\.)?rainews\.it/(?P<path>[^?#]+)-(?P<id>{UUID_RE})(?:-[^/?#]+)?\.html"
        ))
        .expect("valid RaiNewsIE regex")
    })
}

/// Extract UUID from a `RaiPlayIE` URL.
pub fn extract_raiplay_id(url: &str) -> Option<String> {
    raiplay_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract channel ID from a `RaiPlayLiveIE` URL.
pub fn extract_raiplay_live_id(url: &str) -> Option<String> {
    raiplay_live_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract playlist ID from a `RaiPlayPlaylistIE` URL.
pub fn extract_raiplay_playlist_id(url: &str) -> Option<String> {
    raiplay_playlist_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract UUID from a `RaiNewsIE` URL (excluding `articoli/`).
pub fn extract_rainews_id(url: &str) -> Option<String> {
    let caps = rainews_re().captures(url)?;
    let path = caps.name("path")?.as_str();
    if path.starts_with("articoli") {
        return None;
    }
    caps.name("id").map(|m| m.as_str().to_owned())
}

/// Parse RaiPlay `.json` item payload into [`InfoDict`].
pub fn parse_raiplay_json(json_input: &str, fallback_id: &str) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_input, "RaiPlay JSON")?;
    let video = root
        .get("video")
        .ok_or_else(|| ExtractorError::MissingField("video".to_owned()))?;

    let mut formats = Vec::new();
    if let Some(content_url) = json_str(video, "content_url") {
        let ext = determine_ext(content_url).unwrap_or_else(|| "mp4".to_owned());
        formats.push(make_format("relinker", content_url, ext));
    }
    if let Some(hls_url) = json_str(video, "hls_url") {
        let mut fmt = make_format("hls", hls_url, "m3u8");
        fmt.protocol = Some("m3u8_native".to_owned());
        formats.push(fmt);
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(subs) = video.get("subtitlesArray").and_then(Value::as_array) {
        for sub in subs {
            if let Some(sub_url) = json_str(sub, "url") {
                let lang = json_str(sub, "language").unwrap_or("it");
                let ext = determine_ext(sub_url).unwrap_or_else(|| "vtt".to_owned());
                push_subtitle(
                    &mut subtitles,
                    lang,
                    Subtitle {
                        url: Some(sub_url.to_owned()),
                        ext,
                        ..Subtitle::default()
                    },
                );
            }
        }
    }

    let mut thumbnails = Vec::new();
    if let Some(images) = root.get("images").and_then(Value::as_object) {
        for (k, v) in images {
            if let Some(u) = v.as_str()
                && !u.is_empty()
            {
                let full_url = if u.starts_with("http") {
                    u.to_owned()
                } else {
                    format!("https://www.raiplay.it{u}")
                };
                thumbnails.push(Thumbnail {
                    url: full_url,
                    id: Some(k.clone()),
                    ..Thumbnail::default()
                });
            }
        }
    }

    let raw_id = json_str(&root, "id").unwrap_or(fallback_id);
    let id = raw_id
        .strip_prefix("ContentItem-")
        .unwrap_or(raw_id)
        .to_owned();
    let title = json_str(&root, "name").unwrap_or(&id).to_owned();
    let duration = json_str(video, "duration").and_then(parse_duration_str);
    let uploader = root
        .pointer("/program_info/channel")
        .and_then(Value::as_str)
        .or_else(|| json_str(&root, "channel"))
        .map(str::to_owned);

    Ok(InfoDict {
        id,
        title,
        extractor: Some("RaiPlay".to_owned()),
        extractor_key: Some("RaiPlay".to_owned()),
        description: json_str(&root, "description").map(str::to_owned),
        uploader,
        duration,
        formats,
        subtitles,
        thumbnails,
        ..InfoDict::default()
    })
}

/// Parse RaiPlay playlist `.json` (`/programmi/{name}.json`) into [`InfoDict`].
pub fn parse_raiplay_playlist_json(
    json_input: &str,
    playlist_id: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_input, "RaiPlay playlist JSON")?;
    let title = json_str(&root, "name").unwrap_or(playlist_id).to_owned();
    let description = root
        .pointer("/program_info/description")
        .and_then(Value::as_str)
        .or_else(|| json_str(&root, "description"))
        .map(str::to_owned);

    let mut entries = Vec::new();
    if let Some(blocks) = root.get("blocks").and_then(Value::as_array) {
        for block in blocks {
            if let Some(sets) = block.get("sets").and_then(Value::as_array) {
                for set in sets {
                    if let Some(items) = set.get("items").and_then(Value::as_array) {
                        for item in items {
                            if let Some(path_id) = json_str(item, "path_id") {
                                entries.push(json!({
                                    "id": json_str(item, "id").unwrap_or(""),
                                    "url": format!("https://www.raiplay.it{path_id}"),
                                    "title": json_str(item, "name"),
                                }));
                            }
                        }
                    }
                }
            }
        }
    }

    let mut extra = IndexMap::new();
    extra.insert("_type".to_owned(), json!("playlist"));
    extra.insert("entries".to_owned(), Value::Array(entries));

    Ok(InfoDict {
        id: playlist_id.to_owned(),
        title,
        description,
        extractor: Some("RaiPlayPlaylist".to_owned()),
        extractor_key: Some("RaiPlayPlaylist".to_owned()),
        extra,
        ..InfoDict::default()
    })
}

/// `RaiPlayIE` extractor.
pub struct RaiPlayIE;

impl InfoExtractor for RaiPlayIE {
    fn ie_key(&self) -> &'static str {
        "RaiPlay"
    }

    fn suitable(&self, url: &str) -> bool {
        raiplay_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id = extract_raiplay_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "RaiPlayIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_raiplay_json(json_body, &video_id)?;
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}

/// `RaiPlayLiveIE` extractor.
pub struct RaiPlayLiveIE;

impl InfoExtractor for RaiPlayLiveIE {
    fn ie_key(&self) -> &'static str {
        "RaiPlayLive"
    }

    fn suitable(&self, url: &str) -> bool {
        raiplay_live_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let live_id = extract_raiplay_live_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "RaiPlayLiveIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_raiplay_json(json_body, &live_id)?;
        info.is_live = Some(true);
        info.live_status = Some("is_live".to_owned());
        info.extractor = Some(self.ie_key().to_owned());
        info.extractor_key = Some(self.ie_key().to_owned());
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}

/// `RaiPlayPlaylistIE` extractor.
pub struct RaiPlayPlaylistIE;

impl InfoExtractor for RaiPlayPlaylistIE {
    fn ie_key(&self) -> &'static str {
        "RaiPlayPlaylist"
    }

    fn suitable(&self, url: &str) -> bool {
        raiplay_playlist_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let playlist_id = extract_raiplay_playlist_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "RaiPlayPlaylistIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_raiplay_playlist_json(json_body, &playlist_id)?;
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}

/// `RaiNewsIE` extractor.
pub struct RaiNewsIE;

impl InfoExtractor for RaiNewsIE {
    fn ie_key(&self) -> &'static str {
        "RaiNews"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_rainews_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id = extract_rainews_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let html = ctx
            .webpage
            .as_deref()
            .ok_or_else(|| ExtractorError::MissingField("RaiNewsIE requires webpage".to_owned()))?;

        static PLAYER_RE: OnceLock<Regex> = OnceLock::new();
        let re = PLAYER_RE.get_or_init(|| {
            Regex::new(r#"(?is)<rainews-player\s+data='(?P<json>[^']+)'"#)
                .expect("valid rainews-player regex")
        });

        let mut formats = Vec::new();
        let mut title = extract_html_meta(html, "og:title").unwrap_or_else(|| video_id.clone());
        let mut description = extract_html_meta(html, "og:description");

        if let Some(caps) = re.captures(html)
            && let Some(raw_json) = caps.name("json")
        {
            let unescaped = html_unescape(raw_json.as_str());
            if let Ok(player_data) = parse_json_value(&unescaped, "RaiNews player_data") {
                if let Some(t) = json_str(&player_data, "title") {
                    title = t.to_owned();
                }
                if description.is_none() {
                    description = json_str(&player_data, "description").map(str::to_owned);
                }
                if let Some(media_url) = json_str(&player_data, "mediapolis")
                    .or_else(|| json_str(&player_data, "content_url"))
                {
                    let ext = determine_ext(media_url).unwrap_or_else(|| "mp4".to_owned());
                    formats.push(make_format("relinker", media_url, ext));
                }
            }
        }

        Ok(InfoDict {
            id: video_id,
            title,
            description,
            webpage_url: Some(url.to_owned()),
            extractor: Some(self.ie_key().to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            formats,
            ..InfoDict::default()
        })
    }
}
