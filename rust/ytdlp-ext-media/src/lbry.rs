//! LBRY / Odysee extractors (`lbry.py`):
//! - `LBRYIE`
//! - `LBRYChannelIE`
//! - `LBRYPlaylistIE`

use std::sync::OnceLock;

use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{ExtractionContext, ExtractorError, InfoDict, InfoExtractor, Thumbnail};

use crate::util::{
    determine_ext, json_f64, json_i64, json_str, json_u64, make_format, mimetype_to_ext,
    parse_json_value, timestamp_to_upload_date,
};

const LBRY_BASE_URL: &str = r"(?:https?://(?:www\.)?(?:lbry\.tv|odysee\.com)/|lbry://)";
const LBRY_CLAIM_ID: &str = r"[0-9a-f]{1,40}";
const LBRY_OPT_CLAIM_ID: &str = r"[^$@:/?#&]+(?:[:#][0-9a-f]{1,40})?";

fn lbry_valid_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"^{LBRY_BASE_URL}(?:\$/(?:download|embed)/)?(?P<id>[^$@:/?#]+/{LBRY_CLAIM_ID}|(?:@{LBRY_OPT_CLAIM_ID}/)?{LBRY_OPT_CLAIM_ID})"
        ))
        .expect("valid LBRYIE regex")
    })
}

fn lbry_channel_valid_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"^{LBRY_BASE_URL}(?P<id>@{LBRY_OPT_CLAIM_ID})/?(?:[?&]|$)"
        ))
        .expect("valid LBRYChannelIE regex")
    })
}

fn lbry_playlist_valid_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"^{LBRY_BASE_URL}\$/(?:play)?list/(?P<id>[0-9a-f-]+)"
        ))
        .expect("valid LBRYPlaylistIE regex")
    })
}

/// Extract claim path ID from a `LBRYIE` URL.
pub fn extract_lbry_id(url: &str) -> Option<String> {
    lbry_valid_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract channel ID from a `LBRYChannelIE` URL.
pub fn extract_lbry_channel_id(url: &str) -> Option<String> {
    lbry_channel_valid_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract playlist ID from a `LBRYPlaylistIE` URL.
pub fn extract_lbry_playlist_id(url: &str) -> Option<String> {
    lbry_playlist_valid_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

fn parse_lbry_stream_meta(stream: &Value, info: &mut InfoDict) {
    let Some(val) = stream.get("value") else {
        return;
    };
    let stream_type = json_str(val, "stream_type").unwrap_or("video");
    if let Some(t) = json_str(val, "title") {
        info.title = t.to_owned();
    }
    info.description = json_str(val, "description").map(str::to_owned);
    if let Some(thumb) = val.get("thumbnail").and_then(|t| json_str(t, "url")) {
        info.thumbnails.push(Thumbnail {
            url: thumb.to_owned(),
            ..Thumbnail::default()
        });
    }
    if let Some(tags) = val.get("tags").and_then(Value::as_array) {
        info.tags = tags
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
    }
    info.duration = val.get(stream_type).and_then(|st| json_f64(st, "duration"));
    info.timestamp = json_i64(stream, "timestamp");
    info.upload_date = info.timestamp.and_then(timestamp_to_upload_date);

    if let Some(ch) = stream.get("signing_channel") {
        info.channel = ch
            .get("value")
            .and_then(|v| json_str(v, "title"))
            .map(str::to_owned);
        info.channel_id = json_str(ch, "claim_id").map(str::to_owned);
        info.uploader_id = json_str(ch, "name").map(str::to_owned);
        if let (Some(name), Some(cid)) = (info.uploader_id.as_deref(), info.channel_id.as_deref()) {
            info.channel_url = Some(format!("https://odysee.com/{name}:{cid}"));
        }
    }
}

/// Parse LBRY `resolve` / `get` JSON payload into `InfoDict`.
pub fn parse_lbry_stream(
    json_str_input: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_str_input, "LBRY stream")?;
    if let Some(err) = root.get("error") {
        let code = json_i64(err, "code").unwrap_or(-1);
        let msg = json_str(err, "message").unwrap_or("Unknown LBRY error");
        return Err(ExtractorError::extractor(
            format!("lbry said: {code} - {msg}"),
            true,
        ));
    }

    let stream = root.get("result").unwrap_or(&root);
    let stream_type = stream
        .get("value")
        .and_then(|v| json_str(v, "stream_type"))
        .unwrap_or("");
    if stream_type == "binary" {
        return Err(ExtractorError::UnsupportedUrl(
            url.unwrap_or("lbry://binary").to_owned(),
        ));
    }

    let claim_id = json_str(stream, "claim_id").unwrap_or_default().to_owned();

    let mut info = InfoDict {
        id: claim_id.clone(),
        title: claim_id,
        webpage_url: url.map(str::to_owned),
        extractor: Some("LBRY".to_owned()),
        extractor_key: Some("LBRY".to_owned()),
        is_live: Some(false),
        ..InfoDict::default()
    };
    parse_lbry_stream_meta(stream, &mut info);

    if let Some(streaming_url) = json_str(&root, "streaming_url")
        .or_else(|| stream.get("streaming_url").and_then(Value::as_str))
    {
        let val = stream.get("value");
        let ext = val
            .and_then(|v| v.get("source"))
            .and_then(|s| {
                json_str(s, "name")
                    .and_then(determine_ext)
                    .or_else(|| json_str(s, "media_type").map(|m| mimetype_to_ext(Some(m))))
            })
            .unwrap_or_else(|| "mp4".to_owned());

        let mut fmt = make_format("original", streaming_url, ext);
        fmt.quality = Some(1.0);
        if let Some(v) = val {
            fmt.filesize = v.get("source").and_then(|s| json_u64(s, "size"));
            fmt.width = v
                .get("video")
                .and_then(|vid| json_u64(vid, "width"))
                .and_then(|w| u32::try_from(w).ok());
            fmt.height = v
                .get("video")
                .and_then(|vid| json_u64(vid, "height"))
                .and_then(|h| u32::try_from(h).ok());
        }
        if stream_type == "audio" {
            fmt.vcodec = Some("none".to_owned());
        }
        info.formats.push(fmt);
    }

    info.http_headers
        .insert("Referer".to_owned(), "https://odysee.com/".to_owned());
    Ok(info)
}

/// Parse LBRY channel `claim_search` JSON into a playlist `InfoDict`.
pub fn parse_lbry_channel(
    json_str_input: &str,
    channel_id: &str,
) -> Result<InfoDict, ExtractorError> {
    parse_lbry_collection(json_str_input, channel_id, "LBRYChannel")
}

/// Parse LBRY playlist `claim_search` JSON into a playlist `InfoDict`.
pub fn parse_lbry_playlist(
    json_str_input: &str,
    playlist_id: &str,
) -> Result<InfoDict, ExtractorError> {
    parse_lbry_collection(json_str_input, playlist_id, "LBRYPlaylist")
}

fn parse_lbry_collection(
    json_str_input: &str,
    id: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_str_input, ie_key)?;
    let result = root.get("result").unwrap_or(&root);
    let items = result
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let entries: Vec<Value> = items
        .iter()
        .filter_map(|item| {
            let name = json_str(item, "name")?;
            let claim_id = json_str(item, "claim_id")?;
            let title = item
                .get("value")
                .and_then(|v| json_str(v, "title"))
                .unwrap_or(name);
            Some(json!({
                "id": claim_id,
                "title": title,
                "url": format!("https://lbry.tv/{name}:{claim_id}"),
                "ie_key": "LBRY",
            }))
        })
        .collect();

    let title = json_str(result, "title")
        .or_else(|| root.get("value").and_then(|v| json_str(v, "title")))
        .unwrap_or(id)
        .to_owned();
    let description = json_str(result, "description")
        .or_else(|| root.get("value").and_then(|v| json_str(v, "description")))
        .map(str::to_owned);

    let mut info = InfoDict {
        id: id.to_owned(),
        title,
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        description,
        ..InfoDict::default()
    };
    info.extra
        .insert("_type".to_owned(), Value::String("playlist".to_owned()));
    info.extra
        .insert("entries".to_owned(), Value::Array(entries));
    Ok(info)
}

/// Extractor for LBRY / Odysee streams (`odysee.com`, `lbry.tv`, `lbry://`).
#[derive(Debug, Default, Clone, Copy)]
pub struct LBRYIE;

impl InfoExtractor for LBRYIE {
    fn ie_key(&self) -> &'static str {
        "LBRY"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_lbry_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let _id =
            extract_lbry_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let payload = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "player_response_json or webpage required for LBRYIE::extract".to_owned(),
                )
            })?;
        parse_lbry_stream(payload, Some(url))
    }
}

/// Extractor for LBRY / Odysee channels.
#[derive(Debug, Default, Clone, Copy)]
pub struct LBRYChannelIE;

impl InfoExtractor for LBRYChannelIE {
    fn ie_key(&self) -> &'static str {
        "LBRYChannel"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_lbry_channel_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id = extract_lbry_channel_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let payload = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "player_response_json or webpage required for LBRYChannelIE::extract"
                        .to_owned(),
                )
            })?;
        parse_lbry_channel(payload, &id)
    }
}

/// Extractor for LBRY / Odysee playlists.
#[derive(Debug, Default, Clone, Copy)]
pub struct LBRYPlaylistIE;

impl InfoExtractor for LBRYPlaylistIE {
    fn ie_key(&self) -> &'static str {
        "LBRYPlaylist"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_lbry_playlist_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id = extract_lbry_playlist_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let payload = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "player_response_json or webpage required for LBRYPlaylistIE::extract"
                        .to_owned(),
                )
            })?;
        parse_lbry_playlist(payload, &id)
    }
}
