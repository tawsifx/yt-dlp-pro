//! Internet Archive extractors (`archiveorg.py`):
//! - `ArchiveOrgIE`
//! - `YoutubeWebArchiveIE`

use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value;
use ytdlp_extractors::{ExtractionContext, ExtractorError, InfoDict, InfoExtractor, Thumbnail};

use crate::util::{
    KNOWN_MEDIA_EXTENSIONS, clean_html, determine_ext, json_str, json_u64, make_format,
    parse_duration, parse_json_value,
};

fn archiveorg_valid_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^https?://(?:www\.)?archive\.org/(?:details|embed)/(?P<id>[^?#]+)(?:[?].*)?$")
            .expect("valid ArchiveOrgIE regex")
    })
}

fn ytarchive_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^ytarchive:(?P<id>[0-9A-Za-z_-]{11})(?::(?P<date2>[0-9]{14}))?$")
            .expect("valid ytarchive prefix regex")
    })
}

fn ytarchive_web_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^(?:https?://)?web\.archive\.org/(?:web/)?(?:(?P<date>[0-9]{14})?[0-9A-Za-z_*]*/)?(?:https?(?::|%3[Aa])//)?(?:(?:\w+\.)?youtube\.com(?::(?:80|443))?/watch(?:\.php)?(?:\?|%3[fF])(?:[^#]+(?:&|%26))?v(?:=|%3[dD])|wayback-fakeurl\.archive\.org/yt/)(?P<id>[0-9A-Za-z_-]{11})(?:%26|[#&]|$)",
        )
        .expect("valid YoutubeWebArchiveIE web regex")
    })
}

/// Extract item identifier (and optional `/entry`) from an `ArchiveOrgIE` URL.
pub fn extract_archiveorg_id(url: &str) -> Option<String> {
    archiveorg_valid_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Extract YouTube video ID from a `YoutubeWebArchiveIE` URL or `ytarchive:` prefix.
pub fn extract_youtube_web_archive_id(url: &str) -> Option<String> {
    if let Some(caps) = ytarchive_prefix_re().captures(url) {
        return caps.name("id").map(|m| m.as_str().to_owned());
    }
    if let Some(caps) = ytarchive_web_re().captures(url) {
        return caps.name("id").map(|m| m.as_str().to_owned());
    }
    None
}

/// Parse `https://archive.org/metadata/<identifier>` JSON into `InfoDict`.
pub fn parse_archiveorg_metadata(
    json_str_input: &str,
    fallback_id: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_str_input, "ArchiveOrg metadata")?;
    let m = root.get("metadata").unwrap_or(&root);
    let identifier = json_str(m, "identifier").unwrap_or(fallback_id).to_owned();

    let title = json_str(m, "title").unwrap_or(&identifier).to_owned();
    let description = m.get("description").and_then(|d| {
        if let Some(s) = d.as_str() {
            Some(clean_html(s))
        } else if let Some(arr) = d.as_array() {
            let joined = arr
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" ");
            (!joined.is_empty()).then(|| clean_html(&joined))
        } else {
            None
        }
    });

    let uploader = json_str(m, "uploader")
        .or_else(|| json_str(m, "adder"))
        .map(str::to_owned);

    let mut formats = Vec::new();
    let mut thumbnails = Vec::new();
    let mut duration: Option<f64> = None;

    if let Some(files) = root.get("files").and_then(Value::as_array) {
        for f in files {
            let Some(name) = json_str(f, "name") else {
                continue;
            };
            let file_url = format!("https://archive.org/download/{identifier}/{name}");
            if json_str(f, "format") == Some("Thumbnail") {
                thumbnails.push(Thumbnail {
                    id: Some(name.to_owned()),
                    url: file_url,
                    width: json_u64(f, "width").and_then(|w| u32::try_from(w).ok()),
                    height: json_u64(f, "height")
                        .or_else(|| json_u64(f, "width"))
                        .and_then(|h| u32::try_from(h).ok()),
                    ..Thumbnail::default()
                });
                continue;
            }

            let Some(ext) = determine_ext(name) else {
                continue;
            };
            if !KNOWN_MEDIA_EXTENSIONS.contains(&ext.as_str()) {
                continue;
            }
            if f.get("private").and_then(Value::as_bool) == Some(true) {
                continue;
            }

            if duration.is_none() {
                duration = json_str(f, "length").and_then(parse_duration);
            }

            let format_id = json_str(f, "format").unwrap_or(&ext).to_owned();
            let mut fmt = make_format(format_id, file_url, ext);
            fmt.format = json_str(f, "format").map(str::to_owned);
            fmt.format_note = json_str(f, "source").map(str::to_owned);
            fmt.width = json_u64(f, "width").and_then(|w| u32::try_from(w).ok());
            fmt.height = json_u64(f, "height").and_then(|h| u32::try_from(h).ok());
            fmt.filesize = json_u64(f, "size");
            fmt.protocol = Some("https".to_owned());
            fmt.source_preference = Some(if json_str(f, "source") == Some("original") {
                0
            } else {
                -1
            });
            formats.push(fmt);
        }
    }

    Ok(InfoDict {
        id: identifier.clone(),
        title,
        webpage_url: Some(format!("https://archive.org/details/{identifier}")),
        extractor: Some("ArchiveOrg".to_owned()),
        extractor_key: Some("ArchiveOrg".to_owned()),
        description,
        uploader,
        duration,
        formats,
        thumbnails,
        ..InfoDict::default()
    })
}

/// Parse `https://web.archive.org/__wb/videoinfo` JSON into `InfoDict`.
pub fn parse_youtube_web_archive(
    json_str_input: &str,
    video_id: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_str_input, "YoutubeWebArchive videoinfo")?;
    let formats_val = root.get("formats").ok_or_else(|| {
        ExtractorError::extractor("The requested video is not archived or indexed", true)
    })?;

    let mut formats = Vec::new();
    let dmux = root.get("dmux").and_then(Value::as_bool).unwrap_or(false);

    let push_fmt =
        |fmt_val: &Value, is_video_only: Option<bool>, out: &mut Vec<ytdlp_extractors::Format>| {
            let Some(raw_url) = json_str(fmt_val, "url") else {
                return;
            };
            let ext = json_str(fmt_val, "ext").unwrap_or("mp4").to_owned();
            let itag = raw_url
                .split(['?', '&'])
                .find_map(|p| p.strip_prefix("itag="))
                .unwrap_or("wayback");
            let mut fmt = make_format(
                itag,
                format!("https://web.archive.org/web/2id_/{raw_url}"),
                ext,
            );
            match is_video_only {
                Some(true) => fmt.acodec = Some("none".to_owned()),
                Some(false) => fmt.vcodec = Some("none".to_owned()),
                None => {}
            }
            out.push(fmt);
        };

    if dmux {
        if let Some(videos) = formats_val.get("video").and_then(Value::as_array) {
            for vf in videos {
                push_fmt(vf, Some(true), &mut formats);
            }
        }
        if let Some(audios) = formats_val.get("audio").and_then(Value::as_array) {
            for af in audios {
                push_fmt(af, Some(false), &mut formats);
            }
        }
    } else if let Some(arr) = formats_val.as_array() {
        for f in arr {
            push_fmt(f, None, &mut formats);
        }
    }

    if formats.is_empty() {
        return Err(ExtractorError::extractor(
            "The requested video is not archived or indexed",
            true,
        ));
    }

    Ok(InfoDict {
        id: video_id.to_owned(),
        title: json_str(&root, "title").unwrap_or(video_id).to_owned(),
        webpage_url: Some(format!("https://www.youtube.com/watch?v={video_id}")),
        extractor: Some("YoutubeWebArchive".to_owned()),
        extractor_key: Some("YoutubeWebArchive".to_owned()),
        formats,
        ..InfoDict::default()
    })
}

/// Extractor for Internet Archive (`archive.org/details/...` and `archive.org/embed/...`).
#[derive(Debug, Default, Clone, Copy)]
pub struct ArchiveOrgIE;

impl InfoExtractor for ArchiveOrgIE {
    fn ie_key(&self) -> &'static str {
        "ArchiveOrg"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_archiveorg_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let raw_id = extract_archiveorg_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let identifier = raw_id.split('/').next().unwrap_or(&raw_id);
        let payload = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "player_response_json or webpage required for ArchiveOrgIE::extract".to_owned(),
                )
            })?;
        parse_archiveorg_metadata(payload, identifier)
    }
}

/// Extractor for Wayback Machine archived YouTube videos (`web.archive.org/...` and `ytarchive:`).
#[derive(Debug, Default, Clone, Copy)]
pub struct YoutubeWebArchiveIE;

impl InfoExtractor for YoutubeWebArchiveIE {
    fn ie_key(&self) -> &'static str {
        "YoutubeWebArchive"
    }

    fn suitable(&self, url: &str) -> bool {
        extract_youtube_web_archive_id(url).is_some()
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id = extract_youtube_web_archive_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let payload = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "player_response_json or webpage required for YoutubeWebArchiveIE::extract"
                        .to_owned(),
                )
            })?;
        parse_youtube_web_archive(payload, &video_id)
    }
}
