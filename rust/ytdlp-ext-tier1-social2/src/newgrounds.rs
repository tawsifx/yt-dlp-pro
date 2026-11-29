//! Newgrounds extractors (`NewgroundsIe`, `NewgroundsPlaylistIe`, `NewgroundsUserIe`)
//! matching `yt_dlp/extractor/newgrounds.py`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor, Thumbnail,
};

use crate::common::{
    clean_html, determine_ext, extract_attributes, extract_context_json, extract_html_title,
    html_search_meta, make_playlist_info, parse_iso8601_timestamp, timestamp_to_upload_date,
    unescape_html, value_as_f64, value_as_str, value_as_u64,
};

static NEWGROUNDS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.)?newgrounds\.com/(?:audio/listen|portal/view)/(?P<id>\d+)(?:/format/flash)?",
    )
    .expect("valid Newgrounds URL regex")
});

static NEWGROUNDS_PLAYLIST_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:www\.)?newgrounds\.com/(?:collection|[^/]+/search/[^/]+)/(?P<id>[^/?#&]+)",
    )
    .expect("valid NewgroundsPlaylist URL regex")
});

static NEWGROUNDS_USER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?P<id>[^.]+)\.newgrounds\.com/(?:movies|audio)/?(?:[#?]|$)")
        .expect("valid NewgroundsUser URL regex")
});

static EMBED_CONTROLLER_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"embedController\(\[\{"url"\s*:\s*"([^"]+)""#)
        .expect("valid embedController regex")
});

static FILESIZE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#""filesize"\s*:\s*["']?(\d+)["']?,"#).expect("valid filesize regex")
});

static DURATION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#""duration"\s*:\s*["']?(\d+)["']?,"#).expect("valid duration regex")
});

static UPLOAD_DATE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"itemprop="(?:uploadDate|datePublished)"\s+content="([^"]+)""#)
        .expect("valid uploadDate regex")
});

static AGE_LIMIT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"<h2\s+class=["']rated-([etma])["']"#).expect("valid age_limit regex")
});

static VIEWS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<dt>\s*(?:Views|Listens)\s*</dt>\s*<dd>([\d.,]+)</dd>")
        .expect("valid views regex")
});

static AUTHOR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<h4[^>]*>(.+?)</h4>.*?<em>\s*(?:Author|Artist)\s*</em>|(?:Author|Writer)\s*<a[^>]+>([^<]+)")
        .expect("valid author regex")
});

static PLAYLIST_LINK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(<a\b[^>]+\bhref=["'][^"']*((?:portal/view|audio/listen)/(\d+))[^"']*["'][^>]*>)"#,
    )
    .expect("valid playlist link regex")
});

/// Newgrounds single audio/movie extractor (`Newgrounds`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NewgroundsIe;

impl NewgroundsIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        NEWGROUNDS_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for NewgroundsIe {
    fn ie_key(&self) -> &'static str {
        "Newgrounds"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let media_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        if let Some(json_raw) = ctx.player_response_json.as_deref()
            && let Ok(json) = serde_json::from_str::<Value>(json_raw)
        {
            return parse_newgrounds_video_json(&json, &media_id, url, self.ie_key());
        }
        let html = ctx.webpage.as_deref().ok_or_else(|| {
            ExtractorError::extractor("No webpage or JSON provided for Newgrounds", true)
        })?;
        if let Ok(json) = serde_json::from_str::<Value>(html) {
            return parse_newgrounds_video_json(&json, &media_id, url, self.ie_key());
        }
        parse_newgrounds_html(html, &media_id, url, self.ie_key())
    }
}

/// Newgrounds collection/search playlist extractor (`NewgroundsPlaylist`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NewgroundsPlaylistIe;

impl NewgroundsPlaylistIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        NEWGROUNDS_PLAYLIST_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for NewgroundsPlaylistIe {
    fn ie_key(&self) -> &'static str {
        "NewgroundsPlaylist"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let playlist_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let html = ctx.webpage.as_deref().ok_or_else(|| {
            ExtractorError::extractor("No webpage provided for NewgroundsPlaylist", true)
        })?;
        parse_newgrounds_playlist_html(html, &playlist_id, url, self.ie_key())
    }
}

/// Newgrounds user movies/audio page extractor (`NewgroundsUser`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NewgroundsUserIe;

impl NewgroundsUserIe {
    pub fn new() -> Self {
        Self
    }

    pub fn extract_id(url: &str) -> Option<String> {
        NEWGROUNDS_USER_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl InfoExtractor for NewgroundsUserIe {
    fn ie_key(&self) -> &'static str {
        "NewgroundsUser"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let channel_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json = extract_context_json(ctx)?;
        parse_newgrounds_user_json(&json, &channel_id, url, self.ie_key())
    }
}

/// Parse Newgrounds `/portal/video/{id}` JSON response.
pub fn parse_newgrounds_video_json(
    root: &Value,
    media_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let uploader = value_as_str(root.get("author"));
    let mut formats = Vec::new();
    if let Some(sources) = root.get("sources").and_then(Value::as_object) {
        for (format_id, items) in sources {
            let quality = format_id
                .strip_suffix('p')
                .unwrap_or(format_id)
                .parse::<f64>()
                .ok();
            if let Some(arr) = items.as_array() {
                for item in arr {
                    if let Some(src) = value_as_str(item.get("src")) {
                        let ext = determine_ext(&src, "mp4");
                        formats.push(Format {
                            format_id: format_id.clone(),
                            url: src,
                            ext,
                            quality,
                            protocol: Some("https".to_owned()),
                            ..Default::default()
                        });
                    }
                }
            }
        }
    }

    if formats.is_empty() {
        return Err(ExtractorError::extractor(
            "No formats found in Newgrounds video JSON",
            true,
        ));
    }

    let title =
        value_as_str(root.get("title")).unwrap_or_else(|| format!("Newgrounds video {media_id}"));
    let primary_url = formats.first().map(|f| f.url.clone());
    let primary_ext = formats.first().map(|f| f.ext.clone());

    Ok(InfoDict {
        id: media_id.to_owned(),
        title,
        url: primary_url,
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        uploader,
        ext: primary_ext,
        formats,
        ..Default::default()
    })
}

/// Parse Newgrounds audio/portal webpage HTML into an `InfoDict`.
pub fn parse_newgrounds_html(
    html: &str,
    media_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let media_url = EMBED_CONTROLLER_RE
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| unescape_html(&m.as_str().replace(r"\/", "/")))
        .ok_or_else(|| ExtractorError::extractor("No media URL found in Newgrounds HTML", true))?;

    let filesize = FILESIZE_RE
        .captures(html)
        .and_then(|c| c[1].parse::<u64>().ok());
    let is_audio = html.contains("\"description\":\"Audio File\"")
        || html.contains("\"description\": \"Audio File\"")
        || webpage_url.contains("/audio/listen/");

    let ext = determine_ext(&media_url, if is_audio { "mp3" } else { "mp4" });
    let format = Format {
        format_id: "source".to_owned(),
        url: media_url.clone(),
        ext: ext.clone(),
        filesize,
        quality: Some(1.0),
        vcodec: if is_audio {
            Some("none".to_owned())
        } else {
            None
        },
        protocol: Some("https".to_owned()),
        ..Default::default()
    };

    let title = extract_html_title(html)
        .or_else(|| html_search_meta(html, &["og:title"]))
        .unwrap_or_else(|| format!("Newgrounds {media_id}"));

    let uploader = AUTHOR_RE.captures(html).and_then(|c| {
        c.get(1)
            .or_else(|| c.get(2))
            .and_then(|m| clean_html(m.as_str()))
    });

    let timestamp = UPLOAD_DATE_RE
        .captures(html)
        .and_then(|c| parse_iso8601_timestamp(&c[1]));
    let upload_date = timestamp.and_then(timestamp_to_upload_date);
    let duration = DURATION_RE
        .captures(html)
        .and_then(|c| c[1].parse::<f64>().ok());
    let view_count = VIEWS_RE
        .captures(html)
        .and_then(|c| c[1].replace(',', "").parse::<u64>().ok());

    let mut thumbnails = Vec::new();
    if let Some(thumb) = html_search_meta(html, &["og:image", "twitter:image"]) {
        thumbnails.push(Thumbnail {
            url: thumb,
            ..Default::default()
        });
    }

    let description = html_search_meta(html, &["og:description", "description"]);

    let mut extra = IndexMap::new();
    let age_limit = match AGE_LIMIT_RE
        .captures(html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str())
    {
        Some("t") => 13,
        Some("m") => 17,
        Some("a") => 18,
        _ => 0,
    };
    extra.insert("age_limit".to_owned(), Value::from(age_limit));

    Ok(InfoDict {
        id: media_id.to_owned(),
        title,
        url: Some(media_url),
        webpage_url: Some(webpage_url.to_owned()),
        extractor: Some(ie_key.to_owned()),
        extractor_key: Some(ie_key.to_owned()),
        description,
        uploader,
        duration,
        view_count,
        upload_date,
        timestamp,
        ext: Some(ext),
        formats: vec![format],
        thumbnails,
        extra,
        ..Default::default()
    })
}

/// Parse Newgrounds collection/search HTML into a playlist `InfoDict`.
pub fn parse_newgrounds_playlist_html(
    html: &str,
    playlist_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let title = extract_html_title(html).unwrap_or_else(|| playlist_id.to_owned());
    let mut entries = Vec::new();

    for caps in PLAYLIST_LINK_RE.captures_iter(html) {
        let tag = &caps[1];
        let attrs = extract_attributes(tag);
        let cls = attrs.get("class").map(String::as_str).unwrap_or("");
        if cls != "item-portalsubmission" && cls != "item-audiosubmission" {
            continue;
        }
        let path = &caps[2];
        let media_id = &caps[3];
        entries.push(json!({
            "_type": "url",
            "id": media_id,
            "url": format!("https://www.newgrounds.com/{path}"),
            "ie_key": "Newgrounds",
        }));
    }

    Ok(make_playlist_info(
        playlist_id,
        title,
        Some(webpage_url.to_owned()),
        ie_key,
        entries,
    ))
}

/// Parse Newgrounds user page JSON (`items` map of HTML snippets) into a playlist `InfoDict`.
pub fn parse_newgrounds_user_json(
    root: &Value,
    channel_id: &str,
    webpage_url: &str,
    ie_key: &str,
) -> Result<InfoDict, ExtractorError> {
    let mut entries = Vec::new();
    if let Some(items_obj) = root.get("items").and_then(Value::as_object) {
        for (_year, arr) in items_obj {
            if let Some(posts) = arr.as_array() {
                for post in posts {
                    if let Some(html) = post.as_str()
                        && let Some(caps) = PLAYLIST_LINK_RE.captures(html)
                    {
                        let path = &caps[2];
                        let media_id = &caps[3];
                        entries.push(json!({
                            "_type": "url",
                            "id": media_id,
                            "url": format!("https://www.newgrounds.com/{path}"),
                            "ie_key": "Newgrounds",
                        }));
                    }
                }
            }
        }
    }

    let _ = (value_as_f64, value_as_u64);
    Ok(make_playlist_info(
        channel_id,
        channel_id.to_owned(),
        Some(webpage_url.to_owned()),
        ie_key,
        entries,
    ))
}
