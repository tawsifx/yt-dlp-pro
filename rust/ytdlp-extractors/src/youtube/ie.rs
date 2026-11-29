//! `YoutubeIe` URL matching, video ID validation, and `InfoExtractor` implementation.

use regex::Regex;
use url::Url;

use crate::model::{ExtractionContext, ExtractorError, InfoDict, InfoExtractor};
use crate::youtube::player_response::{
    extract_initial_player_response_from_html, parse_player_response,
};

/// Validate that `id` is an exact 11-character YouTube video ID (`[0-9A-Za-z_-]{11}`).
pub fn is_valid_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Extract a validated 11-character YouTube video ID from any supported YouTube URL
/// (`watch?v=`, `youtu.be/`, `shorts/`, `embed/`, `live/`, `v/`, `e/`, `music.youtube.com`,
/// or a naked 11-char ID).
pub fn extract_video_id(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if is_valid_video_id(trimmed) {
        return Some(trimmed.to_owned());
    }

    let normalized = if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else {
        trimmed.to_owned()
    };

    let parsed = Url::parse(&normalized).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();

    // Short domains: youtu.be/<id>
    if host == "youtu.be" || host == "www.youtu.be" {
        let seg = parsed.path_segments()?.next()?;
        return is_valid_video_id(seg).then(|| seg.to_owned());
    }

    // Standard YouTube hosts (www.youtube.com, m.youtube.com, music.youtube.com,
    // youtube-nocookie.com, youtubekids.com, youtube.googleapis.com)
    let is_yt_host = host == "youtube.com"
        || host.ends_with(".youtube.com")
        || host == "youtube-nocookie.com"
        || host.ends_with(".youtube-nocookie.com")
        || host == "youtubekids.com"
        || host.ends_with(".youtubekids.com")
        || host == "youtube.googleapis.com";

    if !is_yt_host {
        return None;
    }

    // Check path-based IDs: /shorts/<id>, /embed/<id>, /live/<id>, /v/<id>, /e/<id>
    let segments: Vec<&str> = parsed.path_segments()?.collect();
    if segments.len() >= 2
        && matches!(segments[0], "shorts" | "embed" | "live" | "v" | "e")
        && segments[1] != "videoseries"
        && segments[1] != "live_stream"
        && is_valid_video_id(segments[1])
    {
        return Some(segments[1].to_owned());
    }

    // Check query parameter `v=<id>`
    for (k, v) in parsed.query_pairs() {
        if k == "v" && is_valid_video_id(&v) {
            return Some(v.into_owned());
        }
    }

    // Check fragment `#/...` redirect URLs (e.g. `/#/watch?v=...`)
    if let Some(frag) = parsed.fragment()
        && let Ok(re) = Regex::new(r"(?:^|[?&/])v=([0-9A-Za-z_-]{11})(?:[&#]|$)")
        && let Some(caps) = re.captures(frag)
    {
        return Some(caps[1].to_owned());
    }

    None
}

/// YouTube video extractor (`YoutubeIE`).
#[derive(Debug, Default, Clone, Copy)]
pub struct YoutubeIe;

impl YoutubeIe {
    pub fn new() -> Self {
        Self
    }
}

impl InfoExtractor for YoutubeIe {
    fn ie_key(&self) -> &'static str {
        "Youtube"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_video_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            extract_video_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;

        if let Some(pr_json) = ctx.player_response_json.as_deref() {
            return parse_player_response(pr_json, Some(&video_id));
        }

        if let Some(webpage) = ctx.webpage.as_deref() {
            let pr_json = extract_initial_player_response_from_html(webpage).ok_or_else(|| {
                ExtractorError::parse(
                    "Youtube",
                    "Could not locate ytInitialPlayerResponse in webpage",
                )
            })?;
            return parse_player_response(&pr_json, Some(&video_id));
        }

        Err(ExtractorError::MissingField(
            "player_response_json or webpage HTML required for YoutubeIe::extract".to_owned(),
        ))
    }
}
