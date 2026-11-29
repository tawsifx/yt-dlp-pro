//! Native `YoutubeDl` orchestrator wiring `ytdlp-utils`, `ytdlp-net`, and `ytdlp-extractors`.

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use regex::Regex;
use tokio::runtime::Runtime;
use tokio::sync::Mutex;
use url::Url;
use ytdlp_extractors::youtube::client::InnertubeClient;
use ytdlp_extractors::youtube::{
    JsChallengeDirector, JsChallengeInput, JsChallengeRequest, JsChallengeType, PlayerSource,
    PoTokenContext, PoTokenRequest, VENDORED_EJS_HASHES, VENDORED_EJS_VERSION, append_pot_param,
    apply_signature, extract_n_param, extract_player_js_url, extract_sts_from_html,
    extract_sts_from_player_js, extract_visitor_data, replace_n_param, sha3_512_hex,
    verify_sha3_512,
};
use ytdlp_extractors::{
    ExtractionContext, Format, FormatSelector, FormatSort, GenericIe, InfoDict, InfoExtractor,
    YoutubeIe,
};
use ytdlp_net::downloader::{
    DashDownloader, DownloadOptions, FileDownloader, HlsDownloader, HttpDownloader,
    ProgressCallback,
};
use ytdlp_net::networking::reqwest_handler::ReqwestConfig;
use ytdlp_net::networking::{CookieJar, Request, RequestDirector, ReqwestHandler};
use ytdlp_net::postprocessor::{
    FFmpegPostProcessor, MediaInfo, MergeStream, MetadataPostProcessor, PostProcessor,
    XAttrPostProcessor,
};
use ytdlp_utils::cache::{Cache, CacheDir};
use ytdlp_utils::outtmpl::Outtmpl;

use crate::cli_ops;
use crate::optparse::EngineOptions;
use crate::youtube_pot::YoutubePotResolver;

const DEFAULT_OUTTMPL: &str = "%(title)s [%(id)s].%(ext)s";
const DEFAULT_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

/// Outcome of running the native `YoutubeDl` engine.
#[derive(Debug, PartialEq, Eq)]
pub enum EngineOutcome {
    /// Completed natively; exit with this code.
    Exit(u8),
}

static HAND_PORTED_EXTRACTORS: LazyLock<Vec<Box<dyn InfoExtractor>>> = LazyLock::new(|| {
    let mut exts = Vec::with_capacity(177);
    // Wave 4 (71 extractors)
    exts.extend(ytdlp_ext_social::all_extractors());
    exts.extend(ytdlp_ext_streaming::all_extractors());
    exts.extend(ytdlp_ext_media::all_extractors());
    exts.extend(ytdlp_ext_bases::all_extractors());
    // Wave 5 (106 extractors)
    exts.extend(ytdlp_ext_tier1_video::all_extractors());
    exts.extend(ytdlp_ext_tier1_social2::all_extractors());
    exts.extend(ytdlp_ext_tier1_broadcast::all_extractors());
    exts.extend(ytdlp_ext_tier1_asia_audio::all_extractors());
    exts
});

static CATALOG_EXTRACTORS: LazyLock<Vec<Box<dyn InfoExtractor>>> =
    LazyLock::new(ytdlp_ext_catalog::all_extractors);

pub(crate) enum RouteKind {
    Youtube,
    HandPorted(usize),
    Catalog(usize),
    Generic,
    Unsupported(String),
}

pub(crate) fn classify_url(raw_url: &str) -> RouteKind {
    let normalized = if raw_url.starts_with("//") {
        format!("https:{raw_url}")
    } else {
        raw_url.to_string()
    };
    let Ok(parsed) = Url::parse(&normalized) else {
        return RouteKind::Unsupported(format!("'{raw_url}' is not a valid URL"));
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return RouteKind::Unsupported(format!("Unsupported URL scheme: \"{}\"", parsed.scheme()));
    }
    if parsed.host_str().is_none() {
        return RouteKind::Unsupported(format!("'{raw_url}' is missing a host"));
    }

    if YoutubeIe::new().suitable(&normalized) {
        return RouteKind::Youtube;
    }
    if let Some(idx) = HAND_PORTED_EXTRACTORS
        .iter()
        .position(|ie| ie.suitable(&normalized))
    {
        return RouteKind::HandPorted(idx);
    }
    if let Some(idx) = CATALOG_EXTRACTORS
        .iter()
        .position(|ie| ie.suitable(&normalized))
    {
        return RouteKind::Catalog(idx);
    }
    RouteKind::Generic
}

/// Native `YoutubeDl` orchestrator.
pub struct YoutubeDl {
    opts: EngineOptions,
    director: Arc<RequestDirector>,
    pot_resolver: YoutubePotResolver,
    jsc_director: JsChallengeDirector,
    cache: Cache,
    player_js_cache: Mutex<HashMap<String, String>>,
    preprocessed_cache: Mutex<HashMap<String, String>>,
}

impl YoutubeDl {
    /// Creates a new `YoutubeDl` instance configured from CLI options.
    pub fn new(opts: EngineOptions) -> Result<Self, String> {
        let mut config = ReqwestConfig {
            verify_tls: !opts.no_check_certificate,
            ..ReqwestConfig::default()
        };
        if let Some(ms) = opts.socket_timeout_ms {
            config.timeout = Duration::from_millis(ms.max(1));
        }
        if let Some(ref sa) = opts.source_address
            && let Ok(ip) = sa.parse::<IpAddr>()
        {
            config.source_address = Some(ip);
        }
        if let Some(ref proxy) = opts.proxy {
            config.proxies.insert("http".to_owned(), proxy.clone());
            config.proxies.insert("https".to_owned(), proxy.clone());
            config.proxies.insert("all".to_owned(), proxy.clone());
        }
        let ua_str = opts.user_agent.as_deref().unwrap_or(DEFAULT_USER_AGENT);
        if let Ok(ua) = http::HeaderValue::from_str(ua_str) {
            config.default_headers.insert(http::header::USER_AGENT, ua);
        }
        if let Some(ref referer) = opts.referer
            && let Ok(ref_val) = http::HeaderValue::from_str(referer)
        {
            config
                .default_headers
                .insert(http::header::REFERER, ref_val);
        }
        if let Some(ref xff) = opts.xff
            && xff != "never"
            && xff != "default"
            && let Ok(xff_val) = http::HeaderValue::from_str(xff)
            && let Ok(hdr_name) = http::header::HeaderName::from_bytes(b"x-forwarded-for")
        {
            config.default_headers.insert(hdr_name, xff_val);
        }
        for (k, v) in &opts.headers {
            if let (Ok(name), Ok(val)) = (
                http::header::HeaderName::from_bytes(k.as_bytes()),
                http::header::HeaderValue::from_str(v),
            ) {
                config.default_headers.insert(name, val);
            }
        }

        let mut handler = ReqwestHandler::new(config);
        if let Some(cookie_path) = opts.cookiefile.as_deref() {
            let mut jar = CookieJar::new();
            jar.load(Path::new(cookie_path))
                .map_err(|e| format!("Failed to load cookies from {cookie_path}: {e}"))?;
            handler = handler.with_cookie_jar(jar);
        }

        let mut director = RequestDirector::new();
        director.add_handler(Arc::new(handler));
        let director = Arc::new(director);
        let pot_resolver = YoutubePotResolver::from_engine_options(&opts, Arc::clone(&director));
        let jsc_director = JsChallengeDirector::from_runtime_specs(&opts.js_runtimes);
        let cache = if opts.no_cache_dir {
            Cache::new(CacheDir::Disabled)
        } else if let Some(ref dir) = opts.cache_dir {
            Cache::new(CacheDir::Path(PathBuf::from(dir)))
        } else {
            Cache::new(CacheDir::Default)
        };

        Ok(Self {
            opts,
            director,
            pot_resolver,
            jsc_director,
            cache,
            player_js_cache: Mutex::new(HashMap::new()),
            preprocessed_cache: Mutex::new(HashMap::new()),
        })
    }

    fn log_info(&self, msg: &str) {
        let suppress = self.opts.quiet
            || self.opts.dump_json
            || self.opts.get_title
            || self.opts.get_id
            || self.opts.get_url
            || self.opts.get_filename;
        if !suppress {
            println!("{msg}");
        }
    }

    async fn extract_generic(&self, url: &str) -> Result<InfoDict, String> {
        let ie = GenericIe::new();
        let id = generic_id(url);
        self.log_info(&format!("[generic] Extracting URL: {url}"));

        // Fast path: direct media extension (e.g. .mp4, .webm, .mp3) — avoid buffering body.
        if let Some(fmt) = ie.detect_direct_media(url, None)
            && !matches!(
                fmt.protocol.as_deref(),
                Some("m3u8_native") | Some("http_dash_segments")
            )
        {
            return Ok(direct_media_info(url, &id, fmt));
        }

        self.log_info(&format!("[generic] {id}: Downloading webpage"));

        // Try HEAD first if URL has no manifest extension, so direct media streams with
        // non-media URLs aren't buffered into memory.
        if let Ok(head_req) = Request::head(url)
            && let Ok(head_resp) = self.director.send(&head_req).await
        {
            let ct = head_resp
                .headers
                .get(http::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            if let Some(ref ct_str) = ct
                && let Some(fmt) = ie.detect_direct_media(url, Some(ct_str))
                && !matches!(
                    fmt.protocol.as_deref(),
                    Some("m3u8_native") | Some("http_dash_segments")
                )
            {
                return Ok(direct_media_info(url, &id, fmt));
            }
        }

        let req = Request::get(url).map_err(|e| format!("Invalid URL {url}: {e}"))?;
        let mut req = req;
        if let Some(host) = Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            && let Some((user, pass)) = self
                .opts
                .username
                .clone()
                .zip(self.opts.password.clone())
                .or_else(|| {
                    self.opts
                        .netrc
                        .then(|| cli_ops::load_netrc(self.opts.netrc_location.as_deref(), &host))
                        .flatten()
                })
        {
            let _ = (&mut req, user, pass);
        }
        let resp = self
            .director
            .send(&req)
            .await
            .map_err(|e| format!("Unable to download webpage: {e}"))?;

        let content_type = resp
            .headers
            .get(http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);

        if let Some(ref ct_str) = content_type
            && let Some(fmt) = ie.detect_direct_media(url, Some(ct_str))
            && !matches!(
                fmt.protocol.as_deref(),
                Some("m3u8_native") | Some("http_dash_segments")
            )
        {
            return Ok(direct_media_info(url, &id, fmt));
        }

        let body = resp
            .text()
            .await
            .map_err(|e| format!("Failed to read response body: {e}"))?;

        let ctx = ExtractionContext {
            webpage: Some(body),
            content_type,
            ..ExtractionContext::default()
        };
        ie.extract(url, &ctx).map_err(|e| format!("[generic] {e}"))
    }

    fn selected_innertube_clients(&self) -> Vec<InnertubeClient> {
        const DEFAULT_CLIENTS: &[InnertubeClient] = &[
            InnertubeClient::IosProducer,
            InnertubeClient::AndroidVr,
            InnertubeClient::Web,
            InnertubeClient::Tv,
            InnertubeClient::Mweb,
            InnertubeClient::Android,
            InnertubeClient::Ios,
        ];

        let custom: Vec<InnertubeClient> = self
            .opts
            .extractor_args
            .get("youtube")
            .and_then(|m| m.get("player_client"))
            .map(|keys| {
                keys.iter()
                    .filter_map(|k| InnertubeClient::from_key(k))
                    .collect()
            })
            .unwrap_or_default();

        if custom.is_empty() {
            DEFAULT_CLIENTS.to_vec()
        } else {
            custom
        }
    }

    async fn fetch_watch_html(&self, video_id: &str) -> Option<String> {
        self.log_info(&format!("[youtube] {video_id}: Downloading webpage"));
        let watch_url =
            format!("https://www.youtube.com/watch?v={video_id}&bpctr=9999999999&has_verified=1");
        let req = Request::get(&watch_url).ok()?;
        let resp = self.director.send(&req).await.ok()?;
        resp.text().await.ok()
    }

    async fn fetch_player_js(&self, js_url: &str) -> Option<String> {
        {
            let guard = self.player_js_cache.lock().await;
            if let Some(cached) = guard.get(js_url) {
                return Some(cached.clone());
            }
        }

        let req = Request::get(js_url).ok()?;
        let resp = self.director.send(&req).await.ok()?;
        if resp.status != 200 {
            return None;
        }
        let body = resp.text().await.ok()?;
        let mut guard = self.player_js_cache.lock().await;
        guard.insert(js_url.to_owned(), body.clone());
        Some(body)
    }

    async fn resolve_ejs_director(&self) -> JsChallengeDirector {
        let mut director = self.jsc_director.clone();
        if !self
            .opts
            .remote_components
            .iter()
            .any(|c| c.eq_ignore_ascii_case("ejs:github"))
        {
            return director;
        }

        let Some(lib_hash) = VENDORED_EJS_HASHES
            .iter()
            .find(|(name, _)| *name == "yt.solver.lib.min.js")
            .map(|(_, h)| *h)
        else {
            return director;
        };
        let Some(core_hash) = VENDORED_EJS_HASHES
            .iter()
            .find(|(name, _)| *name == "yt.solver.core.min.js")
            .map(|(_, h)| *h)
        else {
            return director;
        };

        let lib_key = format!("ejs:lib:{VENDORED_EJS_VERSION}");
        let core_key = format!("ejs:core:{VENDORED_EJS_VERSION}");

        let lib_js = self
            .fetch_or_load_ejs_asset(&lib_key, "yt.solver.lib.min.js", lib_hash)
            .await;
        let core_js = self
            .fetch_or_load_ejs_asset(&core_key, "yt.solver.core.min.js", core_hash)
            .await;

        if let (Some(lib), Some(core)) = (lib_js, core_js) {
            director = director.with_ejs_bundle(lib, core);
        }
        director
    }

    async fn fetch_or_load_ejs_asset(
        &self,
        cache_key: &str,
        filename: &str,
        expected_hash: &str,
    ) -> Option<String> {
        if let Some(cached) = self
            .cache
            .load("challenge-solver", cache_key, None)
            .and_then(|v| v.as_str().map(str::to_owned))
            && verify_sha3_512(cached.as_bytes(), expected_hash).is_ok()
        {
            return Some(cached);
        }

        let url = format!(
            "https://github.com/yt-dlp/ejs/releases/download/{VENDORED_EJS_VERSION}/{filename}"
        );
        self.log_info(&format!(
            "[youtube] Downloading EJS solver script from {url}"
        ));
        let req = Request::get(&url).ok()?;
        let resp = self.director.send(&req).await.ok()?;
        if resp.status != 200 {
            return None;
        }
        let body = resp.text().await.ok()?;
        if verify_sha3_512(body.as_bytes(), expected_hash).is_err() {
            self.log_info(&format!(
                "[youtube] WARNING: SHA3-512 mismatch on remote {filename}; falling back to bundled script"
            ));
            return None;
        }
        let _ = self.cache.store(
            "challenge-solver",
            cache_key,
            &serde_json::Value::String(body.clone()),
        );
        Some(body)
    }

    fn preprocessed_cache_key(js_url: &str) -> String {
        let digest = sha3_512_hex(js_url.as_bytes());
        let short = &digest[..32.min(digest.len())];
        format!("player:{VENDORED_EJS_VERSION}:{short}")
    }

    async fn load_preprocessed_player(&self, js_url: &str) -> Option<String> {
        let key = Self::preprocessed_cache_key(js_url);
        {
            let guard = self.preprocessed_cache.lock().await;
            if let Some(pp) = guard.get(&key) {
                return Some(pp.clone());
            }
        }
        let pp = self
            .cache
            .load("challenge-solver", &key, None)
            .and_then(|v| v.as_str().map(str::to_owned))?;
        let mut guard = self.preprocessed_cache.lock().await;
        guard.insert(key, pp.clone());
        Some(pp)
    }

    async fn store_preprocessed_player(&self, js_url: &str, preprocessed: &str) {
        let key = Self::preprocessed_cache_key(js_url);
        {
            let mut guard = self.preprocessed_cache.lock().await;
            guard.insert(key.clone(), preprocessed.to_owned());
        }
        let _ = self.cache.store(
            "challenge-solver",
            &key,
            &serde_json::Value::String(preprocessed.to_owned()),
        );
    }

    async fn ensure_watch_context(
        &self,
        video_id: &str,
        watch_html: &mut Option<String>,
        player_js_url: &mut Option<String>,
        visitor_data: &mut Option<String>,
        sts: &mut Option<u64>,
        resolve_sts_from_js: bool,
    ) {
        if watch_html.is_none() && (player_js_url.is_none() || sts.is_none()) {
            *watch_html = self.fetch_watch_html(video_id).await;
        }
        if let Some(ref html) = *watch_html {
            if player_js_url.is_none() {
                *player_js_url = extract_player_js_url(html);
            }
            if visitor_data.is_none() {
                *visitor_data = extract_visitor_data(html);
            }
            if sts.is_none() {
                *sts = extract_sts_from_html(html);
            }
        }
        if resolve_sts_from_js
            && sts.is_none()
            && let Some(ref js_url) = *player_js_url
            && let Some(player_js) = self.fetch_player_js(js_url).await
        {
            *sts = extract_sts_from_player_js(&player_js);
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn finalize_youtube_formats(
        &self,
        video_id: &str,
        client: InnertubeClient,
        info: &mut InfoDict,
        watch_html: &mut Option<String>,
        player_js_url: &mut Option<String>,
        visitor_data: &mut Option<String>,
        sts: &mut Option<u64>,
    ) {
        let cfg = client.config();
        let needs_sig = info.formats.iter().any(|f| f.cipher_s.is_some());
        let needs_n = info
            .formats
            .iter()
            .any(|f| extract_n_param(&f.url).is_some());

        if needs_sig || (needs_n && cfg.require_js_player) {
            self.ensure_watch_context(
                video_id,
                watch_html,
                player_js_url,
                visitor_data,
                sts,
                false,
            )
            .await;

            if let Some(ref js_url) = *player_js_url {
                let mut sig_challenges: Vec<String> = Vec::new();
                let mut n_challenges: Vec<String> = Vec::new();
                for fmt in &info.formats {
                    if let Some(ref s) = fmt.cipher_s
                        && !sig_challenges.contains(s)
                    {
                        sig_challenges.push(s.clone());
                    }
                    if let Some(n) = extract_n_param(&fmt.url)
                        && !n_challenges.contains(&n)
                    {
                        n_challenges.push(n);
                    }
                }

                let mut reqs = Vec::new();
                if !sig_challenges.is_empty() {
                    reqs.push(JsChallengeRequest {
                        challenge_type: JsChallengeType::Sig,
                        input: JsChallengeInput {
                            player_url: js_url.clone(),
                            challenges: sig_challenges,
                        },
                        video_id: Some(video_id.to_owned()),
                    });
                }
                if !n_challenges.is_empty() {
                    reqs.push(JsChallengeRequest {
                        challenge_type: JsChallengeType::N,
                        input: JsChallengeInput {
                            player_url: js_url.clone(),
                            challenges: n_challenges,
                        },
                        video_id: Some(video_id.to_owned()),
                    });
                }

                if !reqs.is_empty() {
                    let director = self.resolve_ejs_director().await;
                    let mut solve_outcome = None;

                    if let Some(cached_pp) = self.load_preprocessed_player(js_url).await {
                        let d = director.clone();
                        let r = reqs.clone();
                        if let Ok(Ok(res)) = tokio::task::spawn_blocking(move || {
                            d.solve_with_source(PlayerSource::Preprocessed(&cached_pp), &r)
                        })
                        .await
                            && !res.responses.is_empty()
                            && res.responses.iter().all(|x| x.response.is_some())
                        {
                            solve_outcome = Some(res);
                        }
                    }

                    if solve_outcome.is_none()
                        && let Some(player_js) = self.fetch_player_js(js_url).await
                    {
                        let d = director;
                        let r = reqs;
                        match tokio::task::spawn_blocking(move || {
                            d.solve_with_source(PlayerSource::Raw(&player_js), &r)
                        })
                        .await
                        {
                            Ok(Ok(res)) => {
                                if let Some(ref pp) = res.preprocessed_player {
                                    self.store_preprocessed_player(js_url, pp).await;
                                }
                                solve_outcome = Some(res);
                            }
                            Ok(Err(e)) => {
                                self.log_info(&format!(
                                    "[youtube] {video_id}: JS challenge solver failed: {e}"
                                ));
                            }
                            Err(e) => {
                                self.log_info(&format!(
                                    "[youtube] {video_id}: JS challenge task failed: {e}"
                                ));
                            }
                        }
                    }

                    if let Some(solved_batch) = solve_outcome {
                        let mut sig_map: HashMap<String, String> = HashMap::new();
                        let mut n_map: HashMap<String, String> = HashMap::new();
                        for r in solved_batch.responses {
                            if let Some(solved) = r.response {
                                match solved.challenge_type {
                                    JsChallengeType::Sig => {
                                        sig_map.extend(solved.output.results);
                                    }
                                    JsChallengeType::N => {
                                        n_map.extend(solved.output.results);
                                    }
                                }
                            } else if let Some(err) = r.error {
                                self.log_info(&format!(
                                    "[youtube] {video_id}: {:?} challenge failed: {err}",
                                    r.request.challenge_type
                                ));
                            }
                        }

                        for fmt in &mut info.formats {
                            if let Some(ref raw_s) = fmt.cipher_s
                                && let Some(deciphered) = sig_map.get(raw_s)
                            {
                                fmt.url =
                                    apply_signature(&fmt.url, fmt.cipher_sp.as_deref(), deciphered);
                                fmt.cipher_s = None;
                                fmt.cipher_sp = None;
                            }
                            if let Some(raw_n) = extract_n_param(&fmt.url)
                                && let Some(solved_n) = n_map.get(&raw_n)
                            {
                                fmt.url = replace_n_param(&fmt.url, solved_n);
                            }
                        }
                    }
                }
            }
        }

        // Never leave undeciphered signatureCipher URLs in output (they fail with HTTP 403).
        info.formats
            .retain(|f| !f.url.is_empty() && f.cipher_s.is_none());

        if !info.formats.is_empty() {
            let mut gvs_req = PoTokenRequest::new(PoTokenContext::Gvs, cfg.to_context_json());
            gvs_req.video_id = Some(video_id.to_owned());
            gvs_req.visitor_data = visitor_data.clone();
            gvs_req.innertube_host = Some(cfg.innertube_host.to_owned());
            if let Some(gvs_pot) = self.pot_resolver.resolve(&gvs_req).await {
                for fmt in &mut info.formats {
                    if fmt.url.contains("googlevideo.com") {
                        fmt.url = append_pot_param(&fmt.url, &gvs_pot.po_token);
                    }
                }
            }
        }
    }

    async fn extract_youtube(&self, url: &str) -> Result<InfoDict, String> {
        let ie = YoutubeIe::new();
        let video_id = ytdlp_extractors::youtube::extract_video_id(url)
            .ok_or_else(|| format!("Unsupported YouTube URL: {url}"))?;

        self.log_info(&format!("[youtube] Extracting URL: {url}"));

        let mut primary_info: Option<InfoDict> = None;
        let mut watch_html: Option<String> = None;
        let mut player_js_url: Option<String> = None;
        let mut visitor_data: Option<String> = None;
        let mut sts: Option<u64> = None;

        for client in self.selected_innertube_clients() {
            let cfg = client.config();
            if cfg.require_js_player {
                self.ensure_watch_context(
                    &video_id,
                    &mut watch_html,
                    &mut player_js_url,
                    &mut visitor_data,
                    &mut sts,
                    true,
                )
                .await;
            }

            self.log_info(&format!(
                "[youtube] {video_id}: Downloading {} player API JSON",
                cfg.key
            ));
            let api_url = format!(
                "https://{}/youtubei/v1/player?prettyPrint=false",
                cfg.innertube_host
            );

            let mut context_json = cfg.to_context_json();
            if let Some(ref vd) = visitor_data
                && let Some(c_obj) = context_json
                    .get_mut("client")
                    .and_then(serde_json::Value::as_object_mut)
            {
                c_obj.insert(
                    "visitorData".to_owned(),
                    serde_json::Value::String(vd.clone()),
                );
            }

            let mut player_pot_req =
                PoTokenRequest::new(PoTokenContext::Player, context_json.clone());
            player_pot_req.video_id = Some(video_id.clone());
            player_pot_req.visitor_data = visitor_data.clone();
            player_pot_req.innertube_host = Some(cfg.innertube_host.to_owned());
            let player_pot = self.pot_resolver.resolve(&player_pot_req).await;

            let payload = build_innertube_player_payload(
                context_json,
                &video_id,
                sts,
                cfg.require_js_player,
                player_pot.as_ref().map(|p| p.po_token.as_str()),
            );

            let Ok(body_bytes) = serde_json::to_vec(&payload) else {
                continue;
            };
            let Ok(mut req) = Request::post(api_url, body_bytes) else {
                continue;
            };
            if let Ok(ct) = http::HeaderValue::from_str("application/json") {
                req.headers.insert(http::header::CONTENT_TYPE, ct);
            }
            if let Some(ua) = cfg.user_agent
                && let Ok(ua_val) = http::HeaderValue::from_str(ua)
            {
                req.headers.insert(http::header::USER_AGENT, ua_val);
            }
            if let Ok(cid_val) = http::HeaderValue::from_str(&cfg.client_id.to_string())
                && let Ok(hdr_name) = http::header::HeaderName::from_bytes(b"x-youtube-client-name")
            {
                req.headers.insert(hdr_name, cid_val);
            }
            if let Ok(cver_val) = http::HeaderValue::from_str(cfg.client_version)
                && let Ok(hdr_name) =
                    http::header::HeaderName::from_bytes(b"x-youtube-client-version")
            {
                req.headers.insert(hdr_name, cver_val);
            }
            if let Some(ref vd) = visitor_data
                && let Ok(vd_val) = http::HeaderValue::from_str(vd)
                && let Ok(hdr_name) = http::header::HeaderName::from_bytes(b"x-goog-visitor-id")
            {
                req.headers.insert(hdr_name, vd_val);
            }
            if let Ok(resp) = self.director.send(&req).await
                && let Ok(pr_json) = resp.text().await
            {
                if visitor_data.is_none() {
                    visitor_data = extract_visitor_data(&pr_json);
                }
                let ctx = ExtractionContext::with_player_response(pr_json);
                match ie.extract(url, &ctx) {
                    Ok(mut info) => {
                        self.finalize_youtube_formats(
                            &video_id,
                            client,
                            &mut info,
                            &mut watch_html,
                            &mut player_js_url,
                            &mut visitor_data,
                            &mut sts,
                        )
                        .await;
                        if !info.formats.is_empty() {
                            if let Some(ua) = cfg.user_agent {
                                for fmt in &mut info.formats {
                                    fmt.http_headers
                                        .entry("User-Agent".to_string())
                                        .or_insert_with(|| ua.to_string());
                                }
                            }
                            primary_info = Some(info);
                            break;
                        }
                    }
                    Err(e) => {
                        self.log_info(&format!(
                            "[youtube] {video_id}: {} client unavailable ({e})",
                            cfg.key
                        ));
                    }
                }
            }
        }

        // Fetch the watch page either to enrich missing metadata (upload_date, categories,
        // captions, chapters) or as a last-resort fallback for formats.
        let needs_watch_page = primary_info.as_ref().is_none_or(|info| {
            info.upload_date.is_none()
                || info.categories.is_empty()
                || info.chapters.is_empty()
                || info.subtitles.is_empty()
        });

        if needs_watch_page {
            if watch_html.is_none() {
                watch_html = self.fetch_watch_html(&video_id).await;
            }
            if let Some(html) = watch_html.take() {
                if player_js_url.is_none() {
                    player_js_url = extract_player_js_url(&html);
                }
                if visitor_data.is_none() {
                    visitor_data = extract_visitor_data(&html);
                }
                if sts.is_none() {
                    sts = extract_sts_from_html(&html);
                }
                let ctx = ExtractionContext::with_webpage(html);
                if let Ok(mut watch_info) = ie.extract(url, &ctx) {
                    if let Some(ref mut info) = primary_info {
                        merge_youtube_metadata(info, watch_info);
                    } else {
                        self.finalize_youtube_formats(
                            &video_id,
                            InnertubeClient::Web,
                            &mut watch_info,
                            &mut watch_html,
                            &mut player_js_url,
                            &mut visitor_data,
                            &mut sts,
                        )
                        .await;
                        if !watch_info.formats.is_empty() {
                            primary_info = Some(watch_info);
                        }
                    }
                }
            }
        }

        primary_info.ok_or_else(|| {
            format!("[youtube] {video_id}: Unable to extract playable video formats")
        })
    }

    async fn extract_native_ie(
        &self,
        url: &str,
        ie: &dyn InfoExtractor,
    ) -> Result<InfoDict, String> {
        let key = ie.ie_key();
        self.log_info(&format!("[{key}] Extracting URL: {url}"));
        self.log_info(&format!("[{key}] Downloading webpage"));

        let req = Request::get(url).map_err(|e| format!("Invalid URL {url}: {e}"))?;
        let mut req = req;
        if let Some(host) = Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_string))
            && let Some((user, pass)) = self
                .opts
                .username
                .clone()
                .zip(self.opts.password.clone())
                .or_else(|| {
                    self.opts
                        .netrc
                        .then(|| cli_ops::load_netrc(self.opts.netrc_location.as_deref(), &host))
                        .flatten()
                })
        {
            let _ = (&mut req, user, pass);
        }
        let resp = self
            .director
            .send(&req)
            .await
            .map_err(|e| format!("[{key}] Unable to download webpage: {e}"))?;

        let content_type = resp
            .headers
            .get(http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);

        let body = resp
            .text()
            .await
            .map_err(|e| format!("[{key}] Failed to read response body: {e}"))?;

        let ctx = ExtractionContext {
            webpage: Some(body),
            content_type,
            ..ExtractionContext::default()
        };
        ie.extract(url, &ctx).map_err(|e| format!("[{key}] {e}"))
    }

    fn is_extractor_allowed(&self, ie_key: &str) -> bool {
        if self.opts.allowed_extractors.is_empty() {
            return true;
        }
        let lower = ie_key.to_ascii_lowercase();
        let mut has_positive = false;
        let mut matched_positive = false;
        for rule in &self.opts.allowed_extractors {
            let r = rule.trim().to_ascii_lowercase();
            if let Some(neg) = r.strip_prefix('-') {
                if neg == "all" || lower == neg {
                    return false;
                }
            } else {
                has_positive = true;
                if r == "all" || r == "default" || lower == r {
                    matched_positive = true;
                }
            }
        }
        !has_positive || matched_positive
    }

    async fn extract_youtube_search(&self, query: &str) -> Result<InfoDict, String> {
        let encoded = url::form_urlencoded::byte_serialize(query.as_bytes()).collect::<String>();
        let search_url = format!("https://www.youtube.com/results?search_query={encoded}");
        self.log_info(&format!(
            "[youtube:search] Extracting URL: ytsearch:{query}"
        ));
        let req = Request::get(&search_url).map_err(|e| e.to_string())?;
        let resp = self
            .director
            .send(&req)
            .await
            .map_err(|e| format!("[youtube:search] Request failed: {e}"))?;
        let body = resp.text().await.map_err(|e| e.to_string())?;
        let re =
            Regex::new(r#""videoId"\s*:\s*"([0-9A-Za-z_-]{11})""#).map_err(|e| e.to_string())?;
        let vid = re
            .captures(&body)
            .map(|c| c[1].to_owned())
            .ok_or_else(|| format!("[youtube:search] No results found for \"{query}\""))?;
        let watch_url = format!("https://www.youtube.com/watch?v={vid}");
        self.extract_youtube(&watch_url).await
    }

    pub(crate) async fn extract_info(&self, url: &str) -> Result<InfoDict, String> {
        if let Some((kind, _count, query)) =
            cli_ops::parse_search_query(url, self.opts.default_search.as_deref())
        {
            if kind == "ytsearch" {
                return self.extract_youtube_search(&query).await;
            }
            return Err(format!(
                "Search provider {kind} returned no results for {query}"
            ));
        }

        if self.opts.force_generic_extractor {
            return self.extract_generic(url).await;
        }

        match classify_url(url) {
            RouteKind::Youtube => {
                if !self.is_extractor_allowed("Youtube") {
                    return Err("Extractor Youtube excluded by --ies".to_string());
                }
                self.extract_youtube(url).await
            }
            RouteKind::HandPorted(idx) => {
                let ie = HAND_PORTED_EXTRACTORS[idx].as_ref();
                if !self.is_extractor_allowed(ie.ie_key()) {
                    return Err(format!("Extractor {} excluded by --ies", ie.ie_key()));
                }
                self.extract_native_ie(url, ie).await
            }
            RouteKind::Catalog(idx) => {
                let ie = CATALOG_EXTRACTORS[idx].as_ref();
                if !self.is_extractor_allowed(ie.ie_key()) {
                    return Err(format!("Extractor {} excluded by --ies", ie.ie_key()));
                }
                self.extract_native_ie(url, ie).await
            }
            RouteKind::Generic => {
                if !self.is_extractor_allowed("Generic") {
                    return Err("Extractor Generic excluded by --ies".to_string());
                }
                self.extract_generic(url).await
            }
            RouteKind::Unsupported(reason) => Err(reason),
        }
    }

    pub(crate) fn select_format(&self, info: &mut InfoDict) -> Result<Format, String> {
        let mut formats = info.formats.clone();
        if !self.opts.allow_unplayable_formats {
            formats.retain(|f| !f.has_drm);
        }
        let sort_refs: Vec<&str> = self.opts.format_sort.iter().map(String::as_str).collect();
        let sorter = FormatSort::new(
            &sort_refs,
            self.opts.prefer_free_formats,
            self.opts.format_sort_force,
        )
        .map_err(|e| format!("Invalid format sort: {e}"))?;
        sorter.sort_formats(&mut formats);

        let default_spec = if self.opts.extract_audio {
            "ba/b"
        } else {
            "bv*+ba/b"
        };
        let spec = self.opts.format.as_deref().unwrap_or(default_spec);
        let selector =
            FormatSelector::parse(spec).map_err(|e| format!("Invalid format selector: {e}"))?;
        let allow_multi =
            self.opts.allow_multiple_audio_streams || self.opts.allow_multiple_video_streams;
        let selected = selector.select_sorted(&formats, Some(&sorter), allow_multi);
        selected
            .into_iter()
            .next()
            .ok_or_else(|| format!("Requested format is not available for {}", info.id))
    }

    async fn process_url(&self, url: &str) -> Result<(), String> {
        let info = self.extract_info(url).await?;
        self.process_info(info).await
    }

    async fn process_info(&self, mut info: InfoDict) -> Result<(), String> {
        cli_ops::apply_metadata_transforms(&mut info, &self.opts);

        if self.opts.list_formats {
            let sort_refs: Vec<&str> = self.opts.format_sort.iter().map(String::as_str).collect();
            let sorter = FormatSort::new(
                &sort_refs,
                self.opts.prefer_free_formats,
                self.opts.format_sort_force,
            )
            .map_err(|e| format!("Invalid format sort: {e}"))?;
            sorter.sort_formats(&mut info.formats);
            print_formats_table(&info);
            return Ok(());
        }
        if self.opts.list_subtitles {
            cli_ops::print_subtitles_table(&info);
            return Ok(());
        }
        if self.opts.list_thumbnails {
            cli_ops::print_thumbnails_table(&info);
            return Ok(());
        }

        let chosen = match self.select_format(&mut info) {
            Ok(f) => f,
            Err(err) => {
                if self.opts.ignore_no_formats_error {
                    Format::default()
                } else {
                    return Err(err);
                }
            }
        };

        if let Err(reason) = cli_ops::check_filters(&info, Some(&chosen), &self.opts) {
            self.log_info(&format!("[info] {}: {reason}; skipping", info.id));
            return Ok(());
        }

        if let Some(ref archive_path) = self.opts.download_archive {
            let key = cli_ops::archive_key(&info);
            if cli_ops::is_in_archive(Path::new(archive_path), &key) {
                self.log_info(&format!(
                    "[download] {}: has already been recorded in the archive",
                    info.id
                ));
                return Ok(());
            }
        }

        if info.ext.is_none() {
            info.ext = Some(chosen.ext.clone());
        }

        let mut dest_path = self.resolve_output_path(&info, &chosen)?;
        if let Some(ref merge_ext) = self.opts.merge_output_format
            && chosen.is_merged()
        {
            dest_path.set_extension(merge_ext);
        }

        if self.opts.dump_json || self.opts.dump_single_json {
            let json = serde_json::to_string(&info)
                .map_err(|e| format!("Failed to serialize InfoDict: {e}"))?;
            println!("{json}");
        }
        if self.opts.get_title {
            println!("{}", info.title);
        }
        if self.opts.get_id {
            println!("{}", info.id);
        }
        if self.opts.get_description {
            println!("{}", info.description.as_deref().unwrap_or(""));
        }
        if self.opts.get_duration {
            println!(
                "{}",
                info.duration
                    .map_or_else(|| "NA".to_string(), |d| format!("{d}"))
            );
        }
        if self.opts.get_format {
            println!(
                "{}",
                chosen
                    .format
                    .as_deref()
                    .unwrap_or(chosen.format_id.as_str())
            );
        }
        if self.opts.get_thumbnail {
            println!(
                "{}",
                info.thumbnails.last().map(|t| t.url.as_str()).unwrap_or("")
            );
        }
        if self.opts.get_url {
            if chosen.is_merged() {
                for sub in &chosen.requested_formats {
                    println!("{}", sub.url);
                }
            } else {
                println!("{}", chosen.url);
            }
        }
        if self.opts.get_filename {
            println!("{}", dest_path.display());
        }
        for (_when, tmpl) in &self.opts.force_print {
            println!(
                "{}",
                cli_ops::evaluate_print_template(
                    tmpl,
                    &info,
                    Some(&chosen),
                    Some(&dest_path),
                    &self.opts
                )
            );
        }
        for (_when, tmpl, file_path) in &self.opts.print_to_file {
            let rendered = cli_ops::evaluate_print_template(
                tmpl,
                &info,
                Some(&chosen),
                Some(&dest_path),
                &self.opts,
            );
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(file_path)
            {
                use std::io::Write as _;
                let _ = writeln!(f, "{rendered}");
            }
        }

        let has_print_or_get = self.opts.dump_json
            || self.opts.dump_single_json
            || self.opts.get_title
            || self.opts.get_id
            || self.opts.get_url
            || self.opts.get_filename
            || self.opts.get_description
            || self.opts.get_duration
            || self.opts.get_format
            || self.opts.get_thumbnail
            || (!self.opts.force_print.is_empty() && !self.opts.print_json);

        let mut downloaded_thumb: Option<PathBuf> = None;
        if !self.opts.simulate {
            if self.opts.write_info_json {
                let p =
                    cli_ops::write_info_json_file(&dest_path, &info, self.opts.clean_info_json)?;
                self.log_info(&format!(
                    "[info] Writing video metadata as JSON to: {}",
                    p.display()
                ));
            }
            if self.opts.write_description
                && let Some(p) = cli_ops::write_description_file(&dest_path, &info)?
            {
                self.log_info(&format!(
                    "[info] Writing video description to: {}",
                    p.display()
                ));
            }
            cli_ops::write_link_files(&dest_path, &info, &self.opts);

            if (self.opts.write_thumbnail || self.opts.embed_thumbnail)
                && let Some(thumb) = info.thumbnails.last()
                && let Ok(req) = Request::get(&thumb.url)
                && let Ok(resp) = self.director.send(&req).await
                && resp.status == 200
                && let Ok(body_bytes) = resp.bytes().await
            {
                let ext = if thumb.url.contains(".webp") {
                    "webp"
                } else if thumb.url.contains(".png") {
                    "png"
                } else {
                    "jpg"
                };
                let t_path = cli_ops::sidecar_path(&dest_path, ext);
                if let Some(parent) = t_path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    let _ = std::fs::create_dir_all(parent);
                }
                if std::fs::write(&t_path, &body_bytes).is_ok() {
                    downloaded_thumb = Some(t_path);
                }
            }

            if self.opts.write_subs || self.opts.write_auto_subs || self.opts.all_subs {
                for (lang, sub) in cli_ops::select_subtitles_to_download(&info, &self.opts) {
                    if let Some(ref sub_url) = sub.url
                        && let Ok(req) = Request::get(sub_url)
                        && let Ok(resp) = self.director.send(&req).await
                        && resp.status == 200
                        && let Ok(body_bytes) = resp.bytes().await
                    {
                        let s_path =
                            cli_ops::sidecar_path(&dest_path, &format!("{lang}.{}", sub.ext));
                        if let Some(parent) = s_path.parent()
                            && !parent.as_os_str().is_empty()
                        {
                            let _ = std::fs::create_dir_all(parent);
                        }
                        let _ = std::fs::write(&s_path, &body_bytes);
                    }
                }
            }
        }

        let skip_download = self.opts.simulate || self.opts.skip_download || has_print_or_get;
        if skip_download {
            if let Some(ref thumb) = downloaded_thumb
                && !self.opts.write_thumbnail
            {
                let _ = std::fs::remove_file(thumb);
            }
            return Ok(());
        }

        if self.opts.overwrites == Some(false) && dest_path.exists() {
            self.log_info(&format!(
                "[download] {} has already been downloaded",
                dest_path.display()
            ));
            return Ok(());
        }

        for cmd in &self.opts.exec_before_dl_cmd {
            self.run_exec_cmd(cmd, &info, &dest_path);
        }

        self.download_selected(&info, &chosen, &dest_path, None)
            .await?;

        let final_path = self.run_postprocessors(&info, &dest_path, downloaded_thumb.as_deref())?;

        for (when, cmd) in &self.opts.exec_cmd {
            if matches!(when.as_str(), "after_move" | "after_video" | "post_process") {
                self.run_exec_cmd(cmd, &info, &final_path);
            }
        }

        if let Some(ref archive_path) = self.opts.download_archive {
            let key = cli_ops::archive_key(&info);
            cli_ops::append_to_archive(Path::new(archive_path), &key)
                .map_err(|e| format!("Failed to update download archive: {e}"))?;
        }

        Ok(())
    }

    fn run_exec_cmd(&self, cmd_tmpl: &str, info: &InfoDict, filepath: &Path) {
        #[cfg(windows)]
        let quoted_path = format!("\"{}\"", filepath.display());
        #[cfg(not(windows))]
        let quoted_path = format!("'{}'", filepath.display());

        let cmd = if cmd_tmpl.contains("{}") {
            cmd_tmpl.replace("{}", &quoted_path)
        } else {
            let evaluated =
                cli_ops::evaluate_print_template(cmd_tmpl, info, None, Some(filepath), &self.opts);
            format!("{evaluated} {quoted_path}")
        };
        #[cfg(windows)]
        let _ = Command::new("cmd").args(["/C", &cmd]).status();
        #[cfg(not(windows))]
        let _ = Command::new("sh").args(["-c", &cmd]).status();
    }

    fn run_postprocessors(
        &self,
        info: &InfoDict,
        dest: &Path,
        thumb_path: Option<&Path>,
    ) -> Result<PathBuf, String> {
        let mut current = dest.to_path_buf();
        let ffmpeg_loc = self.opts.ffmpeg_location.as_deref().map(Path::new);

        if self.opts.extract_audio {
            let codec = cli_ops::parse_audio_codec(self.opts.audio_format.as_deref());
            let (target_ext, _, _) = codec.spec();
            let audio_out = current.with_extension(target_ext);
            let mut ff = FFmpegPostProcessor::discover(ffmpeg_loc);
            for (pp_name, arg) in &self.opts.postprocessor_args {
                if pp_name.eq_ignore_ascii_case("default")
                    || pp_name.to_ascii_lowercase().contains("ffmpeg")
                {
                    ff.extra_args
                        .extend(arg.split_whitespace().map(str::to_string));
                }
            }
            let quality = self
                .opts
                .audio_quality
                .as_deref()
                .and_then(|q| q.parse::<f64>().ok());
            let args = ff.build_extract_audio_args(&current, &audio_out, codec, quality);
            self.log_info(&format!(
                "[ExtractAudio] Destination: {}",
                audio_out.display()
            ));
            ff.run_ffmpeg(&args, &[current.as_path()], Some(&audio_out))
                .map_err(|e| format!("ExtractAudio failed: {e}"))?;
            if !self.opts.keep_video && audio_out != current {
                let _ = std::fs::remove_file(&current);
            }
            current = audio_out;
        } else if let Some(ref remux_ext) = self.opts.remux_video {
            let out_path = current.with_extension(remux_ext);
            if out_path != current {
                let ff = FFmpegPostProcessor::discover(ffmpeg_loc);
                let args = ff.build_remux_args(&current, &out_path, remux_ext);
                ff.run_ffmpeg(&args, &[current.as_path()], Some(&out_path))
                    .map_err(|e| format!("Remux failed: {e}"))?;
                if !self.opts.keep_video {
                    let _ = std::fs::remove_file(&current);
                }
                current = out_path;
            }
        } else if let Some(ref recode_ext) = self.opts.recode_video {
            let out_path = current.with_extension(recode_ext);
            if out_path != current {
                let ff = FFmpegPostProcessor::discover(ffmpeg_loc);
                let args = vec![
                    "-y".to_string(),
                    "-i".to_string(),
                    FFmpegPostProcessor::filename_argument(&current),
                    FFmpegPostProcessor::filename_argument(&out_path),
                ];
                ff.run_ffmpeg(&args, &[current.as_path()], Some(&out_path))
                    .map_err(|e| format!("Recode failed: {e}"))?;
                if !self.opts.keep_video {
                    let _ = std::fs::remove_file(&current);
                }
                current = out_path;
            }
        }

        if self.opts.embed_metadata || self.opts.embed_thumbnail {
            let ext = current
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("mp4")
                .to_string();
            let mut media = MediaInfo {
                filepath: current.clone(),
                ext,
                title: Some(info.title.clone()),
                uploader: info.uploader.clone(),
                upload_date: info.upload_date.clone(),
                description: info.description.clone(),
                webpage_url: info.webpage_url.clone(),
                album: info
                    .extra
                    .get("album")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                artist: info
                    .extra
                    .get("artist")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                thumbnail_path: if self.opts.embed_thumbnail {
                    thumb_path.map(Path::to_path_buf)
                } else {
                    None
                },
                ..MediaInfo::default()
            };
            let pp = MetadataPostProcessor::new();
            let _ = pp.run(&mut media);
        }

        if let Some(thumb) = thumb_path
            && !self.opts.write_thumbnail
        {
            let _ = std::fs::remove_file(thumb);
        }

        if self.opts.xattrs {
            let mut media = MediaInfo {
                filepath: current.clone(),
                title: Some(info.title.clone()),
                uploader: info.uploader.clone(),
                upload_date: info.upload_date.clone(),
                description: info.description.clone(),
                webpage_url: info.webpage_url.clone(),
                ..MediaInfo::default()
            };
            let _ = XAttrPostProcessor::new().run(&mut media);
        }

        Ok(current)
    }

    fn resolve_output_path(&self, info: &InfoDict, chosen: &Format) -> Result<PathBuf, String> {
        let mut info_val = serde_json::to_value(info)
            .map_err(|e| format!("Failed to serialize InfoDict for template: {e}"))?;
        if let Some(obj) = info_val.as_object_mut() {
            obj.insert(
                "ext".to_string(),
                serde_json::Value::String(chosen.ext.clone()),
            );
            obj.insert(
                "format_id".to_string(),
                serde_json::Value::String(chosen.format_id.clone()),
            );
        }
        let default_tmpl = if self.opts.use_id {
            "%(id)s.%(ext)s"
        } else {
            DEFAULT_OUTTMPL
        };
        let template = self.opts.outtmpl.as_deref().unwrap_or(default_tmpl);
        let outtmpl = Outtmpl::new(cli_ops::outtmpl_params(&self.opts));
        let mut evaluated = outtmpl
            .evaluate(template, &info_val, true)
            .map_err(|e| format!("Failed to evaluate output template: {e}"))?;

        if let Some(max_len) = self.opts.trim_file_name
            && evaluated.len() > max_len
        {
            evaluated.truncate(max_len);
        }

        let rel = PathBuf::from(&evaluated);
        if rel.is_absolute() {
            Ok(rel)
        } else if let Some(home) = self.opts.paths.get("home") {
            Ok(Path::new(home).join(rel))
        } else {
            Ok(rel)
        }
    }

    pub(crate) async fn download_selected(
        &self,
        info: &InfoDict,
        chosen: &Format,
        dest: &Path,
        progress: Option<ProgressCallback>,
    ) -> Result<(), String> {
        if let Some(parent) = dest.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create output directory: {e}"))?;
        }

        let mut base_headers: HashMap<String, String> = info
            .http_headers
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (k, v) in &chosen.http_headers {
            base_headers.insert(k.clone(), v.clone());
        }

        if chosen.is_merged() {
            let temp_dir = self
                .opts
                .paths
                .get("temp")
                .map(PathBuf::from)
                .or_else(|| dest.parent().map(Path::to_path_buf))
                .unwrap_or_else(|| PathBuf::from("."));
            if !temp_dir.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(&temp_dir);
            }

            let mut part_paths = Vec::with_capacity(chosen.requested_formats.len());
            let mut streams = Vec::with_capacity(chosen.requested_formats.len());
            let stem = dest
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("output");

            for sub in &chosen.requested_formats {
                let part_name = format!("{stem}.f{}.{}", sub.format_id, sub.ext);
                let part_path = temp_dir.join(part_name);
                self.log_info(&format!("[download] Destination: {}", part_path.display()));
                let mut headers = base_headers.clone();
                for (k, v) in &sub.http_headers {
                    headers.insert(k.clone(), v.clone());
                }
                self.download_single_stream(sub, &part_path, headers, progress.clone())
                    .await?;
                streams.push(MergeStream {
                    filepath: part_path.clone(),
                    has_audio: sub.has_audio(),
                    has_video: sub.has_video(),
                    is_m3u8_aac: sub.protocol.as_deref().is_some_and(|p| p.contains("m3u8"))
                        && sub.acodec.as_deref() == Some("aac"),
                });
                part_paths.push(part_path);
            }

            self.log_info(&format!(
                "[Merger] Merging formats into \"{}\"",
                dest.display()
            ));
            let ffmpeg = FFmpegPostProcessor::discover(None);
            let args = ffmpeg.build_merge_args(&streams, dest);
            let input_refs: Vec<&Path> = part_paths.iter().map(PathBuf::as_path).collect();
            ffmpeg
                .run_ffmpeg(&args, &input_refs, Some(dest))
                .map_err(|e| format!("FFmpeg merge failed: {e}"))?;

            for p in &part_paths {
                let _ = std::fs::remove_file(p);
            }
            return Ok(());
        }

        self.log_info(&format!("[download] Destination: {}", dest.display()));
        self.download_single_stream(chosen, dest, base_headers, progress)
            .await
    }

    async fn download_single_stream(
        &self,
        fmt: &Format,
        dest: &Path,
        headers: HashMap<String, String>,
        progress: Option<ProgressCallback>,
    ) -> Result<(), String> {
        let dl_opts = DownloadOptions {
            retries: self
                .opts
                .retries
                .as_deref()
                .map(cli_ops::parse_retries)
                .unwrap_or(10),
            rate_limit_bytes_per_sec: self
                .opts
                .rate_limit
                .as_deref()
                .and_then(cli_ops::parse_rate_or_size),
            buffer_size: self
                .opts
                .buffer_size
                .as_deref()
                .and_then(cli_ops::parse_rate_or_size)
                .map(|v| (v as usize).clamp(1024, 16 * 1024 * 1024))
                .unwrap_or(64 * 1024),
            continuedl: self.opts.continue_dl.unwrap_or(true),
            nopart: self.opts.nopart,
            http_chunk_size: self
                .opts
                .http_chunk_size
                .as_deref()
                .and_then(cli_ops::parse_rate_or_size),
            max_concurrent_fragments: self.opts.concurrent_fragments.unwrap_or(16).max(1),
            headers,
            proxy: self.opts.proxy.clone(),
            timeout: self.opts.socket_timeout_ms.map(Duration::from_millis),
        };
        let proto = fmt.protocol.as_deref().unwrap_or("https");
        let res = match proto {
            "m3u8" | "m3u8_native" => {
                let dl = HlsDownloader::new(Arc::clone(&self.director));
                dl.download(&fmt.url, dest, &dl_opts, progress).await
            }
            "http_dash_segments" => {
                let dl = DashDownloader::new(Arc::clone(&self.director));
                dl.download(&fmt.url, dest, &dl_opts, progress).await
            }
            _ => {
                let dl = HttpDownloader::new(Arc::clone(&self.director));
                dl.download(&fmt.url, dest, &dl_opts, progress).await
            }
        };
        res.map(|_| ()).map_err(|e| format!("Download failed: {e}"))
    }
}

pub(crate) fn build_innertube_player_payload(
    context_json: serde_json::Value,
    video_id: &str,
    sts: Option<u64>,
    require_js_player: bool,
    player_pot: Option<&str>,
) -> serde_json::Value {
    let mut payload = serde_json::json!({
        "context": context_json,
        "videoId": video_id,
        "contentCheckOk": true,
        "racyCheckOk": true,
    });
    if require_js_player || sts.is_some() {
        let mut cpc = serde_json::json!({
            "html5Preference": "HTML5_PREF_WANTS",
        });
        if let Some(ts) = sts
            && let Some(cpc_obj) = cpc.as_object_mut()
        {
            cpc_obj.insert(
                "signatureTimestamp".to_owned(),
                serde_json::Value::Number(ts.into()),
            );
        }
        if let Some(obj) = payload.as_object_mut() {
            obj.insert(
                "playbackContext".to_owned(),
                serde_json::json!({ "contentPlaybackContext": cpc }),
            );
        }
    }
    if let Some(tok) = player_pot
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert(
            "serviceIntegrityDimensions".to_owned(),
            serde_json::json!({ "poToken": tok }),
        );
    }
    payload
}

/// Runs the native `YoutubeDl` engine for the given parsed options.
pub fn run(opts: EngineOptions) -> EngineOutcome {
    for url in &opts.urls {
        if cli_ops::parse_search_query(url, opts.default_search.as_deref()).is_none()
            && let RouteKind::Unsupported(reason) = classify_url(url)
        {
            eprintln!("ERROR: {reason}");
            return EngineOutcome::Exit(1);
        }
    }

    let ydl = match YoutubeDl::new(opts.clone()) {
        Ok(y) => y,
        Err(msg) => {
            eprintln!("ERROR: {msg}");
            return EngineOutcome::Exit(1);
        }
    };

    let rt = match Runtime::new() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("ERROR: Failed to initialize async runtime: {e}");
            return EngineOutcome::Exit(1);
        }
    };

    let mut exit_code = 0u8;
    let mut processed = 0usize;

    for json_path in &opts.load_info_json {
        if let Some(max_dl) = opts.max_downloads
            && processed >= max_dl
        {
            break;
        }
        match std::fs::read_to_string(json_path) {
            Ok(raw) => match serde_json::from_str::<InfoDict>(&raw) {
                Ok(info) => {
                    if let Err(msg) = rt.block_on(ydl.process_info(info)) {
                        eprintln!("ERROR: {msg}");
                        exit_code = 1;
                    } else {
                        processed += 1;
                    }
                }
                Err(e) => {
                    eprintln!("ERROR: Invalid info JSON {json_path}: {e}");
                    exit_code = 1;
                }
            },
            Err(e) => {
                eprintln!("ERROR: Cannot read info JSON {json_path}: {e}");
                exit_code = 1;
            }
        }
    }

    for url in &opts.urls {
        if let Some(max_dl) = opts.max_downloads
            && processed >= max_dl
        {
            break;
        }
        if processed > 0
            && let Some(ms) = opts.sleep_interval_ms
        {
            std::thread::sleep(Duration::from_millis(ms));
        }
        if let Err(msg) = rt.block_on(ydl.process_url(url)) {
            eprintln!("ERROR: {msg}");
            if opts.ignore_errors.is_none() {
                exit_code = 1;
            }
        } else {
            processed += 1;
        }
    }
    EngineOutcome::Exit(exit_code)
}

fn merge_youtube_metadata(dst: &mut InfoDict, src: InfoDict) {
    if dst.title.is_empty() || dst.title == dst.id {
        dst.title = src.title;
    }
    if dst.description.is_none() {
        dst.description = src.description;
    }
    if dst.uploader.is_none() {
        dst.uploader = src.uploader;
    }
    if dst.channel.is_none() {
        dst.channel = src.channel;
    }
    if dst.channel_id.is_none() {
        dst.channel_id = src.channel_id;
    }
    if dst.channel_url.is_none() {
        dst.channel_url = src.channel_url;
    }
    if dst.duration.is_none() {
        dst.duration = src.duration;
    }
    if dst.view_count.is_none() {
        dst.view_count = src.view_count;
    }
    if dst.upload_date.is_none() {
        dst.upload_date = src.upload_date;
    }
    if dst.is_live.is_none() {
        dst.is_live = src.is_live;
    }
    if dst.thumbnails.is_empty() {
        dst.thumbnails = src.thumbnails;
    }
    if dst.tags.is_empty() {
        dst.tags = src.tags;
    }
    if dst.categories.is_empty() {
        dst.categories = src.categories;
    }
    if dst.chapters.is_empty() {
        dst.chapters = src.chapters;
    }
    if dst.subtitles.is_empty() {
        dst.subtitles = src.subtitles;
    }
    if dst.automatic_captions.is_empty() {
        dst.automatic_captions = src.automatic_captions;
    }
}

fn direct_media_info(url: &str, id: &str, fmt: Format) -> InfoDict {
    InfoDict {
        id: id.to_string(),
        title: id.to_string(),
        webpage_url: Some(url.to_string()),
        extractor: Some("generic".to_string()),
        extractor_key: Some("Generic".to_string()),
        ext: Some(fmt.ext.clone()),
        direct: true,
        formats: vec![fmt],
        ..InfoDict::default()
    }
}

fn generic_id(url: &str) -> String {
    let last = url.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let path_part = last.split(['?', '#']).next().unwrap_or(last);
    match path_part.rfind('.') {
        Some(dot) if dot > 0 && !path_part[..dot].bytes().all(|b| b == b'.') => {
            path_part[..dot].to_string()
        }
        _ => path_part.to_string(),
    }
}

fn print_formats_table(info: &InfoDict) {
    println!("[info] Available formats for {}:", info.id);
    println!(
        "{:<12} {:<6} {:<12} {:<5} {:<4} {:<10} {:<8} {:<18} {:<12} {:<12}",
        "ID", "EXT", "RESOLUTION", "FPS", "CH", "FILESIZE", "TBR", "PROTO", "VCODEC", "ACODEC"
    );
    println!("{}", "-".repeat(105));
    for f in &info.formats {
        let res = f.resolution().unwrap_or_else(|| "unknown".to_string());
        let fps = f.fps.map_or_else(String::new, |v| format!("{v:.0}"));
        let ch = f.audio_channels.map_or_else(String::new, |v| v.to_string());
        let size = f
            .effective_size()
            .map_or_else(String::new, |v| format!("{v}B"));
        let tbr = f
            .effective_br()
            .map_or_else(String::new, |v| format!("{v:.0}k"));
        let proto = f.protocol.as_deref().unwrap_or("");
        let vcodec = f.vcodec.as_deref().unwrap_or("");
        let acodec = f.acodec.as_deref().unwrap_or("");
        println!(
            "{:<12} {:<6} {:<12} {:<5} {:<4} {:<10} {:<8} {:<18} {:<12} {:<12}",
            f.format_id, f.ext, res, fps, ch, size, tbr, proto, vcodec, acodec
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extractors_data::EXTRACTORS;

    #[test]
    fn route_classification() {
        assert_eq!(HAND_PORTED_EXTRACTORS.len(), 177);
        assert_eq!(CATALOG_EXTRACTORS.len(), 1348);

        assert!(matches!(
            classify_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ"),
            RouteKind::Youtube
        ));
        assert!(matches!(
            classify_url("https://youtu.be/dQw4w9WgXcQ"),
            RouteKind::Youtube
        ));
        assert!(matches!(
            classify_url("http://127.0.0.1:8080/video.mp4"),
            RouteKind::Generic
        ));
        assert!(matches!(
            classify_url("https://example.com/page.html"),
            RouteKind::Generic
        ));
        assert!(matches!(
            classify_url("ytsearch:cats"),
            RouteKind::Unsupported(_)
        ));
        assert!(matches!(
            classify_url("example.com/video"),
            RouteKind::Unsupported(_)
        ));
    }

    #[test]
    fn wave4_and_wave5_native_routing_matches_extractors() {
        let cases = [
            // Wave 4
            ("https://www.twitch.tv/videos/1234567890", "TwitchVod"),
            (
                "https://www.tiktok.com/@user/video/7123456789012345678",
                "TikTok",
            ),
            ("https://vimeo.com/123456", "Vimeo"),
            ("https://www.bilibili.com/video/BV1xx411c7mD", "BiliBili"),
            ("https://x.com/user/status/1234567890123456789", "Twitter"),
            (
                "https://players.brightcove.net/12345/default_default/index.html?videoId=67890",
                "brightcove:new",
            ),
            // Wave 5
            ("https://www.nicovideo.jp/watch/sm123456", "Niconico"),
            ("https://vk.com/video-12345_67890", "VK"),
            ("https://www.patreon.com/posts/12345678", "Patreon"),
            (
                "https://www.arte.tv/en/videos/123456-000-A/title/",
                "ArteTV",
            ),
            (
                "https://www.crunchyroll.com/watch/G649281/episode-title",
                "CrunchyrollBeta",
            ),
            ("https://www.mixcloud.com/user/mix-name/", "Mixcloud"),
        ];
        for (url, expected_prefix) in cases {
            match classify_url(url) {
                RouteKind::HandPorted(idx) => {
                    let key = HAND_PORTED_EXTRACTORS[idx].ie_key();
                    assert!(
                        key.to_ascii_lowercase()
                            .starts_with(&expected_prefix.to_ascii_lowercase()),
                        "expected {url} to route to {expected_prefix}*, got {key}"
                    );
                }
                _ => panic!("expected {url} to route to HandPorted"),
            }
        }
    }

    #[test]
    fn wave6_catalog_routing_matches_extractors() {
        let catalog_url = "https://www.khanacademy.org/computing/computer-programming/programming/intro-to-programming/v/programming-intro";
        match classify_url(catalog_url) {
            RouteKind::Catalog(idx) => {
                assert_eq!(CATALOG_EXTRACTORS[idx].ie_key(), "KhanAcademy");
            }
            _ => panic!("expected {catalog_url} to route to Catalog"),
        }
    }

    #[test]
    fn zero_adult_extractors_in_extractors_data_and_catalog() {
        let forbidden = [
            "pornhub",
            "xvideos",
            "xhamster",
            "chaturbate",
            "redtube",
            "youporn",
            "spankbang",
            "stripchat",
            "onlyfans",
            "xnxx",
            "youjizz",
            "tube8",
            "bongacams",
            "camsoda",
            "manyvids",
            "redgifs",
            "eporner",
            "4tube",
        ];
        for info in EXTRACTORS {
            let lower = info.name.to_ascii_lowercase();
            for bad in forbidden {
                assert!(
                    !lower.contains(bad),
                    "found forbidden adult entry in EXTRACTORS: {}",
                    info.name
                );
            }
        }
        for ie in CATALOG_EXTRACTORS.iter() {
            let lower = ie.ie_key().to_ascii_lowercase();
            for bad in forbidden {
                assert!(
                    !lower.contains(bad),
                    "found forbidden adult entry in CATALOG_EXTRACTORS: {}",
                    ie.ie_key()
                );
            }
        }
    }

    #[test]
    fn build_innertube_player_payload_populates_sts_and_pot() {
        let ctx = InnertubeClient::Web.config().to_context_json();
        let payload = build_innertube_player_payload(
            ctx,
            "jNQXAC9IVRw",
            Some(20415),
            true,
            Some("PLAYER_POT_123"),
        );
        assert_eq!(payload["videoId"], "jNQXAC9IVRw");
        assert_eq!(
            payload["playbackContext"]["contentPlaybackContext"]["html5Preference"],
            "HTML5_PREF_WANTS"
        );
        assert_eq!(
            payload["playbackContext"]["contentPlaybackContext"]["signatureTimestamp"],
            20415
        );
        assert_eq!(
            payload["serviceIntegrityDimensions"]["poToken"],
            "PLAYER_POT_123"
        );
    }
}
