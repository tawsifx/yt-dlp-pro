//! ARTE TV extractors (`arte.py`):
//! - `ArteTVIE`
//! - `ArteTVEmbedIE`
//! - `ArteTVPlaylistIE`
//! - `ArteTVCategoryIE`

use std::sync::OnceLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    Chapter, ExtractionContext, ExtractorError, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::util::{
    determine_ext, extract_html_meta, json_bool, json_f64, json_str, make_format, parse_iso8601,
    parse_json_value, push_subtitle, query_param,
};

const ARTE_LANGUAGES: &str = "fr|de|en|es|it|pl";

fn arte_tv_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"(?x)^(?:https?://(?:(?:www\.)?arte\.tv/(?P<lang>{ARTE_LANGUAGES})/videos|api\.arte\.tv/api/player/v\d+/config/(?P<lang_2>{ARTE_LANGUAGES}))|arte://program)/(?P<id>\d{{6}}-\d{{3}}-[AF]|LIVE)"
        ))
        .expect("valid ArteTVIE regex")
    })
}

fn arte_embed_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^https?://(?:www\.)?arte\.tv/player/v\d+/index\.php\?.*?\bjson_url=.+")
            .expect("valid ArteTVEmbedIE regex")
    })
}

fn arte_playlist_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"^https?://(?:www\.)?arte\.tv/(?P<lang>{ARTE_LANGUAGES})/videos/(?P<id>RC-\d{{6}})"
        ))
        .expect("valid ArteTVPlaylistIE regex")
    })
}

fn arte_category_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"^https?://(?:www\.)?arte\.tv/(?P<lang>{ARTE_LANGUAGES})/videos/(?P<id>[\w-]+(?:/[\w-]+)*)/?\s*$"
        ))
        .expect("valid ArteTVCategoryIE regex")
    })
}

/// Extract `(video_id, lang)` from an `ArteTVIE` URL.
pub fn extract_arte_id(url: &str) -> Option<(String, Option<String>)> {
    let caps = arte_tv_re().captures(url)?;
    let id = caps.name("id")?.as_str().to_owned();
    let lang = caps
        .name("lang")
        .or_else(|| caps.name("lang_2"))
        .map(|m| m.as_str().to_owned());
    Some((id, lang))
}

/// Extract `json_url` and embedded video ID from an `ArteTVEmbedIE` URL.
pub fn extract_arte_embed_info(url: &str) -> Option<(String, String)> {
    if !arte_embed_re().is_match(url) {
        return None;
    }
    let json_url = query_param(url, "json_url")?;
    let (id, _) = extract_arte_id(&json_url)?;
    Some((id, json_url))
}

/// Extract `(playlist_id, lang)` from an `ArteTVPlaylistIE` URL.
pub fn extract_arte_playlist_id(url: &str) -> Option<(String, String)> {
    let caps = arte_playlist_re().captures(url)?;
    let id = caps.name("id")?.as_str().to_owned();
    let lang = caps.name("lang")?.as_str().to_owned();
    Some((id, lang))
}

/// Extract `(category_id, lang)` from an `ArteTVCategoryIE` URL (excluding video & playlist URLs).
pub fn extract_arte_category_id(url: &str) -> Option<(String, String)> {
    if arte_tv_re().is_match(url) || arte_playlist_re().is_match(url) {
        return None;
    }
    let caps = arte_category_re().captures(url)?;
    let id = caps.name("id")?.as_str().to_owned();
    let lang = caps.name("lang")?.as_str().to_owned();
    Some((id, lang))
}

/// Parse ARTE player v2 config JSON (`/api/player/v2/config/{lang}/{id}`).
pub fn parse_arte_config(json_input: &str, fallback_id: &str) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_input, "ARTE player config")?;
    let attrs = root
        .pointer("/data/attributes")
        .ok_or_else(|| ExtractorError::MissingField("data.attributes".to_owned()))?;

    if let Some(geo) = attrs.pointer("/restriction/geoblocking")
        && json_bool(geo, "restrictedArea") == Some(true)
    {
        let code = json_str(geo, "code").unwrap_or("unknown");
        return Err(ExtractorError::extractor(
            format!("Video restricted to {code}"),
            true,
        ));
    }

    if attrs.get("rights").is_none_or(Value::is_null) {
        return Err(ExtractorError::extractor(
            "Video is not available in this language edition of Arte or broadcast rights expired",
            true,
        ));
    }

    let mut formats = Vec::new();
    let mut secondary_formats = Vec::new();
    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();

    if let Some(streams) = attrs.get("streams").and_then(Value::as_array) {
        for (idx, stream) in streams.iter().enumerate() {
            let Some(stream_url) = json_str(stream, "url") else {
                continue;
            };
            let protocol = json_str(stream, "protocol").unwrap_or("HTTPS");
            let version = stream
                .get("versions")
                .and_then(Value::as_array)
                .and_then(|v| v.first());
            let version_code = version
                .and_then(|v| v.pointer("/eStat/ml5"))
                .and_then(Value::as_str)
                .unwrap_or("V");
            let short_label = version
                .and_then(|v| json_str(v, "shortLabel"))
                .unwrap_or("?");
            let label = version
                .and_then(|v| json_str(v, "label"))
                .unwrap_or("unknown");

            let is_hls = protocol.contains("HLS");
            let ext = if is_hls {
                "m3u8".to_owned()
            } else {
                determine_ext(stream_url).unwrap_or_else(|| "mp4".to_owned())
            };

            let mut fmt = make_format(format!("{protocol}-{version_code}-{idx}"), stream_url, ext);
            fmt.format_note = Some(format!("{label} [{short_label}]"));
            fmt.protocol = Some(if is_hls {
                "m3u8_native".to_owned()
            } else {
                protocol.to_ascii_lowercase()
            });
            fmt.language = version
                .and_then(|v| json_str(v, "audioLanguage"))
                .or_else(|| attrs.pointer("/metadata/language").and_then(Value::as_str))
                .map(str::to_owned);

            if short_label.starts_with("cc") || short_label.starts_with("OGsub") {
                secondary_formats.push(fmt);
            } else {
                formats.push(fmt);
            }

            if let Some(subs_arr) = stream.get("subtitles").and_then(Value::as_array) {
                for sub_val in subs_arr {
                    if let Some(sub_url) = json_str(sub_val, "url") {
                        let lang = json_str(sub_val, "language").unwrap_or("fr");
                        let ext = determine_ext(sub_url).unwrap_or_else(|| "vtt".to_owned());
                        push_subtitle(
                            &mut subtitles,
                            lang,
                            Subtitle {
                                url: Some(sub_url.to_owned()),
                                ext,
                                name: json_str(sub_val, "label").map(str::to_owned),
                                ..Subtitle::default()
                            },
                        );
                    }
                }
            }
        }
    }
    formats.extend(secondary_formats);

    let metadata = attrs.get("metadata").unwrap_or(&Value::Null);
    let id = json_str(metadata, "providerId")
        .unwrap_or(fallback_id)
        .to_owned();
    let title = json_str(metadata, "subtitle")
        .or_else(|| json_str(metadata, "title"))
        .unwrap_or(&id)
        .to_owned();

    let mut thumbnails = Vec::new();
    if let Some(images) = metadata.get("images").and_then(Value::as_array) {
        for img in images {
            if let Some(img_url) = json_str(img, "url") {
                thumbnails.push(Thumbnail {
                    url: img_url.to_owned(),
                    id: json_str(img, "caption").map(str::to_owned),
                    ..Thumbnail::default()
                });
            }
        }
    }

    let mut chapters = Vec::new();
    if let Some(elems) = attrs
        .pointer("/chapters/elements")
        .and_then(Value::as_array)
    {
        for ch in elems {
            if let Some(start) = json_f64(ch, "startTime") {
                chapters.push(Chapter {
                    start_time: start,
                    end_time: json_f64(ch, "endTime").unwrap_or(start),
                    title: json_str(ch, "title").map(str::to_owned),
                });
            }
        }
    }

    let is_live = json_bool(attrs, "live").unwrap_or(false);
    let mut info = InfoDict {
        id,
        title,
        webpage_url: metadata
            .pointer("/link/url")
            .and_then(Value::as_str)
            .map(str::to_owned),
        extractor: Some("ArteTV".to_owned()),
        extractor_key: Some("ArteTV".to_owned()),
        description: json_str(metadata, "description").map(str::to_owned),
        duration: metadata
            .pointer("/duration/seconds")
            .and_then(Value::as_f64),
        timestamp: attrs
            .pointer("/rights/begin")
            .and_then(Value::as_str)
            .and_then(parse_iso8601),
        is_live: Some(is_live),
        live_status: Some(if is_live { "is_live" } else { "not_live" }.to_owned()),
        formats,
        subtitles,
        thumbnails,
        chapters,
        ..InfoDict::default()
    };
    if let Some(lang) = json_str(metadata, "language") {
        info.extra.insert("language".to_owned(), json!(lang));
    }
    Ok(info)
}

/// Parse ARTE OPA v3 playlist JSON (`/api/opa/v3/programs/{lang}/{playlist_id}`).
pub fn parse_arte_playlist(
    json_input: &str,
    playlist_id: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_input, "ARTE playlist")?;
    let program = root
        .get("programs")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .unwrap_or(&root);

    let title = json_str(program, "title").unwrap_or(playlist_id).to_owned();
    let description = json_str(program, "shortDescription").map(str::to_owned);

    let mut entries = Vec::new();
    if let Some(videos) = program.get("videos").and_then(Value::as_array) {
        for v in videos {
            if let Some(vurl) = json_str(v, "url") {
                entries.push(json!({
                    "id": json_str(v, "programId").unwrap_or(""),
                    "url": vurl,
                    "title": json_str(v, "title"),
                }));
            }
        }
    }
    if entries.is_empty()
        && let Some(children) = program.get("children").and_then(Value::as_array)
    {
        for ch in children {
            if let Some(pid) = json_str(ch, "programId") {
                entries.push(json!({
                    "id": pid,
                    "kind": json_str(ch, "catalogType"),
                }));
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
        extractor: Some("ArteTVPlaylist".to_owned()),
        extractor_key: Some("ArteTVPlaylist".to_owned()),
        extra,
        ..InfoDict::default()
    })
}

/// ARTE TV video extractor.
pub struct ArteTVIE;

impl InfoExtractor for ArteTVIE {
    fn ie_key(&self) -> &'static str {
        "ArteTV"
    }

    fn suitable(&self, url: &str) -> bool {
        arte_tv_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (video_id, _) =
            extract_arte_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "ArteTVIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_arte_config(json_body, &video_id)?;
        if info.webpage_url.is_none() {
            info.webpage_url = Some(url.to_owned());
        }
        Ok(info)
    }
}

/// ARTE TV embed player extractor.
pub struct ArteTVEmbedIE;

impl InfoExtractor for ArteTVEmbedIE {
    fn ie_key(&self) -> &'static str {
        "ArteTVEmbed"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_arte_embed_info(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (video_id, json_url) = extract_arte_embed_info(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        if let Some(json_body) = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
        {
            let mut info = parse_arte_config(json_body, &video_id)?;
            info.extractor = Some(self.ie_key().to_owned());
            info.extractor_key = Some(self.ie_key().to_owned());
            return Ok(info);
        }
        Ok(InfoDict {
            id: video_id,
            title: "ARTE Embed".to_owned(),
            url: Some(json_url),
            webpage_url: Some(url.to_owned()),
            extractor: Some(self.ie_key().to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            ..InfoDict::default()
        })
    }
}

/// ARTE TV playlist/collection (`RC-xxxxxx`) extractor.
pub struct ArteTVPlaylistIE;

impl InfoExtractor for ArteTVPlaylistIE {
    fn ie_key(&self) -> &'static str {
        "ArteTVPlaylist"
    }

    fn suitable(&self, url: &str) -> bool {
        arte_playlist_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (playlist_id, _) = extract_arte_playlist_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "ArteTVPlaylistIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_arte_playlist(json_body, &playlist_id)?;
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}

/// ARTE TV category page extractor.
pub struct ArteTVCategoryIE;

impl InfoExtractor for ArteTVCategoryIE {
    fn ie_key(&self) -> &'static str {
        "ArteTVCategory"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_arte_category_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (category_id, lang) = extract_arte_category_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let html = ctx.webpage.as_deref().ok_or_else(|| {
            ExtractorError::MissingField("ArteTVCategoryIE requires webpage".to_owned())
        })?;
        let link_re = Regex::new(&format!(
            r#"<a\b[^>]*?href\s*=\s*["'](https?://www\.arte\.tv/{lang}/videos/[\w/-]+)["']"#
        ))
        .map_err(|e| ExtractorError::parse("ArteTVCategoryIE link regex", e.to_string()))?;

        let mut seen = Vec::new();
        for caps in link_re.captures_iter(html) {
            let link = caps[1].to_owned();
            if !seen.contains(&link) {
                seen.push(link);
            }
        }
        let entries: Vec<Value> = seen.into_iter().map(|u| json!({ "url": u })).collect();
        let mut extra = IndexMap::new();
        extra.insert("_type".to_owned(), json!("playlist"));
        extra.insert("entries".to_owned(), Value::Array(entries));

        Ok(InfoDict {
            id: category_id.clone(),
            title: extract_html_meta(html, "og:title").unwrap_or(category_id),
            description: extract_html_meta(html, "og:description"),
            webpage_url: Some(url.to_owned()),
            extractor: Some(self.ie_key().to_owned()),
            extractor_key: Some(self.ie_key().to_owned()),
            extra,
            ..InfoDict::default()
        })
    }
}
