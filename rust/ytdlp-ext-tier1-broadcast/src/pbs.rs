//! PBS extractors (`pbs.py`):
//! - `PBSIE`
//! - `PBSKidsIE`

use std::sync::OnceLock;

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Value, json};
use ytdlp_extractors::{
    Chapter, ExtractionContext, ExtractorError, InfoDict, InfoExtractor, Subtitle, Thumbnail,
};

use crate::util::{
    determine_ext, extract_json_after_marker, json_f64, json_str, make_format, parse_json_value,
    push_subtitle,
};

const PBS_STATIONS: &str = concat!(
    r"(?:video|www|player)\.pbs\.org|",
    r"video\.aptv\.org|video\.gpb\.org|video\.mpbonline\.org|video\.wnpt\.org|",
    r"video\.wfsu\.org|video\.wsre\.org|video\.wtcitv\.org|video\.pba\.org|",
    r"video\.alaskapublic\.org|video\.azpbs\.org|portal\.knme\.org|video\.vegaspbs\.org|",
    r"watch\.aetn\.org|video\.ket\.org|video\.wkno\.org|video\.lpb\.org|videos\.oeta\.tv|",
    r"video\.optv\.org|watch\.wsiu\.org|video\.keet\.org|pbs\.kixe\.org|video\.kpbs\.org|",
    r"video\.kqed\.org|vids\.kvie\.org|(?:video\.|www\.)pbssocal\.org|video\.valleypbs\.org|",
    r"video\.cptv\.org|watch\.knpb\.org|video\.soptv\.org|video\.rmpbs\.org|video\.kenw\.org|",
    r"video\.kued\.org|video\.wyomingpbs\.org|video\.cpt12\.org|video\.kbyueleven\.org|",
    r"(?:video\.|www\.)thirteen\.org|video\.wgbh\.org|video\.wgby\.org|watch\.njtvonline\.org|",
    r"watch\.wliw\.org|video\.mpt\.tv|watch\.weta\.org|video\.whyy\.org|video\.wlvt\.org|",
    r"video\.wvpt\.net|video\.whut\.org|video\.wedu\.org|video\.wgcu\.org|video\.wpbt2\.org|",
    r"video\.wucftv\.org|video\.wuft\.org|watch\.wxel\.org|video\.wlrn\.org|video\.wusf\.usf\.edu|",
    r"video\.scetv\.org|video\.unctv\.org|video\.pbshawaii\.org|video\.idahoptv\.org|",
    r"video\.ksps\.org|watch\.opb\.org|watch\.nwptv\.org|video\.will\.illinois\.edu|",
    r"video\.networkknowledge\.tv|video\.wttw\.com|video\.iptv\.org|video\.ninenet\.org|",
    r"video\.wfwa\.org|video\.wfyi\.org|video\.mptv\.org|video\.wnin\.org|video\.wnit\.org|",
    r"video\.wpt\.org|video\.wvut\.org|video\.weiu\.net|video\.wqpt\.org|video\.wycc\.org|",
    r"video\.wipb\.org|video\.indianapublicmedia\.org|watch\.cetconnect\.org|video\.thinktv\.org|",
    r"video\.wbgu\.org|video\.wgvu\.org|video\.netnebraska\.org|video\.pioneer\.org|",
    r"watch\.sdpb\.org|video\.tpt\.org|watch\.ksmq\.org|watch\.kpts\.org|watch\.ktwu\.org|",
    r"watch\.easttennesseepbs\.org|video\.wcte\.tv|video\.wljt\.org|video\.wosu\.org|",
    r"video\.woub\.org|video\.wvpublic\.org|video\.wkyupbs\.org|video\.kera\.org|",
    r"video\.mpbn\.net|video\.mountainlake\.org|video\.nhptv\.org|video\.vpt\.org|video\.witf\.org|",
    r"watch\.wqed\.org|video\.wmht\.org|video\.deltabroadcasting\.org|video\.dptv\.org|",
    r"video\.wcmu\.org|video\.wkar\.org|wnmuvideo\.nmu\.edu|video\.wdse\.org|video\.wgte\.org|",
    r"video\.lptv\.org|video\.kmos\.org|watch\.montanapbs\.org|video\.krwg\.org|",
    r"video\.kacvtv\.org|video\.kcostv\.org|video\.wcny\.org|video\.wned\.org|watch\.wpbstv\.org|",
    r"video\.wskg\.org|video\.wxxi\.org|video\.wpsu\.org|on-demand\.wvia\.org|video\.wtvi\.org|",
    r"video\.westernreservepublicmedia\.org|video\.ideastream\.org|video\.kcts9\.org|",
    r"video\.basinpbs\.org|video\.houstonpbs\.org|video\.klrn\.org|video\.klru\.tv|",
    r"video\.wtjx\.org|video\.ideastations\.org|video\.kbtc\.org"
);

fn pbs_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"^https?://(?:(?:video|player)\.pbs\.org/(?:widget/)?partnerplayer/(?P<player_id>[^/?#]+)|(?:{PBS_STATIONS})/(?:(?:(?:vir|port)alplayer|video)/(?P<id>[0-9]+)(?:[?/#]|$)|(?:[^/?#]+/){{1,5}}(?P<presumptive_id>[^/?#]+?)(?:\.html)?/?(?:$|[?#])))"
        ))
        .expect("valid PBSIE regex")
    })
}

fn pbs_kids_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^https?://(?:www\.)?pbskids\.org/video/[\w-]+/(?P<id>\d+)")
            .expect("valid PBSKidsIE regex")
    })
}

/// Extract video/player/presumptive ID from a `PBSIE` URL.
pub fn extract_pbs_id(url: &str) -> Option<String> {
    let caps = pbs_re().captures(url)?;
    caps.name("id")
        .or_else(|| caps.name("player_id"))
        .or_else(|| caps.name("presumptive_id"))
        .map(|m| m.as_str().to_owned())
}

/// Extract video ID from a `PBSKidsIE` URL.
pub fn extract_pbs_kids_id(url: &str) -> Option<String> {
    pbs_kids_re()
        .captures(url)?
        .name("id")
        .map(|m| m.as_str().to_owned())
}

/// Parse PBS player `video_info` JSON into [`InfoDict`].
pub fn parse_pbs_video_json(
    json_input: &str,
    fallback_id: &str,
) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_input, "PBS video JSON")?;
    let id = json_str(&root, "id").unwrap_or(fallback_id).to_owned();
    let title = json_str(&root, "title").unwrap_or(&id).to_owned();

    let mut formats = Vec::new();
    for key in ["recommended_encoding", "alternate_encoding"] {
        if let Some(enc) = root.get(key)
            && let Some(u) = json_str(enc, "url")
        {
            let ext = determine_ext(u).unwrap_or_else(|| "mp4".to_owned());
            let mut fmt = make_format(json_str(enc, "eeid").unwrap_or(key), u, ext.clone());
            if ext == "m3u8" {
                fmt.protocol = Some("m3u8_native".to_owned());
            }
            formats.push(fmt);
        }
    }
    if let Some(encodings) = root.get("encodings").and_then(Value::as_array) {
        for (idx, enc) in encodings.iter().enumerate() {
            if let Some(u) = enc.as_str() {
                let ext = determine_ext(u).unwrap_or_else(|| "mp4".to_owned());
                formats.push(make_format(format!("encoding-{idx}"), u, ext));
            }
        }
    }

    let mut subtitles: IndexMap<String, Vec<Subtitle>> = IndexMap::new();
    if let Some(cc) = root.get("cc").and_then(Value::as_object) {
        for (lang_or_fmt, val) in cc {
            if let Some(u) = val.as_str() {
                let ext = determine_ext(u).unwrap_or_else(|| "vtt".to_owned());
                push_subtitle(
                    &mut subtitles,
                    "en",
                    Subtitle {
                        url: Some(u.to_owned()),
                        ext,
                        name: Some(lang_or_fmt.clone()),
                        ..Subtitle::default()
                    },
                );
            }
        }
    }

    let mut thumbnails = Vec::new();
    if let Some(img) = json_str(&root, "image_url") {
        thumbnails.push(Thumbnail {
            url: img.to_owned(),
            ..Thumbnail::default()
        });
    }

    let mut chapters = Vec::new();
    if let Some(ch_arr) = root.get("chapters").and_then(Value::as_array) {
        for ch in ch_arr {
            if let Some(start_ms) = json_f64(ch, "start_time") {
                let dur_ms = json_f64(ch, "duration").unwrap_or(0.0);
                chapters.push(Chapter {
                    start_time: start_ms / 1000.0,
                    end_time: (start_ms + dur_ms) / 1000.0,
                    title: json_str(ch, "title").map(str::to_owned),
                });
            }
        }
    }

    Ok(InfoDict {
        id,
        title,
        extractor: Some("PBS".to_owned()),
        extractor_key: Some("PBS".to_owned()),
        description: json_str(&root, "description").map(str::to_owned),
        duration: json_f64(&root, "duration"),
        formats,
        subtitles,
        thumbnails,
        chapters,
        ..InfoDict::default()
    })
}

/// Parse PBS Kids `window._PBS_KIDS_DEEPLINK` JSON into [`InfoDict`].
pub fn parse_pbs_kids_json(json_input: &str, video_id: &str) -> Result<InfoDict, ExtractorError> {
    let root = parse_json_value(json_input, "PBSKids deeplink JSON")?;
    let video_obj = root
        .get("video_obj")
        .ok_or_else(|| ExtractorError::MissingField("video_obj".to_owned()))?;

    let mut formats = Vec::new();
    if let Some(uri) = json_str(video_obj, "URI") {
        let ext = determine_ext(uri).unwrap_or_else(|| "mp4".to_owned());
        let mut fmt = make_format("hls", uri, ext.clone());
        if ext == "m3u8" {
            fmt.protocol = Some("m3u8_native".to_owned());
        }
        formats.push(fmt);
    }

    let mut categories = Vec::new();
    if let Some(vtype) = json_str(video_obj, "video_type") {
        categories.push(vtype.to_owned());
    }

    let mut extra = IndexMap::new();
    if let Some(series) = json_str(video_obj, "program_title") {
        extra.insert("series".to_owned(), json!(series));
    }

    Ok(InfoDict {
        id: video_id.to_owned(),
        title: json_str(video_obj, "title").unwrap_or(video_id).to_owned(),
        extractor: Some("PBSKids".to_owned()),
        extractor_key: Some("PBSKids".to_owned()),
        description: json_str(video_obj, "description").map(str::to_owned),
        channel: json_str(&root, "show_slug").map(str::to_owned),
        duration: json_f64(video_obj, "duration"),
        categories,
        formats,
        extra,
        ..InfoDict::default()
    })
}

/// `PBSIE` extractor.
pub struct PBSIE;

impl InfoExtractor for PBSIE {
    fn ie_key(&self) -> &'static str {
        "PBS"
    }

    fn suitable(&self, url: &str) -> bool {
        pbs_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id =
            extract_pbs_id(url).ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        let json_body = ctx
            .player_response_json
            .as_deref()
            .or(ctx.webpage.as_deref())
            .ok_or_else(|| {
                ExtractorError::MissingField(
                    "PBSIE requires player_response_json or webpage".to_owned(),
                )
            })?;
        let mut info = parse_pbs_video_json(json_body, &video_id)?;
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}

/// `PBSKidsIE` extractor.
pub struct PBSKidsIE;

impl InfoExtractor for PBSKidsIE {
    fn ie_key(&self) -> &'static str {
        "PBSKids"
    }

    fn suitable(&self, url: &str) -> bool {
        pbs_kids_re().is_match(url)
    }

    fn extract(&self, url: &str, ctx: &ExtractionContext) -> Result<InfoDict, ExtractorError> {
        let video_id = extract_pbs_kids_id(url)
            .ok_or_else(|| ExtractorError::UnsupportedUrl(url.to_owned()))?;
        if let Some(json_body) = ctx.player_response_json.as_deref() {
            let mut info = parse_pbs_kids_json(json_body, &video_id)?;
            info.webpage_url = Some(url.to_owned());
            return Ok(info);
        }
        let html = ctx.webpage.as_deref().ok_or_else(|| {
            ExtractorError::MissingField(
                "PBSKidsIE requires webpage or player_response_json".to_owned(),
            )
        })?;
        static MARKER_RE: OnceLock<Regex> = OnceLock::new();
        let re = MARKER_RE.get_or_init(|| {
            Regex::new(r"window\._PBS_KIDS_DEEPLINK\s*=").expect("valid PBSKids marker regex")
        });
        let json_slice = extract_json_after_marker(html, re)
            .ok_or_else(|| ExtractorError::MissingField("window._PBS_KIDS_DEEPLINK".to_owned()))?;
        let mut info = parse_pbs_kids_json(json_slice, &video_id)?;
        info.webpage_url = Some(url.to_owned());
        Ok(info)
    }
}
