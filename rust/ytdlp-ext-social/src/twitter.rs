//! Twitter / X extractors (`TwitterIe`, `TwitterCardIe`, `TwitterAmplifyIe`,
//! `TwitterBroadcastIe`, `TwitterSpacesIe`) matching `yt_dlp/extractor/twitter.py`.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Thumbnail,
};

use crate::common::{
    determine_ext, extract_context_json, extract_og_info, html_search_meta,
    timestamp_to_upload_date, truncate_string, unescape_html, update_url_query, value_as_f64,
    value_as_i64, value_as_str, value_as_u32, value_as_u64,
};

const BASE_PATTERN: &str = r"https?://(?:(?:www|m(?:obile)?)\.)?(?:(?:twitter|x)\.com|twitter3e4tixl4xyajtrzo62zg5vztmjuricljdp2c5kshju4avyoid\.onion)/";

static TWITTER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"^{BASE_PATTERN}(?:(?:i/web|[^/]+)/status|statuses)/(?P<id>\d+)(?:/(?:video|photo)/(?P<index>\d+))?"
    ))
    .expect("valid Twitter URL regex")
});

static TWITTER_CARD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"^{BASE_PATTERN}i/(?:cards/tfw/v1|videos(?:/tweet)?)/(?P<id>\d+)"
    ))
    .expect("valid TwitterCard URL regex")
});

static TWITTER_AMPLIFY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://amp\.twimg\.com/v/(?P<id>[0-9a-fA-F\-]{36})")
        .expect("valid TwitterAmplify URL regex")
});

static TWITTER_BROADCAST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"^{BASE_PATTERN}i/broadcasts/(?P<id>\w+)"))
        .expect("valid TwitterBroadcast URL regex")
});

static TWITTER_SPACES_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"^{BASE_PATTERN}i/spaces/(?P<id>[0-9a-zA-Z]{{13,}})"
    ))
    .expect("valid TwitterSpaces URL regex")
});

static DIMS_IN_URL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"/(?P<w>\d+)x(?P<h>\d+)/").expect("valid dimensions regex"));

static VMAP_VARIANT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<(?:[\w]+:)?videoVariant\b([^>]*)>"#).expect("valid VMAP variant regex")
});

static VMAP_URL_ATTR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)\burl\s*=\s*"([^"]+)""#).expect("valid VMAP url attr regex")
});

static VMAP_BITRATE_ATTR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)\bbit_rate\s*=\s*"(\d+)""#).expect("valid VMAP bitrate attr regex")
});

static VMAP_MEDIAFILE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<MediaFile[^>]*>(?:<!\[CDATA\[)?\s*(https?://[^<\s\]]+)")
        .expect("valid MediaFile regex")
});

static URL_STRIP_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s+https?://\S+").expect("valid URL strip regex"));

/// Main Twitter / X status extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct TwitterIe;

impl TwitterIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<(String, Option<usize>)> {
        let caps = TWITTER_RE.captures(url)?;
        let id = caps.name("id")?.as_str().to_owned();
        let index = caps
            .name("index")
            .and_then(|m| m.as_str().parse::<usize>().ok());
        Some((id, index))
    }
}

impl InfoExtractor for TwitterIe {
    fn ie_key(&self) -> &'static str {
        "Twitter"
    }

    fn suitable(&self, url: &str) -> bool {
        TWITTER_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (twid, index) =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;

        if let Ok(json) = extract_context_json(ctx) {
            return parse_tweet_json(&json, &twid, index, url, self.ie_key());
        }

        if let Some(html) = ctx.webpage.as_deref()
            && let Some(info) = extract_og_info(html, &twid, url, self.ie_key(), "Twitter Video")
        {
            return Ok(info);
        }

        Err(ExtractorError::extractor(
            "Unable to extract Twitter status without API JSON or webpage metadata",
            true,
        ))
    }
}

/// Twitter Card / embedded tweet video extractor (`twitter:card`).
#[derive(Debug, Default, Clone, Copy)]
pub struct TwitterCardIe;

impl TwitterCardIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        TWITTER_CARD_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for TwitterCardIe {
    fn ie_key(&self) -> &'static str {
        "TwitterCard"
    }

    fn suitable(&self, url: &str) -> bool {
        TWITTER_CARD_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let status_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        if let Ok(json) = extract_context_json(ctx) {
            return parse_tweet_json(&json, &status_id, None, url, self.ie_key());
        }
        if let Some(html) = ctx.webpage.as_deref()
            && let Some(info) =
                extract_og_info(html, &status_id, url, self.ie_key(), "Twitter Video")
        {
            return Ok(info);
        }
        Err(ExtractorError::extractor(
            "Unable to extract Twitter card without JSON or webpage",
            true,
        ))
    }
}

/// Twitter Amplify (`amp.twimg.com/v/<uuid>`) extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct TwitterAmplifyIe;

impl TwitterAmplifyIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        TWITTER_AMPLIFY_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for TwitterAmplifyIe {
    fn ie_key(&self) -> &'static str {
        "TwitterAmplify"
    }

    fn suitable(&self, url: &str) -> bool {
        TWITTER_AMPLIFY_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| ExtractorError::extractor("No webpage or VMAP provided", true))?;

        parse_amplify_payload(body, &video_id, url, self.ie_key())
    }
}

/// Twitter / X Broadcast (`i/broadcasts/<id>`) extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct TwitterBroadcastIe;

impl TwitterBroadcastIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        TWITTER_BROADCAST_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for TwitterBroadcastIe {
    fn ie_key(&self) -> &'static str {
        "TwitterBroadcast"
    }

    fn suitable(&self, url: &str) -> bool {
        TWITTER_BROADCAST_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let display_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;
        parse_broadcast_json(&json, &display_id, url, self.ie_key())
    }
}

/// Twitter / X Spaces (`i/spaces/<id>`) extractor.
#[derive(Debug, Default, Clone, Copy)]
pub struct TwitterSpacesIe;

impl TwitterSpacesIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        TWITTER_SPACES_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for TwitterSpacesIe {
    fn ie_key(&self) -> &'static str {
        "TwitterSpaces"
    }

    fn suitable(&self, url: &str) -> bool {
        TWITTER_SPACES_RE.is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let space_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;
        parse_space_json(&json, &space_id, url, self.ie_key())
    }
}

/// Parse a Twitter GraphQL (`data.tweetResult.result` / `TweetDetail`) or legacy status JSON.
pub fn parse_tweet_json(
    root: &Value,
    twid: &str,
    selected_index: Option<usize>,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    if let Some(err_msg) = root
        .get("errors")
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
        && !err_msg.eq_ignore_ascii_case("dependency: unspecified")
    {
        return Err(ExtractorError::extractor(
            format!("Error(s) while querying API: {err_msg}"),
            true,
        ));
    }

    // Locate either GraphQL tweet result or legacy status dict.
    let gql_result = root
        .pointer("/data/tweetResult/result")
        .or_else(|| root.pointer("/tweetResult/result"))
        .or_else(|| root.pointer("/result"));

    let (status_obj, user_obj) = if let Some(res) =
        gql_result.filter(|v| v.get("legacy").is_some() || v.get("tweet").is_some())
    {
        let tweet = res.get("tweet").unwrap_or(res);
        let legacy = tweet.get("legacy").unwrap_or(tweet);
        let core_user = tweet
            .pointer("/core/user_results/result")
            .map(|u| {
                let mut merged = u
                    .get("legacy")
                    .cloned()
                    .unwrap_or_else(|| Value::Object(Default::default()));
                if let Some(obj) = merged.as_object_mut() {
                    if let Some(rest_id) = u.get("rest_id") {
                        obj.entry("id_str").or_insert_with(|| rest_id.clone());
                    }
                    if let Some(core) = u.get("core").and_then(Value::as_object) {
                        for (k, v) in core {
                            obj.entry(k.clone()).or_insert_with(|| v.clone());
                        }
                    }
                }
                merged
            })
            .unwrap_or_else(|| Value::Object(Default::default()));
        // Check retweeted_status_result
        if let Some(rt) = legacy.pointer("/retweeted_status_result/result") {
            let rt_tweet = rt.get("tweet").unwrap_or(rt);
            let rt_legacy = rt_tweet.get("legacy").unwrap_or(rt_tweet);
            let rt_user = rt_tweet
                .pointer("/core/user_results/result/legacy")
                .cloned()
                .unwrap_or(core_user);
            (rt_legacy.clone(), rt_user)
        } else {
            (legacy.clone(), core_user)
        }
    } else {
        let base = root.get("retweeted_status").unwrap_or(root);
        let user = base
            .get("user")
            .cloned()
            .unwrap_or_else(|| Value::Object(Default::default()));
        (base.clone(), user)
    };

    let description = value_as_str(
        status_obj
            .get("full_text")
            .or_else(|| status_obj.get("text")),
    )
    .map(|s| s.replace('\n', " "))
    .unwrap_or_default();
    let stripped = URL_STRIP_RE.replace_all(&description, "").trim().to_owned();
    let short_title = truncate_string(&stripped, 72);
    let uploader = value_as_str(user_obj.get("name"));
    let uploader_id = value_as_str(user_obj.get("screen_name"));
    let title = match &uploader {
        Some(u) if !short_title.is_empty() => format!("{u} - {short_title}"),
        Some(u) => u.clone(),
        None => short_title,
    };

    let channel_id = value_as_str(status_obj.get("user_id_str"))
        .or_else(|| value_as_str(user_obj.get("id_str")));
    let uploader_url = uploader_id
        .as_ref()
        .map(|id| format!("https://twitter.com/{id}"));

    let media_arr = status_obj
        .pointer("/extended_entities/media")
        .or_else(|| status_obj.pointer("/entities/media"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let chosen_media = if let Some(idx) = selected_index {
        media_arr.get(idx.saturating_sub(1))
    } else {
        media_arr
            .iter()
            .find(|m| m.get("video_info").is_some())
            .or_else(|| media_arr.first())
    };

    let mut formats = Vec::new();
    let mut thumbnails = Vec::new();
    let mut duration = None;
    let mut media_id = twid.to_owned();

    if let Some(media) = chosen_media {
        if let Some(mid) = value_as_str(media.get("id_str").or_else(|| media.get("id"))) {
            media_id = mid;
        }
        if let Some(variants) = media
            .pointer("/video_info/variants")
            .and_then(Value::as_array)
        {
            for variant in variants {
                if let Some(fmt) = parse_variant_format(variant) {
                    formats.push(fmt);
                }
            }
        }
        duration = value_as_f64(media.pointer("/video_info/duration_millis"), 1000.0);

        if let Some(media_url) = value_as_str(
            media
                .get("media_url_https")
                .or_else(|| media.get("media_url")),
        ) {
            if let Some(sizes) = media.get("sizes").and_then(Value::as_object) {
                for (name, size_val) in sizes {
                    thumbnails.push(Thumbnail {
                        id: Some(name.clone()),
                        url: update_url_query(&media_url, "name", name),
                        width: value_as_u32(size_val.get("w").or_else(|| size_val.get("width"))),
                        height: value_as_u32(size_val.get("h").or_else(|| size_val.get("height"))),
                        ..Default::default()
                    });
                }
            }
            let orig = media.get("original_info");
            thumbnails.push(Thumbnail {
                id: Some("orig".to_owned()),
                url: update_url_query(&media_url, "name", "orig"),
                width: value_as_u32(orig.and_then(|o| o.get("width"))),
                height: value_as_u32(orig.and_then(|o| o.get("height"))),
                ..Default::default()
            });
        }
    }

    if formats.is_empty() {
        return Err(ExtractorError::extractor(
            "No video formats found in Twitter status",
            true,
        ));
    }

    let tags = status_obj
        .pointer("/entities/hashtags")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|h| value_as_str(h.get("text")))
                .collect()
        })
        .unwrap_or_default();

    let timestamp = value_as_i64(status_obj.get("created_at_ts")).or_else(|| {
        status_obj
            .get("created_at")
            .and_then(Value::as_str)
            .and_then(parse_twitter_date)
    });
    let upload_date = timestamp.and_then(timestamp_to_upload_date);

    let mut extra = indexmap::IndexMap::new();
    extra.insert("display_id".to_owned(), Value::String(twid.to_owned()));
    if let Some(rt) = value_as_u64(status_obj.get("retweet_count")) {
        extra.insert("repost_count".to_owned(), Value::from(rt));
    }
    if let Some(rc) = value_as_u64(status_obj.get("reply_count")) {
        extra.insert("comment_count".to_owned(), Value::from(rc));
    }
    let age_limit = if status_obj
        .get("possibly_sensitive")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        18
    } else {
        0
    };
    extra.insert("age_limit".to_owned(), Value::from(age_limit));

    let ext = formats.first().map(|f| f.ext.clone());

    Ok(InfoDict {
        id: media_id,
        title,
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        description: Some(description),
        uploader,
        uploader_id,
        uploader_url,
        channel_id,
        duration,
        view_count: value_as_u64(
            status_obj
                .get("view_count")
                .or_else(|| root.pointer("/data/tweetResult/result/views/count")),
        ),
        like_count: value_as_u64(status_obj.get("favorite_count")),
        timestamp,
        upload_date,
        ext,
        formats,
        thumbnails,
        tags,
        extra,
        ..Default::default()
    })
}

fn parse_variant_format(variant: &Value) -> Option<Format> {
    let variant_url = value_as_str(variant.get("url"))?;
    if variant_url.contains(".m3u8") {
        return Some(Format {
            format_id: "hls".to_owned(),
            url: variant_url,
            ext: "mp4".to_owned(),
            protocol: Some("m3u8_native".to_owned()),
            ..Default::default()
        });
    }
    let tbr = value_as_f64(
        variant.get("bitrate").or_else(|| variant.get("bit_rate")),
        1000.0,
    );
    let format_id = match tbr {
        Some(br) => format!("http-{}", br.round() as u64),
        None => "http".to_owned(),
    };
    let (width, height) = DIMS_IN_URL_RE
        .captures(&variant_url)
        .map(|c| {
            (
                c.name("w").and_then(|m| m.as_str().parse::<u32>().ok()),
                c.name("h").and_then(|m| m.as_str().parse::<u32>().ok()),
            )
        })
        .unwrap_or((None, None));
    let ext = determine_ext(&variant_url, "mp4");
    Some(Format {
        format_id,
        url: variant_url,
        ext,
        tbr,
        width,
        height,
        protocol: Some("https".to_owned()),
        ..Default::default()
    })
}

/// Parse Twitter Amplify HTML (with `twitter:amplify:vmap`) or raw VMAP XML.
pub fn parse_amplify_payload(
    body: &str,
    video_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let mut formats = Vec::new();
    for caps in VMAP_VARIANT_RE.captures_iter(body) {
        let attrs = &caps[1];
        if let Some(url_cap) = VMAP_URL_ATTR_RE.captures(attrs) {
            let vurl = unescape_html(&url_cap[1]);
            let tbr = VMAP_BITRATE_ATTR_RE
                .captures(attrs)
                .and_then(|b| b[1].parse::<f64>().ok())
                .map(|b| b / 1000.0);
            let ext = determine_ext(&vurl, "mp4");
            let protocol = if ext == "m3u8" {
                "m3u8_native"
            } else {
                "https"
            };
            formats.push(Format {
                format_id: match tbr {
                    Some(b) => format!("http-{}", b.round() as u64),
                    None => "http".to_owned(),
                },
                url: vurl,
                ext,
                tbr,
                protocol: Some(protocol.to_owned()),
                ..Default::default()
            });
        }
    }
    if let Some(mf) = VMAP_MEDIAFILE_RE.captures(body) {
        let murl = unescape_html(mf[1].trim());
        if !formats.iter().any(|f| f.url == murl) {
            formats.push(Format {
                format_id: "http".to_owned(),
                ext: determine_ext(&murl, "mp4"),
                url: murl,
                protocol: Some("https".to_owned()),
                ..Default::default()
            });
        }
    }

    if formats.is_empty()
        && let Some(og) = extract_og_info(body, video_id, webpage_url, ie_key, "Twitter Video")
    {
        return Ok(og);
    }

    if formats.is_empty() {
        return Err(ExtractorError::extractor(
            "No VMAP or video formats found for TwitterAmplify",
            true,
        ));
    }

    let mut thumbnails = Vec::new();
    if let Some(thumb) = html_search_meta(body, &["twitter:image:src", "og:image"]) {
        thumbnails.push(Thumbnail {
            url: thumb,
            width: html_search_meta(body, &["twitter:image:width"]).and_then(|s| s.parse().ok()),
            height: html_search_meta(body, &["twitter:image:height"]).and_then(|s| s.parse().ok()),
            ..Default::default()
        });
    }

    if let (Some(w), Some(h)) = (
        html_search_meta(body, &["twitter:player:width"]).and_then(|s| s.parse().ok()),
        html_search_meta(body, &["twitter:player:height"]).and_then(|s| s.parse().ok()),
    ) {
        formats[0].width = Some(w);
        formats[0].height = Some(h);
    }

    let title = html_search_meta(body, &["twitter:title", "og:title"])
        .unwrap_or_else(|| "Twitter Video".to_owned());

    Ok(InfoDict {
        id: video_id.to_owned(),
        title,
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        ext: Some("mp4".to_owned()),
        formats,
        thumbnails,
        ..Default::default()
    })
}

/// Parse Twitter Broadcast GraphQL JSON (`data.broadcast` + optional `stream.source`).
pub fn parse_broadcast_json(
    root: &Value,
    display_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let broadcast = root
        .pointer("/data/broadcast")
        .or_else(|| root.get("broadcast"))
        .unwrap_or(root);

    let broadcast_id =
        value_as_str(broadcast.get("broadcast_id")).unwrap_or_else(|| display_id.to_owned());

    let state = value_as_str(broadcast.get("state"))
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let live_status = match state.as_str() {
        "notstarted" | "prepublished" => Some("is_upcoming".to_owned()),
        "running" => Some("is_live".to_owned()),
        "canceled" | "ended" | "timedout" => Some("was_live".to_owned()),
        _ => None,
    };

    if live_status.as_deref() == Some("was_live")
        && broadcast
            .get("available_for_replay")
            .and_then(Value::as_bool)
            == Some(false)
    {
        return Err(ExtractorError::extractor(
            "This broadcast is no longer available",
            true,
        ));
    }

    let m3u8_url = value_as_str(
        root.pointer("/stream/source/noRedirectPlaybackUrl")
            .or_else(|| root.pointer("/stream/source/location"))
            .or_else(|| root.pointer("/source/noRedirectPlaybackUrl"))
            .or_else(|| root.pointer("/source/location"))
            .or_else(|| broadcast.get("playback_url")),
    );

    let formats = m3u8_url
        .map(|u| {
            vec![Format {
                format_id: "hls".to_owned(),
                url: u,
                ext: "mp4".to_owned(),
                protocol: Some("m3u8_native".to_owned()),
                ..Default::default()
            }]
        })
        .unwrap_or_default();

    let uploader = value_as_str(broadcast.pointer("/user_results/result/legacy/name"))
        .or_else(|| value_as_str(broadcast.get("user_display_name")));
    let uploader_id = value_as_str(broadcast.pointer("/user_results/result/legacy/screen_name"))
        .or_else(|| value_as_str(broadcast.get("username")));
    let title = value_as_str(broadcast.get("status"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| match &uploader {
            Some(u) => format!("{u} - X Broadcast"),
            None => format!("X Broadcast {broadcast_id}"),
        });
    let timestamp = value_as_i64(broadcast.get("start_time")).map(|ms| ms / 1000);

    Ok(InfoDict {
        id: broadcast_id,
        title,
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        uploader_url: uploader_id.as_ref().map(|id| format!("https://x.com/{id}")),
        uploader,
        uploader_id,
        timestamp,
        upload_date: timestamp.and_then(timestamp_to_upload_date),
        is_live: Some(live_status.as_deref() == Some("is_live")),
        live_status,
        view_count: value_as_u64(broadcast.get("total_watching")),
        ext: Some("mp4".to_owned()),
        formats,
        ..Default::default()
    })
}

/// Parse Twitter Spaces GraphQL JSON (`data.audioSpace`).
pub fn parse_space_json(
    root: &Value,
    space_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let space = root
        .pointer("/data/audioSpace")
        .or_else(|| root.get("audioSpace"))
        .unwrap_or(root);
    let metadata = space
        .get("metadata")
        .ok_or_else(|| ExtractorError::extractor("Twitter Space not found", true))?;

    let state = value_as_str(metadata.get("state"))
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let live_status = match state.as_str() {
        "notstarted" => Some("is_upcoming".to_owned()),
        "ended" => Some("was_live".to_owned()),
        "running" => Some("is_live".to_owned()),
        "timedout" => Some("post_live".to_owned()),
        _ => None,
    };

    let source = value_as_str(
        root.pointer("/stream/source/noRedirectPlaybackUrl")
            .or_else(|| root.pointer("/stream/source/location"))
            .or_else(|| root.pointer("/source/noRedirectPlaybackUrl"))
            .or_else(|| root.pointer("/source/location")),
    );

    let is_audio = source
        .as_deref()
        .map(|s| s.contains("audio-space"))
        .unwrap_or(true);
    let ext = if is_audio { "m4a" } else { "mp4" };

    let formats = source
        .map(|u| {
            vec![Format {
                format_id: "hls".to_owned(),
                url: u,
                ext: ext.to_owned(),
                vcodec: if is_audio {
                    Some("none".to_owned())
                } else {
                    None
                },
                protocol: Some(if is_audio { "m3u8" } else { "m3u8_native" }.to_owned()),
                ..Default::default()
            }]
        })
        .unwrap_or_default();

    let creator_legacy = metadata.pointer("/creator_results/result/legacy");
    let uploader = value_as_str(creator_legacy.and_then(|l| l.get("name")));
    let uploader_id = value_as_str(creator_legacy.and_then(|l| l.get("screen_name")));
    let title = value_as_str(metadata.get("title")).unwrap_or_else(|| space_id.to_owned());
    let timestamp = value_as_i64(metadata.get("created_at")).map(|ms| ms / 1000);

    let mut thumbnails = Vec::new();
    if let Some(avatar) =
        value_as_str(creator_legacy.and_then(|l| l.get("profile_image_url_https")))
    {
        thumbnails.push(Thumbnail {
            url: avatar.replace("_normal", "_400x400"),
            ..Default::default()
        });
    }

    Ok(InfoDict {
        id: space_id.to_owned(),
        title,
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        uploader,
        uploader_id,
        timestamp,
        upload_date: timestamp.and_then(timestamp_to_upload_date),
        is_live: Some(live_status.as_deref() == Some("is_live")),
        live_status,
        ext: Some(ext.to_owned()),
        formats,
        thumbnails,
        ..Default::default()
    })
}

/// Parse RFC-2822-like Twitter `created_at` string (`"Sun Sep 13 23:57:33 +0000 2015"`).
fn parse_twitter_date(s: &str) -> Option<i64> {
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.len() != 6 {
        return None;
    }
    let month: i64 = match parts[1] {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let day: i64 = parts[2].parse().ok()?;
    let hms: Vec<&str> = parts[3].split(':').collect();
    if hms.len() != 3 {
        return None;
    }
    let hour: i64 = hms[0].parse().ok()?;
    let min: i64 = hms[1].parse().ok()?;
    let sec: i64 = hms[2].parse().ok()?;
    let year: i64 = parts[5].parse().ok()?;

    // Days from civil (Howard Hinnant)
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hour * 3600 + min * 60 + sec)
}
