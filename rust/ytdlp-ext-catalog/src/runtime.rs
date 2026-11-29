//! Runtime `CatalogExtractor` implementing `ytdlp_extractors::InfoExtractor`.

use std::sync::OnceLock;

use fancy_regex::Regex;
use serde_json::Value;
use url::Url;
use ytdlp_ext_bases::brightcove::{extract_brightcove_urls, parse_brightcove_metadata};
use ytdlp_ext_bases::helpers::{determine_ext, finalize_info, json_str};
use ytdlp_ext_bases::jwplatform::{extract_jwplayer_embed_urls, parse_jwplayer_data};
use ytdlp_ext_bases::kaltura::{extract_kaltura_embed_urls, parse_kaltura_video};
use ytdlp_ext_bases::theplatform::{parse_theplatform_feed, parse_theplatform_metadata};
use ytdlp_ext_bases::turner::{parse_cvp_xml, parse_ngtv_json};
use ytdlp_ext_bases::zype::{extract_zype_embed_urls, parse_zype_response};
use ytdlp_ext_bases::{
    amp::parse_amp_feed, anvato::extract_anvato_from_webpage, anvato::parse_anvato_video,
    mtv::parse_mtv_services_data, streaks::parse_streaks_api_response,
};
use ytdlp_extractors::generic::GenericIe;
use ytdlp_extractors::{ExtractionContext, ExtractorError, Format, InfoDict, InfoExtractor};

use crate::CatalogSpec;
use crate::specs_a_e::SPECS_A_E;
use crate::specs_f_l::SPECS_F_L;
use crate::specs_m_r::SPECS_M_R;
use crate::specs_s_z::SPECS_S_Z;

/// Catalog-backed `InfoExtractor` with lazy regex compilation and HTML/JSON/base-player extraction.
#[derive(Debug)]
pub struct CatalogExtractor {
    spec: &'static CatalogSpec,
    regex: OnceLock<Option<Regex>>,
}

impl CatalogExtractor {
    /// Create a new `CatalogExtractor` for the given static [`CatalogSpec`].
    pub const fn new(spec: &'static CatalogSpec) -> Self {
        Self {
            spec,
            regex: OnceLock::new(),
        }
    }

    /// Return the underlying [`CatalogSpec`].
    pub const fn spec(&self) -> &'static CatalogSpec {
        self.spec
    }

    /// Lazily compile and return the `fancy-regex` matcher for `spec.valid_url`.
    pub fn compiled_regex(&self) -> Option<&Regex> {
        self.regex
            .get_or_init(|| Regex::new(self.spec.valid_url).ok())
            .as_ref()
    }

    /// Extract the video ID from named captures (`id`, `display_id`) or fall back to URL path.
    pub fn extract_id(&self, url: &str) -> String {
        if let Some(re) = self.compiled_regex()
            && let Ok(Some(caps)) = re.captures(url)
        {
            for name in ["id", "display_id"] {
                if let Some(m) = caps.name(name) {
                    let s = m.as_str().trim();
                    if !s.is_empty() {
                        return s.to_owned();
                    }
                }
            }
        }
        fallback_id_from_url(url)
    }
}

impl InfoExtractor for CatalogExtractor {
    fn ie_key(&self) -> &'static str {
        self.spec.ie_key
    }

    fn suitable(&self, url: &str) -> bool {
        self.compiled_regex()
            .and_then(|re| re.is_match(url).ok())
            .unwrap_or(false)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        if !self.suitable(url) {
            return Err(ExtractorError::UnsupportedUrl(url.to_owned()));
        }

        let video_id = self.extract_id(url);

        // 1. If `player_response_json` (extra JSON) is provided, try base-hint or known JSON formats.
        if let Some(raw_json) = ctx.player_response_json.as_deref()
            && let Some(info) = self.try_extract_from_json(raw_json, &video_id, url, ctx)
        {
            return Ok(stamp_extractor(info, self.spec, &video_id, url));
        }

        // 2. If `webpage` is provided, inspect embedded base players, manifests, and GenericIe HTML extraction.
        if let Some(webpage) = ctx.webpage.as_deref() {
            if let Some(info) = self.try_extract_base_embeds(webpage, &video_id, url) {
                return Ok(stamp_extractor(info, self.spec, &video_id, url));
            }

            if let Ok(info) = GenericIe::new().extract(url, ctx) {
                return Ok(stamp_extractor(info, self.spec, &video_id, url));
            }

            // If webpage is XML (e.g. Turner CVP XML) or JSON, try parsing directly.
            let trimmed = webpage.trim_start();
            if trimmed.starts_with('<')
                && self.spec.base_hint == Some("TurnerBaseIE")
                && let Ok(info) = parse_cvp_xml(webpage, &ctx.response_headers)
            {
                return Ok(stamp_extractor(info, self.spec, &video_id, url));
            }
            if (trimmed.starts_with('{') || trimmed.starts_with('['))
                && let Some(info) = self.try_extract_from_json(webpage, &video_id, url, ctx)
            {
                return Ok(stamp_extractor(info, self.spec, &video_id, url));
            }
        }

        // 3. Direct media URL / Content-Type via GenericIe.
        if let Ok(info) = GenericIe::new().extract(url, ctx) {
            return Ok(stamp_extractor(info, self.spec, &video_id, url));
        }

        Err(ExtractorError::MissingField(format!(
            "webpage or player_response_json required for {} ({url})",
            self.spec.ie_key
        )))
    }
}

impl CatalogExtractor {
    fn try_extract_from_json(
        &self,
        raw_json: &str,
        video_id: &str,
        url: &str,
        ctx: &ExtractionContext,
    ) -> Option<InfoDict> {
        let val: Value = serde_json::from_str(raw_json).ok()?;

        // Dispatch by base_hint first when present.
        match self.spec.base_hint {
            Some("TurnerBaseIE") => {
                if let Ok(info) = parse_ngtv_json(&val, video_id) {
                    return Some(info);
                }
            }
            Some("ThePlatformIE") => {
                return Some(parse_theplatform_metadata(&val, video_id));
            }
            Some("ThePlatformFeedIE") => {
                if let Ok(info) = parse_theplatform_feed(&val, video_id) {
                    return Some(info);
                }
            }
            Some("StreaksBaseIE") => {
                if let Ok(info) = parse_streaks_api_response(&val, "default", video_id) {
                    return Some(info);
                }
            }
            Some("AMPIE") => {
                if let Ok(info) = parse_amp_feed(&val) {
                    return Some(info);
                }
            }
            _ => {}
        }

        // Auto-detect common player JSON shapes.
        if val.get("sources").is_some()
            && val.get("account_id").is_some()
            && let Ok(info) = parse_brightcove_metadata(&val, video_id, &ctx.response_headers)
        {
            return Some(info);
        }
        if (val.get("playlist").is_some() || val.get("mediaid").is_some())
            && let Ok(info) = parse_jwplayer_data(&val, Some(video_id))
        {
            return Some(info);
        }
        if (val.is_array() || val.get("flavorAssets").is_some() || val.get("meta").is_some())
            && let Ok(info) = parse_kaltura_video(&val, Some(video_id), None)
        {
            return Some(info);
        }
        if val.get("response").is_some()
            && let Ok(info) = parse_zype_response(&val, video_id)
        {
            return Some(info);
        }
        if (val.get("published_urls").is_some() || val.get("upload_id").is_some())
            && let Ok(info) = parse_anvato_video(&val, video_id)
        {
            return Some(info);
        }
        if val.get("feed").is_some()
            && let Ok(info) = parse_mtv_services_data(&val, None, video_id)
        {
            return Some(info);
        }

        // Generic JSON media URL extraction (e.g. `url`, `hls_url`, `mp4_url`, `stream_url`, `file`).
        extract_generic_json_media(&val, video_id, url)
    }

    fn try_extract_base_embeds(
        &self,
        webpage: &str,
        video_id: &str,
        url: &str,
    ) -> Option<InfoDict> {
        let mut embed_urls = Vec::new();
        embed_urls.extend(extract_brightcove_urls(webpage));
        embed_urls.extend(extract_jwplayer_embed_urls(webpage));
        embed_urls.extend(extract_kaltura_embed_urls(webpage));
        embed_urls.extend(extract_zype_embed_urls(webpage));
        embed_urls.extend(extract_anvato_from_webpage(webpage));

        if embed_urls.is_empty() {
            return None;
        }

        // If GenericIe also finds formats on the page, let GenericIe handle it unless none are found.
        if let Ok(mut info) = GenericIe::new().extract_from_html(url, webpage)
            && !info.formats.is_empty()
        {
            info.extra.insert(
                "embedded_players".to_owned(),
                Value::Array(embed_urls.into_iter().map(Value::String).collect()),
            );
            return Some(info);
        }

        // Otherwise record discovered embed player URLs in `formats` / `extra`.
        let formats: Vec<Format> = embed_urls
            .iter()
            .enumerate()
            .map(|(idx, u)| Format {
                format_id: format!("embed-{idx}"),
                url: u.clone(),
                ext: determine_ext(u),
                ..Format::default()
            })
            .collect();

        let mut info = InfoDict {
            id: video_id.to_owned(),
            title: video_id.to_owned(),
            webpage_url: Some(url.to_owned()),
            formats,
            ..InfoDict::default()
        };
        info.extra.insert(
            "embedded_players".to_owned(),
            Value::Array(embed_urls.into_iter().map(Value::String).collect()),
        );
        Some(info)
    }
}

fn stamp_extractor(
    mut info: InfoDict,
    spec: &'static CatalogSpec,
    video_id: &str,
    url: &str,
) -> InfoDict {
    if info.id.is_empty() {
        info.id = video_id.to_owned();
    }
    if info.title.is_empty() {
        info.title = info.id.clone();
    }
    info = finalize_info(info, spec.ie_key, url);
    info.extractor = Some(spec.ie_key.to_owned());
    info.extractor_key = Some(spec.ie_key.to_owned());
    info
}

fn extract_generic_json_media(val: &Value, video_id: &str, url: &str) -> Option<InfoDict> {
    let mut formats = Vec::new();
    for key in [
        "hls_url",
        "m3u8_url",
        "mpd_url",
        "dash_url",
        "mp4_url",
        "stream_url",
        "video_url",
        "media_url",
        "file",
        "url",
    ] {
        if let Some(u) = val.get(key).and_then(json_str)
            && (u.starts_with("http://") || u.starts_with("https://"))
        {
            let ext = determine_ext(&u);
            let protocol = if ext == "m3u8" {
                Some("m3u8_native".to_owned())
            } else if ext == "mpd" {
                Some("http_dash_segments".to_owned())
            } else {
                Some("https".to_owned())
            };
            formats.push(Format {
                format_id: key.to_owned(),
                url: u,
                ext,
                protocol,
                ..Format::default()
            });
        }
    }
    if formats.is_empty() {
        return None;
    }
    let title = val
        .get("title")
        .or_else(|| val.get("name"))
        .and_then(json_str)
        .unwrap_or_else(|| video_id.to_owned());
    let description = val.get("description").and_then(json_str);
    Some(InfoDict {
        id: video_id.to_owned(),
        title,
        description,
        webpage_url: Some(url.to_owned()),
        ext: formats.first().map(|f| f.ext.clone()),
        formats,
        ..InfoDict::default()
    })
}

fn fallback_id_from_url(raw_url: &str) -> String {
    if let Ok(parsed) = Url::parse(raw_url)
        && let Some(seg) = parsed
            .path_segments()
            .and_then(|mut s| s.rfind(|p| !p.is_empty()))
    {
        return seg.trim_end_matches(".html").to_owned();
    }
    raw_url
        .split('/')
        .rfind(|s| !s.is_empty())
        .unwrap_or("video")
        .to_owned()
}

/// Return references to all 1,348 [`CatalogSpec`] entries in deterministic order.
pub fn all_specs() -> Vec<&'static CatalogSpec> {
    let total = SPECS_A_E.len() + SPECS_F_L.len() + SPECS_M_R.len() + SPECS_S_Z.len();
    let mut specs = Vec::with_capacity(total);
    specs.extend(SPECS_A_E.iter());
    specs.extend(SPECS_F_L.iter());
    specs.extend(SPECS_M_R.iter());
    specs.extend(SPECS_S_Z.iter());
    specs
}

/// Return boxed instances of all 1,348 [`CatalogExtractor`]s implementing [`InfoExtractor`].
pub fn all_extractors() -> Vec<Box<dyn InfoExtractor>> {
    all_specs()
        .into_iter()
        .map(|spec| Box::new(CatalogExtractor::new(spec)) as Box<dyn InfoExtractor>)
        .collect()
}

static EXTRACTOR_CACHE: OnceLock<Vec<CatalogExtractor>> = OnceLock::new();

/// Find the first [`CatalogSpec`] whose `valid_url` matches `url`, using lazily compiled regexes.
pub fn find_matching_spec(url: &str) -> Option<&'static CatalogSpec> {
    let extractors = EXTRACTOR_CACHE
        .get_or_init(|| all_specs().into_iter().map(CatalogExtractor::new).collect());
    extractors
        .iter()
        .find(|ext| ext.suitable(url))
        .map(CatalogExtractor::spec)
}
