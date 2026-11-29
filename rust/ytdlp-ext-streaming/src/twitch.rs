//! Twitch extractors (`TwitchVodIE`, `TwitchStreamIE`, `TwitchClipsIE`,
//! `TwitchCollectionIE`, `TwitchVideosIE`).

use std::sync::LazyLock;

use serde_json::Value;
use ytdlp_extractors::{
    Chapter, ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Thumbnail,
};

use crate::common::{
    build_playlist_info, dig, dig_bool, dig_f64, dig_i64, dig_str, dig_u32, dig_u64, dig_url,
    parse_json_value, require_json_from_ctx, set_iso8601_timestamp, simple_thumbnail,
};
use regex::Regex;

static VOD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)
        ^https?://
            (?:
                (?:(?:www|go|m)\.)?twitch\.tv/(?:[^/]+/v(?:ideo)?|videos)/|
                player\.twitch\.tv/\?.*?\bvideo=v?|
                www\.twitch\.tv/[^/]+/schedule\?vodID=
            )
            (?P<id>\d+)",
    )
    .expect("valid TwitchVodIE regex")
});

static COLLECTION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:(?:www|go|m)\.)?twitch\.tv/collections/(?P<id>[^/?#]+)")
        .expect("valid TwitchCollectionIE regex")
});

static VIDEOS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:(?:www|go|m)\.)?twitch\.tv/(?P<id>[^/]+)/(?:videos|profile)(?:[/?#]|$)",
    )
    .expect("valid TwitchVideosIE regex")
});

static VIDEOS_CLIPS_FILTER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:(?:www|go|m)\.)?twitch\.tv/[^/]+/(?:clips|videos/?\?.*?\bfilter=(?:clips|collections))")
        .expect("valid Twitch clips/collections filter regex")
});

static CLIPS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)
        ^https?://
            (?:
                clips\.twitch\.tv/(?:embed\?.*?\bclip=|(?:[^/]+/)*)|
                (?:(?:www|go|m)\.)?twitch\.tv/(?:[^/]+/)?clip/
            )
            (?P<id>[^/?\#&]+)",
    )
    .expect("valid TwitchClipsIE regex")
});

static STREAM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)
        ^https?://
            (?:
                (?:(?:www|go|m)\.)?twitch\.tv/|
                player\.twitch\.tv/\?.*?\bchannel=
            )
            (?P<id>[^/\#?]+)",
    )
    .expect("valid TwitchStreamIE regex")
});

/// Twitch VOD extractor (`twitch:vod`).
#[derive(Debug, Default, Clone, Copy)]
pub struct TwitchVodIE;

/// Twitch live stream extractor (`twitch:stream`).
#[derive(Debug, Default, Clone, Copy)]
pub struct TwitchStreamIE;

/// Twitch clips extractor (`twitch:clips`).
#[derive(Debug, Default, Clone, Copy)]
pub struct TwitchClipsIE;

/// Twitch collection extractor (`twitch:collection`).
#[derive(Debug, Default, Clone, Copy)]
pub struct TwitchCollectionIE;

/// Twitch channel videos list extractor (`twitch:videos`).
#[derive(Debug, Default, Clone, Copy)]
pub struct TwitchVideosIE;

impl TwitchVodIE {
    pub fn extract_id(url: &str) -> Option<String> {
        VOD_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl TwitchStreamIE {
    pub fn extract_id(url: &str) -> Option<String> {
        if TwitchVodIE::extract_id(url).is_some()
            || TwitchCollectionIE::extract_id(url).is_some()
            || TwitchVideosIE::extract_id(url).is_some()
            || TwitchClipsIE::extract_id(url).is_some()
            || VIDEOS_CLIPS_FILTER_RE.is_match(url)
        {
            return None;
        }
        STREAM_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_ascii_lowercase())
    }
}

impl TwitchClipsIE {
    pub fn extract_id(url: &str) -> Option<String> {
        CLIPS_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .filter(|m| m.as_str() != "embed")
            .map(|m| m.as_str().to_owned())
    }
}

impl TwitchCollectionIE {
    pub fn extract_id(url: &str) -> Option<String> {
        COLLECTION_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl TwitchVideosIE {
    pub fn extract_id(url: &str) -> Option<String> {
        if VIDEOS_CLIPS_FILTER_RE.is_match(url) {
            return None;
        }
        VIDEOS_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

/// Parse a Twitch GraphQL `video` object (or `{ "data": { "video": ... } }`) into an `InfoDict`.
pub fn parse_twitch_vod_gql(raw_json: &str, url: Option<&str>) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "TwitchVod GraphQL")?;
    let video = dig(&root, &["data", "video"]).unwrap_or(&root);

    let raw_id = dig_str(video, &["id"])
        .ok_or_else(|| ExtractorError::MissingField("video.id".to_owned()))?;
    let vod_id = if raw_id.starts_with('v') {
        raw_id.to_owned()
    } else {
        format!("v{raw_id}")
    };

    let title = dig_str(video, &["title"])
        .unwrap_or("Untitled Broadcast")
        .to_owned();

    let mut thumbnails = Vec::new();
    let mut is_live = None;
    if let Some(thumb_url) = dig_url(video, &["previewThumbnailURL"]) {
        if thumb_url.contains("/404_processing_") {
            is_live = Some(dig_str(video, &["broadcastType"]) == Some("ARCHIVE"));
        } else {
            is_live = Some(false);
            thumbnails.push(simple_thumbnail(thumb_url));
        }
    }

    let mut chapters = Vec::new();
    if let Some(moments) = dig(video, &["moments"]).and_then(Value::as_array) {
        for m in moments {
            let Some(start_ms) = dig_f64(m, &["positionMilliseconds"]) else {
                continue;
            };
            let Some(dur_ms) = dig_f64(m, &["durationMilliseconds"]) else {
                continue;
            };
            let start_time = start_ms / 1000.0;
            chapters.push(Chapter {
                start_time,
                end_time: start_time + (dur_ms / 1000.0),
                title: dig_str(m, &["description"]).map(str::to_owned),
            });
        }
    } else if let Some(game) = dig_str(video, &["game", "displayName"]) {
        let dur = dig_f64(video, &["lengthSeconds"]).unwrap_or(0.0);
        chapters.push(Chapter {
            start_time: 0.0,
            end_time: dur,
            title: Some(game.to_owned()),
        });
    }

    let mut formats = Vec::new();
    if let Some(m3u8_url) =
        dig_url(video, &["playback_url"]).or_else(|| dig_url(&root, &["playback_url"]))
    {
        formats.push(Format {
            format_id: "hls".to_owned(),
            url: m3u8_url,
            ext: "mp4".to_owned(),
            protocol: Some("m3u8_native".to_owned()),
            ..Format::default()
        });
    }

    let mut info = InfoDict {
        id: vod_id,
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("TwitchVod".to_owned()),
        extractor_key: Some("TwitchVod".to_owned()),
        description: dig_str(video, &["description"]).map(str::to_owned),
        duration: dig_f64(video, &["lengthSeconds"]),
        thumbnails,
        uploader: dig_str(video, &["owner", "displayName"]).map(str::to_owned),
        uploader_id: dig_str(video, &["owner", "login"]).map(str::to_owned),
        view_count: dig_u64(video, &["viewCount"]),
        chapters,
        is_live,
        live_status: match is_live {
            Some(true) => Some("is_live".to_owned()),
            _ => Some("was_live".to_owned()),
        },
        ext: Some("mp4".to_owned()),
        formats,
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut info, dig_str(video, &["publishedAt"]));
    Ok(info)
}

/// Parse a Twitch stream GraphQL response (`StreamMetadata` user object) into an `InfoDict`.
pub fn parse_twitch_stream_gql(
    raw_json: &str,
    channel_name: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "TwitchStream GraphQL")?;
    let user = if let Some(arr) = root.as_array() {
        arr.first()
            .and_then(|item| dig(item, &["data", "user"]))
            .unwrap_or(&root)
    } else {
        dig(&root, &["data", "user"]).unwrap_or(&root)
    };

    let stream = dig(user, &["stream"])
        .ok_or_else(|| ExtractorError::extractor(format!("{channel_name} is offline"), true))?;
    if stream.is_null() {
        return Err(ExtractorError::extractor(
            format!("{channel_name} is offline"),
            true,
        ));
    }

    let stream_id = dig_str(stream, &["id"])
        .ok_or_else(|| ExtractorError::MissingField("stream.id".to_owned()))?
        .to_owned();
    let uploader = dig_str(user, &["displayName"]).map(str::to_owned);
    let broadcast_title = dig_str(user, &["broadcastSettings", "title"]);
    let title = broadcast_title
        .or(uploader.as_deref())
        .unwrap_or(channel_name)
        .to_owned();

    let is_live = dig_str(stream, &["type"]) == Some("live");
    let mut thumbnails = Vec::new();
    if let Some(thumb) = dig_url(stream, &["previewImageURL"]) {
        thumbnails.push(simple_thumbnail(thumb));
    }

    let mut formats = Vec::new();
    if let Some(m3u8_url) =
        dig_url(stream, &["playback_url"]).or_else(|| dig_url(&root, &["playback_url"]))
    {
        formats.push(Format {
            format_id: "hls".to_owned(),
            url: m3u8_url,
            ext: "mp4".to_owned(),
            protocol: Some("m3u8_native".to_owned()),
            ..Format::default()
        });
    }

    let mut categories = Vec::new();
    if let Some(game) = dig_str(user, &["broadcastSettings", "game", "displayName"]) {
        categories.push(game.to_owned());
    }

    let mut info = InfoDict {
        id: stream_id,
        title,
        webpage_url: url.map(str::to_owned),
        extractor: Some("TwitchStream".to_owned()),
        extractor_key: Some("TwitchStream".to_owned()),
        description: dig_str(user, &["description"]).map(str::to_owned),
        uploader,
        uploader_id: dig_str(user, &["login"])
            .map(str::to_owned)
            .or_else(|| Some(channel_name.to_owned())),
        view_count: dig_u64(stream, &["viewersCount"]),
        is_live: Some(is_live),
        live_status: Some(if is_live { "is_live" } else { "not_live" }.to_owned()),
        ext: Some("mp4".to_owned()),
        thumbnails,
        categories,
        formats,
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut info, dig_str(stream, &["createdAt"]));
    info.extra.insert(
        "display_id".to_owned(),
        Value::String(channel_name.to_owned()),
    );
    Ok(info)
}

/// Parse a Twitch clip GraphQL response (`ShareClipRenderStatus`) into an `InfoDict`.
pub fn parse_twitch_clip_gql(
    raw_json: &str,
    slug: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "TwitchClips GraphQL")?;
    let clip = if let Some(arr) = root.as_array() {
        arr.first()
            .and_then(|item| dig(item, &["data", "clip"]))
            .unwrap_or(&root)
    } else {
        dig(&root, &["data", "clip"]).unwrap_or(&root)
    };

    if clip.is_null() {
        return Err(ExtractorError::extractor(
            "This clip is no longer available",
            true,
        ));
    }

    let sig = dig_str(clip, &["playbackAccessToken", "signature"]);
    let token = dig_str(clip, &["playbackAccessToken", "value"]);

    let mut formats = Vec::new();
    let mut thumbnails = Vec::new();

    if let Some(assets) = dig(clip, &["assets"]).and_then(Value::as_array) {
        for (idx, asset) in assets.iter().enumerate() {
            let is_portrait = idx > 0;
            if let Some(qualities) = dig(asset, &["videoQualities"]).and_then(Value::as_array) {
                for q in qualities {
                    let Some(src) = dig_url(q, &["sourceURL"]) else {
                        continue;
                    };
                    let final_url = match (sig, token) {
                        (Some(s), Some(t)) => {
                            let sep = if src.contains('?') { '&' } else { '?' };
                            format!("{src}{sep}sig={s}&token={t}")
                        }
                        _ => src,
                    };
                    let quality = dig_str(q, &["quality"]).unwrap_or("source");
                    let format_id = if is_portrait {
                        format!("portrait-{quality}")
                    } else {
                        quality.to_owned()
                    };
                    formats.push(Format {
                        format_id,
                        url: final_url,
                        ext: "mp4".to_owned(),
                        height: dig_u32(q, &["quality"]),
                        fps: dig_f64(q, &["frameRate"]),
                        quality: is_portrait.then_some(-2.0),
                        ..Format::default()
                    });
                }
            }
            if let Some(thumb) = dig_url(asset, &["thumbnailURL"]) {
                thumbnails.push(Thumbnail {
                    id: Some(if is_portrait { "portrait" } else { "default" }.to_owned()),
                    url: thumb,
                    preference: Some(if is_portrait { -1 } else { 0 }),
                    ..Thumbnail::default()
                });
            }
        }
    }

    if let Some(thumb) = dig_url(clip, &["thumbnailURL"])
        && !thumbnails.iter().any(|t| t.url == thumb)
    {
        thumbnails.push(Thumbnail {
            id: Some("small".to_owned()),
            url: thumb,
            preference: Some(-2),
            ..Thumbnail::default()
        });
    }

    let mut categories = Vec::new();
    if let Some(game) = dig_str(clip, &["game", "displayName"]) {
        categories.push(game.to_owned());
    }

    let mut info = InfoDict {
        id: dig_str(clip, &["id"]).unwrap_or(slug).to_owned(),
        title: dig_str(clip, &["title"]).unwrap_or(slug).to_owned(),
        webpage_url: url.map(str::to_owned),
        extractor: Some("TwitchClips".to_owned()),
        extractor_key: Some("TwitchClips".to_owned()),
        duration: dig_f64(clip, &["durationSeconds"]),
        view_count: dig_u64(clip, &["viewCount"]),
        channel: dig_str(clip, &["broadcaster", "displayName"]).map(str::to_owned),
        channel_id: dig_str(clip, &["broadcaster", "id"]).map(str::to_owned),
        uploader: dig_str(clip, &["curator", "displayName"]).map(str::to_owned),
        uploader_id: dig_str(clip, &["curator", "id"]).map(str::to_owned),
        ext: Some("mp4".to_owned()),
        thumbnails,
        categories,
        formats,
        ..InfoDict::default()
    };
    set_iso8601_timestamp(&mut info, dig_str(clip, &["createdAt"]));
    info.extra
        .insert("display_id".to_owned(), Value::String(slug.to_owned()));
    if let Some(verified) = dig_bool(clip, &["broadcaster", "isPartner"]) {
        info.extra
            .insert("channel_is_verified".to_owned(), Value::Bool(verified));
    }
    if let Some(followers) = dig_u64(clip, &["broadcaster", "followers", "totalCount"]) {
        info.extra.insert(
            "channel_follower_count".to_owned(),
            Value::Number(followers.into()),
        );
    }
    Ok(info)
}

/// Parse a Twitch collection GraphQL response into a playlist `InfoDict`.
pub fn parse_twitch_collection_gql(
    raw_json: &str,
    collection_id: &str,
    url: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "TwitchCollection GraphQL")?;
    let col = dig(&root, &["data", "collection"]).unwrap_or(&root);
    let title = dig_str(col, &["title"]).unwrap_or(collection_id).to_owned();
    let mut entries = Vec::new();
    if let Some(edges) = dig(col, &["items", "edges"]).and_then(Value::as_array) {
        for edge in edges {
            let node = dig(edge, &["node"]).unwrap_or(edge);
            if let Some(vid) = dig_str(node, &["id"]) {
                let mut entry = InfoDict {
                    id: format!("v{vid}"),
                    title: dig_str(node, &["title"]).unwrap_or(vid).to_owned(),
                    url: Some(format!("https://www.twitch.tv/videos/{vid}")),
                    extractor_key: Some("TwitchVod".to_owned()),
                    ..InfoDict::default()
                };
                set_iso8601_timestamp(&mut entry, dig_str(node, &["publishedAt"]));
                entries.push(entry);
            }
        }
    }
    Ok(build_playlist_info(
        collection_id.to_owned(),
        title,
        "TwitchCollection",
        url,
        entries,
    ))
}

/// Parse a Twitch channel videos GraphQL response into a playlist `InfoDict`.
pub fn parse_twitch_videos_gql(
    raw_json: &str,
    channel_id: &str,
    url: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(raw_json, "TwitchVideos GraphQL")?;
    let user = dig(&root, &["data", "user"]).unwrap_or(&root);
    let title = dig_str(user, &["displayName"])
        .unwrap_or(channel_id)
        .to_owned();
    let mut entries = Vec::new();
    if let Some(edges) = dig(user, &["videos", "edges"]).and_then(Value::as_array) {
        for edge in edges {
            let node = dig(edge, &["node"]).unwrap_or(edge);
            if let Some(vid) = dig_str(node, &["id"]) {
                let mut entry = InfoDict {
                    id: format!("v{vid}"),
                    title: dig_str(node, &["title"]).unwrap_or(vid).to_owned(),
                    url: Some(format!("https://www.twitch.tv/videos/{vid}")),
                    extractor_key: Some("TwitchVod".to_owned()),
                    duration: dig_f64(node, &["lengthSeconds"]),
                    ..InfoDict::default()
                };
                set_iso8601_timestamp(&mut entry, dig_str(node, &["publishedAt"]));
                entries.push(entry);
            }
        }
    }
    let mut info = build_playlist_info(channel_id.to_owned(), title, "TwitchVideos", url, entries);
    if let Some(ts) = dig_i64(user, &["createdAt"]) {
        info.timestamp = Some(ts);
    }
    Ok(info)
}

impl InfoExtractor for TwitchVodIE {
    fn ie_key(&self) -> &'static str {
        "TwitchVod"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let _id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "TwitchVod")?;
        parse_twitch_vod_gql(raw, Some(url))
    }
}

impl InfoExtractor for TwitchStreamIE {
    fn ie_key(&self) -> &'static str {
        "TwitchStream"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let channel =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "TwitchStream")?;
        parse_twitch_stream_gql(raw, &channel, Some(url))
    }
}

impl InfoExtractor for TwitchClipsIE {
    fn ie_key(&self) -> &'static str {
        "TwitchClips"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let slug =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "TwitchClips")?;
        parse_twitch_clip_gql(raw, &slug, Some(url))
    }
}

impl InfoExtractor for TwitchCollectionIE {
    fn ie_key(&self) -> &'static str {
        "TwitchCollection"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "TwitchCollection")?;
        parse_twitch_collection_gql(raw, &id, url)
    }
}

impl InfoExtractor for TwitchVideosIE {
    fn ie_key(&self) -> &'static str {
        "TwitchVideos"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let raw = require_json_from_ctx(ctx, "TwitchVideos")?;
        parse_twitch_videos_gql(raw, &id, url)
    }
}
