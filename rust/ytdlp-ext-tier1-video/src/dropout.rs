//! Dropout extractors (`DropoutIE`, `DropoutSeasonIE`).

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::common::{
    build_playlist_info, clean_html, parse_iso8601_parts, require_webpage, simple_thumbnail,
};

static DROPOUT_VIDEO_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:watch\.)?dropout\.tv/(?:[^/?#]+/)*videos/(?P<id>[^/?#]+)/?(?:[?#]|$)")
        .expect("valid DropoutIE regex")
});

static DROPOUT_SEASON_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^https?://(?:watch\.)?dropout\.tv/(?P<id>[^/$&?#]+)(?:/?$|/season:(?P<season>[0-9]+)/?$)",
    )
    .expect("valid DropoutSeasonIE regex")
});

static EMBED_URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"embed_url:\s*["']([^"']+)["']"#).expect("valid Dropout embed_url regex")
});

static VHX_ID_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"embed\.vhx\.tv/videos/([^/?#]+)").expect("valid VHX id regex"));

static TITLE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)class=["'][^"']*\bvideo-title\b[^"']*["'][^>]*>(.*?)</"#)
        .expect("valid Dropout title regex")
});

static SERIES_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)class=["'][^"']*\bseries-title\b[^"']*["'][^>]*>(.*?)</"#)
        .expect("valid Dropout series regex")
});

static SEASON_NUM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"Season (\d+)").expect("valid season regex"));

static EPISODE_NUM_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"Episode (\d+)").expect("valid episode regex"));

static OG_IMAGE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"<meta[^>]+property=["']og:image["'][^>]+content=["']([^"']+)["']"#)
        .expect("valid og:image regex")
});

static META_DESC_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"<meta[^>]+name=["']description["'][^>]+content=["']([^"']+)["']"#)
        .expect("valid meta description regex")
});

static RELEASE_DATE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"data-meta-field-name=["']release_dates["']\s+data-meta-field-value=["']([^"']+)["']"#,
    )
    .expect("valid release_dates regex")
});

static BROWSE_ITEM_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"<a[^>]+class=["'][^"']*\bbrowse-item-link\b[^"']*["'][^>]+href=["']([^"']+)["']"#)
        .expect("valid browse-item-link regex")
});

/// Dropout single video extractor (`dropout`).
#[derive(Debug, Default, Clone, Copy)]
pub struct DropoutIE;

/// Dropout season/series playlist extractor (`dropout:season`).
#[derive(Debug, Default, Clone, Copy)]
pub struct DropoutSeasonIE;

impl DropoutIE {
    pub fn extract_id(url: &str) -> Option<String> {
        DROPOUT_VIDEO_RE
            .captures(url)
            .and_then(|c| c.name("id"))
            .map(|m| m.as_str().to_owned())
    }
}

impl DropoutSeasonIE {
    pub fn extract_id_and_season(url: &str) -> Option<(String, String)> {
        let caps = DROPOUT_SEASON_RE.captures(url)?;
        let id = caps.name("id")?.as_str().to_owned();
        let season = caps
            .name("season")
            .map(|m| m.as_str().to_owned())
            .unwrap_or_else(|| "1".to_owned());
        Some((id, season))
    }
}

/// Parse a Dropout video webpage HTML into an `InfoDict`.
pub fn parse_dropout_video(
    webpage: &str,
    display_id: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let embed_url = EMBED_URL_RE
        .captures(webpage)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_owned())
        .ok_or_else(|| ExtractorError::MissingField("embed_url".to_owned()))?;

    let vhx_id = VHX_ID_RE
        .captures(&embed_url)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_owned())
        .unwrap_or_else(|| display_id.to_owned());

    let title = TITLE_RE
        .captures(webpage)
        .and_then(|c| c.get(1))
        .and_then(|m| clean_html(m.as_str()))
        .ok_or_else(|| ExtractorError::MissingField("video-title".to_owned()))?;

    let description = META_DESC_RE
        .captures(webpage)
        .and_then(|c| c.get(1))
        .and_then(|m| clean_html(m.as_str()));

    let mut thumbnails = Vec::new();
    if let Some(og_img) = OG_IMAGE_RE
        .captures(webpage)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str())
    {
        let clean_thumb = og_img.split('?').next().unwrap_or(og_img);
        thumbnails.push(simple_thumbnail(clean_thumb));
    }

    let mut info = InfoDict {
        id: vhx_id,
        title,
        webpage_url: Some(
            url.map(str::to_owned)
                .unwrap_or_else(|| format!("https://watch.dropout.tv/videos/{display_id}")),
        ),
        extractor: Some("dropout".to_owned()),
        extractor_key: Some("Dropout".to_owned()),
        description,
        ext: Some("mp4".to_owned()),
        formats: vec![Format {
            format_id: "vhx_embed".to_owned(),
            url: embed_url,
            ext: "mp4".to_owned(),
            ..Format::default()
        }],
        thumbnails,
        ..InfoDict::default()
    };

    info.extra.insert(
        "display_id".to_owned(),
        Value::String(display_id.to_owned()),
    );

    if let Some(series) = SERIES_RE
        .captures(webpage)
        .and_then(|c| c.get(1))
        .and_then(|m| clean_html(m.as_str()))
    {
        info.extra
            .insert("series".to_owned(), Value::String(series));
    }
    if let Some(sn) = SEASON_NUM_RE
        .captures(webpage)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u64>().ok())
    {
        info.extra.insert("season_number".to_owned(), sn.into());
    }
    if let Some(en) = EPISODE_NUM_RE
        .captures(webpage)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<u64>().ok())
    {
        info.extra.insert("episode_number".to_owned(), en.into());
    }
    if let Some(rel) = RELEASE_DATE_RE
        .captures(webpage)
        .and_then(|c| c.get(1))
        .and_then(|m| parse_iso8601_parts(m.as_str()))
    {
        info.upload_date = Some(rel.1);
    }

    Ok(info)
}

/// Parse a Dropout season webpage HTML into a playlist `InfoDict`.
pub fn parse_dropout_season(
    webpage: &str,
    series_id: &str,
    season_num: &str,
    url: Option<&str>,
) -> Result<InfoDict, ExtractorError> {
    let mut entries = Vec::new();
    for caps in BROWSE_ITEM_RE.captures_iter(webpage) {
        if let Some(href) = caps.get(1).map(|m| m.as_str()) {
            let full_url = if href.starts_with("http") {
                href.to_owned()
            } else {
                format!("https://watch.dropout.tv{href}")
            };
            let ep_id = DropoutIE::extract_id(&full_url).unwrap_or_else(|| href.to_owned());
            entries.push(InfoDict {
                id: ep_id.clone(),
                title: ep_id,
                url: Some(full_url.clone()),
                webpage_url: Some(full_url),
                extractor: Some("dropout".to_owned()),
                extractor_key: Some("Dropout".to_owned()),
                ..InfoDict::default()
            });
        }
    }

    let playlist_id = format!("{series_id}-season-{season_num}");
    let title_base = series_id
        .split('-')
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let title = format!("{title_base} - Season {season_num}");
    let webpage_url = url
        .map(str::to_owned)
        .unwrap_or_else(|| format!("https://watch.dropout.tv/{series_id}/season:{season_num}"));

    let mut info = build_playlist_info(playlist_id, title, "DropoutSeason", &webpage_url, entries);
    info.extractor = Some("dropout:season".to_owned());
    Ok(info)
}

impl InfoExtractor for DropoutIE {
    fn ie_key(&self) -> &'static str {
        "dropout"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let display_id =
            Self::extract_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let webpage = require_webpage(ctx, "DropoutIE")?;
        parse_dropout_video(webpage, &display_id, Some(url))
    }
}

impl InfoExtractor for DropoutSeasonIE {
    fn ie_key(&self) -> &'static str {
        "dropout:season"
    }

    fn suitable(&self, url: &str) -> bool {
        Self::extract_id_and_season(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let (series_id, season_num) = Self::extract_id_and_season(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let webpage = require_webpage(ctx, "DropoutSeasonIE")?;
        parse_dropout_season(webpage, &series_id, &season_num, Some(url))
    }
}
