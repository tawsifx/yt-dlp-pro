use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use futures::StreamExt;
use http::StatusCode;
use reqwest::Client;
use reqwest::redirect::Policy;
use url::Url;

use super::cookies::CookieJar;
use super::director::RequestHandler;
use super::error::NetError;
use super::request::{HttpMethod, Request, Response};

const DEFAULT_TIMEOUT: Duration = Duration::from_secs(20);
const DEFAULT_MAX_REDIRECTS: usize = 10;
const SUPPORTED_URL_SCHEMES: &[&str] = &["http", "https"];
const SUPPORTED_PROXY_SCHEMES: &[&str] =
    &["http", "https", "socks4", "socks4a", "socks5", "socks5h"];

/// Configuration for `ReqwestHandler`.
#[derive(Debug, Clone)]
pub struct ReqwestConfig {
    pub timeout: Duration,
    pub max_redirects: usize,
    pub verify_tls: bool,
    pub source_address: Option<IpAddr>,
    pub default_headers: http::HeaderMap,
    pub proxies: HashMap<String, String>,
}

impl Default for ReqwestConfig {
    fn default() -> Self {
        Self {
            timeout: DEFAULT_TIMEOUT,
            max_redirects: DEFAULT_MAX_REDIRECTS,
            verify_tls: true,
            source_address: None,
            default_headers: http::HeaderMap::new(),
            proxies: HashMap::new(),
        }
    }
}

/// Primary HTTP/HTTPS `RequestHandler` backed by `reqwest` with `rustls-tls`.
pub struct ReqwestHandler {
    config: ReqwestConfig,
    cookie_jar: Arc<RwLock<CookieJar>>,
    pooled_client: Option<Client>,
}

impl ReqwestHandler {
    pub fn new(config: ReqwestConfig) -> Self {
        let pooled_client = Self::build_client_with(&config, &config.proxies, config.timeout).ok();
        Self {
            config,
            cookie_jar: Arc::new(RwLock::new(CookieJar::new())),
            pooled_client,
        }
    }

    pub fn with_cookie_jar(mut self, jar: CookieJar) -> Self {
        self.cookie_jar = Arc::new(RwLock::new(jar));
        self
    }

    pub fn cookie_jar(&self) -> Arc<RwLock<CookieJar>> {
        Arc::clone(&self.cookie_jar)
    }

    fn build_client_with(
        config: &ReqwestConfig,
        proxies: &HashMap<String, String>,
        timeout: Duration,
    ) -> Result<Client, NetError> {
        let mut builder = Client::builder()
            .tls_backend_rustls()
            .redirect(Policy::none())
            .read_timeout(timeout)
            .danger_accept_invalid_certs(!config.verify_tls)
            .no_proxy();

        if let Some(ip) = config.source_address {
            builder = builder.local_address(ip);
        }

        if let Some(proxy) = select_reqwest_proxy(proxies)? {
            builder = builder.proxy(proxy);
        }

        builder
            .build()
            .map_err(|e| NetError::TransportError(e.to_string()))
    }

    fn build_client(&self, request: &Request, timeout: Duration) -> Result<Client, NetError> {
        if request.proxies.is_empty()
            && timeout == self.config.timeout
            && let Some(ref client) = self.pooled_client
        {
            return Ok(client.clone());
        }

        let proxies = if request.proxies.is_empty() {
            &self.config.proxies
        } else {
            &request.proxies
        };

        Self::build_client_with(&self.config, proxies, timeout)
    }
}

impl Default for ReqwestHandler {
    fn default() -> Self {
        Self::new(ReqwestConfig::default())
    }
}

fn select_reqwest_proxy(
    proxies: &HashMap<String, String>,
) -> Result<Option<reqwest::Proxy>, NetError> {
    let no_proxy = proxies.get("no").cloned();
    let proxy_url = proxies
        .get("https")
        .or_else(|| proxies.get("http"))
        .or_else(|| proxies.get("all"));

    let Some(raw_url) = proxy_url else {
        return Ok(None);
    };

    let mut proxy =
        reqwest::Proxy::all(raw_url).map_err(|e| NetError::ProxyError(e.to_string()))?;
    if let Some(no) = no_proxy {
        proxy = proxy.no_proxy(reqwest::NoProxy::from_string(&no));
    }
    Ok(Some(proxy))
}

fn to_reqwest_method(method: HttpMethod) -> reqwest::Method {
    match method {
        HttpMethod::Get => reqwest::Method::GET,
        HttpMethod::Head => reqwest::Method::HEAD,
        HttpMethod::Post => reqwest::Method::POST,
        HttpMethod::Put => reqwest::Method::PUT,
        HttpMethod::Patch => reqwest::Method::PATCH,
        HttpMethod::Delete => reqwest::Method::DELETE,
        HttpMethod::Options => reqwest::Method::OPTIONS,
    }
}

fn map_reqwest_error(err: reqwest::Error) -> NetError {
    let msg = err.to_string();
    let lower = msg.to_ascii_lowercase();
    if lower.contains("certificate") || lower.contains("webpki") || lower.contains("unknown issuer")
    {
        return NetError::CertificateVerifyError(msg);
    }
    if lower.contains("tls") || lower.contains("ssl") {
        return NetError::SslError(msg);
    }
    if lower.contains("proxy") || lower.contains("socks") {
        return NetError::ProxyError(msg);
    }
    NetError::TransportError(msg)
}

fn is_redirect_status(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

#[async_trait]
impl RequestHandler for ReqwestHandler {
    fn rh_name(&self) -> &str {
        "requests"
    }

    fn validate(&self, request: &Request) -> Result<(), NetError> {
        let parsed =
            Url::parse(&request.url).map_err(|e| NetError::InvalidRequest(e.to_string()))?;
        let scheme = parsed.scheme().to_ascii_lowercase();
        if !SUPPORTED_URL_SCHEMES.contains(&scheme.as_str()) {
            return Err(NetError::UnsupportedRequest(format!(
                "Unsupported url scheme: \"{scheme}\""
            )));
        }

        let proxies = if request.proxies.is_empty() {
            &self.config.proxies
        } else {
            &request.proxies
        };
        for (key, proxy_url) in proxies {
            if key == "no" {
                continue;
            }
            if !SUPPORTED_URL_SCHEMES.contains(&key.as_str()) && key != "all" {
                continue;
            }
            let parsed_proxy = Url::parse(proxy_url).map_err(|e| {
                NetError::UnsupportedRequest(format!("Invalid proxy url \"{proxy_url}\": {e}"))
            })?;
            let pscheme = parsed_proxy.scheme().to_ascii_lowercase();
            if !SUPPORTED_PROXY_SCHEMES.contains(&pscheme.as_str()) {
                return Err(NetError::UnsupportedRequest(format!(
                    "Unsupported proxy type: \"{pscheme}\""
                )));
            }
        }
        Ok(())
    }

    async fn send(&self, request: &Request) -> Result<Response, NetError> {
        let timeout = request.timeout.unwrap_or(self.config.timeout);
        let client = self.build_client(request, timeout)?;

        let mut current_url = request.url.clone();
        let mut current_method = request.method;
        let mut current_body = request.body.clone();
        let mut merged_headers = self.config.default_headers.clone();
        for (k, v) in &request.headers {
            merged_headers.insert(k.clone(), v.clone());
        }

        let mut visited: HashSet<(String, &'static str)> =
            HashSet::from([(current_url.clone(), current_method.as_str())]);
        let mut redirects = 0usize;

        loop {
            let parsed_url =
                Url::parse(&current_url).map_err(|e| NetError::InvalidRequest(e.to_string()))?;

            // Attach Cookie header from request jar or handler jar if not explicitly set.
            let mut hop_headers = merged_headers.clone();
            if !hop_headers.contains_key(http::header::COOKIE) {
                let cookie_hdr = if let Some(req_jar) = &request.cookie_jar {
                    req_jar.get_cookie_header(&current_url)?
                } else if let Ok(jar) = self.cookie_jar.read() {
                    jar.get_cookie_header(&current_url)?
                } else {
                    None
                };
                if let Some(val) = cookie_hdr
                    && let Ok(hv) = http::header::HeaderValue::from_str(&val)
                {
                    hop_headers.insert(http::header::COOKIE, hv);
                }
            }

            let mut req_builder = client
                .request(to_reqwest_method(current_method), &current_url)
                .headers(hop_headers);

            if let Some(body) = &current_body {
                req_builder = req_builder.body(body.clone());
            }

            let resp = req_builder.send().await.map_err(map_reqwest_error)?;
            let status = resp.status();
            let status_code = status.as_u16();
            let reason = status.canonical_reason().unwrap_or("").to_string();
            let resp_headers = resp.headers().clone();
            let final_url = resp.url().to_string();

            // Persist any Set-Cookie headers into the handler jar.
            if let Ok(mut jar) = self.cookie_jar.write() {
                for val in resp_headers.get_all(http::header::SET_COOKIE) {
                    if let Ok(s) = val.to_str() {
                        jar.store_set_cookie(&parsed_url, s);
                    }
                }
            }

            if is_redirect_status(status_code)
                && let Some(loc) = resp_headers.get(http::header::LOCATION)
            {
                let loc_str = loc
                    .to_str()
                    .map_err(|e| NetError::TransportError(e.to_string()))?;
                let next_url = parsed_url
                    .join(loc_str)
                    .map_err(|e| NetError::TransportError(format!("Invalid redirect URL: {e}")))?
                    .to_string();

                let next_method = current_method.redirect_method(status_code);
                let hop_key = (next_url.clone(), next_method.as_str());
                if redirects >= self.config.max_redirects || !visited.insert(hop_key) {
                    let body = resp.bytes().await.unwrap_or_else(|_| Bytes::new());
                    return Err(NetError::HttpError {
                        status: status_code,
                        reason,
                        url: final_url,
                        headers: Box::new(resp_headers),
                        body,
                        redirect_loop: true,
                    });
                }

                // Clear body only when method changed to GET (301/302 POST->GET or 303).
                if next_method != current_method && next_method == HttpMethod::Get {
                    current_body = None;
                    merged_headers.remove(http::header::CONTENT_LENGTH);
                    merged_headers.remove(http::header::CONTENT_TYPE);
                }
                current_method = next_method;
                current_url = next_url;
                redirects += 1;
                continue;
            }

            if !status.is_success() {
                let body = resp.bytes().await.unwrap_or_else(|_| Bytes::new());
                return Err(NetError::HttpError {
                    status: status_code,
                    reason,
                    url: final_url,
                    headers: Box::new(resp_headers),
                    body,
                    redirect_loop: false,
                });
            }

            // Stream 2xx response body.
            let expected_len = resp.content_length();
            let byte_stream = resp.bytes_stream().map(move |item| {
                item.map_err(|e| {
                    let _ = (expected_len, StatusCode::OK);
                    map_reqwest_error(e)
                })
            });

            return Ok(Response::from_stream(
                final_url,
                status_code,
                reason,
                resp_headers,
                Box::pin(byte_stream),
            ));
        }
    }
}
