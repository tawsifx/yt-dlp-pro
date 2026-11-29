//! Proof-of-Origin Token (`pot`) resolver integrating manual tokens and `bgutil-ytdlp-pot-provider` HTTP servers.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::OnceCell;
use ytdlp_extractors::youtube::pot::{
    BgUtilGetPotResponse, BgUtilPingResponse, DEFAULT_POT_TTL_SECS, ManualPoTokenProvider,
    MemoryLruCache, PoTokenProvider, PoTokenRequest, PoTokenResponse, build_bgutil_get_pot_request,
    cache_key_for_request,
};
use ytdlp_net::networking::{Request, RequestDirector};

use crate::optparse::EngineOptions;

/// Default local HTTP endpoint exposed by `bgutil-ytdlp-pot-provider` (Node/Rust).
pub const DEFAULT_BGUTIL_URL: &str = "http://127.0.0.1:4416";
const POT_CACHE_CAPACITY: usize = 64;

/// Async HTTP client speaking the `bgutil-ytdlp-pot-provider` v1/v2 HTTP protocol
/// (`GET /ping` and `POST /get_pot`).
pub struct BgUtilHttpClient {
    director: Arc<RequestDirector>,
    base_url: String,
    ping_ok: OnceCell<bool>,
}

impl BgUtilHttpClient {
    /// Construct a client targeting `base_url`, else `$YTDLP_POT_PROVIDER_URL`, else `http://127.0.0.1:4416`.
    pub fn new(director: Arc<RequestDirector>, base_url: Option<&str>) -> Self {
        let resolved = base_url
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                std::env::var("YTDLP_POT_PROVIDER_URL")
                    .ok()
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_else(|| DEFAULT_BGUTIL_URL.to_owned());

        Self {
            director,
            base_url: resolved.trim_end_matches('/').to_owned(),
            ping_ok: OnceCell::new(),
        }
    }

    /// Check `GET {base_url}/ping` once per client instance with a short timeout.
    pub async fn is_available(&self) -> bool {
        *self
            .ping_ok
            .get_or_init(|| async {
                let ping_url = format!("{}/ping", self.base_url);
                let Ok(mut req) = Request::get(&ping_url) else {
                    return false;
                };
                req.timeout = Some(Duration::from_millis(300));
                let Ok(resp) = self.director.send(&req).await else {
                    return false;
                };
                if resp.status != 200 {
                    return false;
                }
                let Ok(text) = resp.text().await else {
                    return false;
                };
                serde_json::from_str::<BgUtilPingResponse>(&text).is_ok()
            })
            .await
    }

    /// Request a PO Token from `POST {base_url}/get_pot` if the provider server is reachable.
    pub async fn get_pot(&self, req: &PoTokenRequest) -> Option<PoTokenResponse> {
        if !self.is_available().await {
            return None;
        }

        let payload = build_bgutil_get_pot_request(req);
        let body_bytes = serde_json::to_vec(&payload).ok()?;
        let url = format!("{}/get_pot", self.base_url);
        let mut http_req = Request::post(&url, body_bytes).ok()?;
        http_req.timeout = Some(Duration::from_secs(
            req.request_timeout_secs
                .map(|s| s.clamp(1.0, 30.0) as u64)
                .unwrap_or(10),
        ));
        if let Ok(ct) = http::HeaderValue::from_str("application/json") {
            http_req.headers.insert(http::header::CONTENT_TYPE, ct);
        }

        let resp = self.director.send(&http_req).await.ok()?;
        if resp.status != 200 {
            return None;
        }
        let body_text = resp.text().await.ok()?;
        let parsed: BgUtilGetPotResponse = serde_json::from_str(&body_text).ok()?;
        let token = parsed.token()?.to_owned();
        Some(PoTokenResponse {
            po_token: token,
            expires_at: parsed.expires_at,
        })
    }
}

/// Combines [`MemoryLruCache`], manual `--extractor-args "youtube:po_token=..."`, and `bgutil` HTTP.
pub struct YoutubePotResolver {
    manual: ManualPoTokenProvider,
    bgutil: BgUtilHttpClient,
    cache: MemoryLruCache,
}

impl YoutubePotResolver {
    /// Construct a resolver configured from parsed [`EngineOptions`] and a shared [`RequestDirector`].
    pub fn from_engine_options(opts: &EngineOptions, director: Arc<RequestDirector>) -> Self {
        let manual_args: Vec<String> = opts
            .extractor_args
            .get("youtube")
            .and_then(|m| m.get("po_token"))
            .cloned()
            .unwrap_or_default();
        let bgutil_url = opts
            .extractor_args
            .get("youtubepot-bgutilhttp")
            .and_then(|m| m.get("base_url"))
            .and_then(|v| v.first())
            .map(String::as_str);

        Self {
            manual: ManualPoTokenProvider::from_args(&manual_args),
            bgutil: BgUtilHttpClient::new(director, bgutil_url),
            cache: MemoryLruCache::new(POT_CACHE_CAPACITY),
        }
    }

    /// Resolve a PO Token from cache, manual provider, or `bgutil` HTTP sidecar.
    pub async fn resolve(&self, req: &PoTokenRequest) -> Option<PoTokenResponse> {
        let key = cache_key_for_request(req);
        if !req.bypass_cache
            && let Ok(Some(po_token)) = self.cache.get(&key)
        {
            return Some(PoTokenResponse {
                po_token,
                expires_at: None,
            });
        }

        let resolved = if self.manual.is_available()
            && let Ok(resp) = self.manual.request_pot(req)
        {
            Some(resp)
        } else {
            self.bgutil.get_pot(req).await
        };

        if let Some(ref resp) = resolved
            && !resp.po_token.trim().is_empty()
        {
            if let Some(exp) = resp.expires_at {
                let _ = self.cache.store(key, resp.po_token.clone(), Some(exp));
            } else {
                let _ = self.cache.store_with_ttl(
                    key,
                    resp.po_token.clone(),
                    Duration::from_secs(DEFAULT_POT_TTL_SECS),
                );
            }
        }
        resolved
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use ytdlp_extractors::youtube::PoTokenContext;
    use ytdlp_net::networking::ReqwestHandler;
    use ytdlp_net::networking::reqwest_handler::ReqwestConfig;

    fn test_director() -> Arc<RequestDirector> {
        let mut director = RequestDirector::new();
        director.add_handler(Arc::new(ReqwestHandler::new(ReqwestConfig::default())));
        Arc::new(director)
    }

    #[tokio::test]
    async fn bgutil_http_client_pings_and_fetches_pot_then_caches() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = [0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let (status, body) = if first_line.starts_with("GET /ping ") {
                    ("200 OK", r#"{"status":"ok","version":"2.0.2"}"#)
                } else if first_line.starts_with("POST /get_pot ") {
                    assert!(req.contains("jNQXAC9IVRw"));
                    ("200 OK", r#"{"po_token":"BGUTIL_POT_TOKEN_XYZ"}"#)
                } else {
                    ("404 Not Found", r#"{"error":"not found"}"#)
                };
                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                sock.write_all(resp.as_bytes()).await.unwrap();
            }
        });

        let mut opts = EngineOptions::default();
        opts.extractor_args.insert(
            "youtubepot-bgutilhttp".to_owned(),
            [("base_url".to_owned(), vec![format!("http://{addr}")])]
                .into_iter()
                .collect(),
        );

        let resolver = YoutubePotResolver::from_engine_options(&opts, test_director());
        let mut req = PoTokenRequest::new(
            PoTokenContext::Player,
            json!({"client": {"clientName": "WEB"}}),
        );
        req.video_id = Some("jNQXAC9IVRw".to_owned());

        let first = resolver
            .resolve(&req)
            .await
            .expect("token from mock server");
        assert_eq!(first.po_token, "BGUTIL_POT_TOKEN_XYZ");

        // Second identical resolve hits LRU cache (server only accepted 2 connections: /ping + /get_pot).
        let second = resolver.resolve(&req).await.expect("cached token");
        assert_eq!(second.po_token, "BGUTIL_POT_TOKEN_XYZ");
        server.await.unwrap();
    }

    #[tokio::test]
    async fn bgutil_http_client_fails_fast_when_unreachable() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let unused_addr = listener.local_addr().unwrap();
        drop(listener);

        let client = BgUtilHttpClient::new(test_director(), Some(&format!("http://{unused_addr}")));
        let req = PoTokenRequest::new(
            PoTokenContext::Gvs,
            json!({"client": {"clientName": "WEB"}}),
        );
        assert!(client.get_pot(&req).await.is_none());
        assert!(!client.is_available().await);
    }
}
