//! Proof-of-Origin Token (`pot`) types and thread-safe `MemoryLruCache`.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::model::ExtractorError;

/// Context for which a PO Token is requested (`yt_dlp/extractor/youtube/pot/provider.py`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PoTokenContext {
    Gvs,
    Player,
    Subs,
}

/// Request parameters passed to a [`PoTokenProvider`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoTokenRequest {
    pub context: PoTokenContext,
    pub innertube_context: Value,
    pub innertube_host: Option<String>,
    pub session_index: Option<String>,
    pub player_url: Option<String>,
    pub is_authenticated: bool,
    pub visitor_data: Option<String>,
    pub data_sync_id: Option<String>,
    pub video_id: Option<String>,
    pub gvs_bind_to_video_id: bool,
    pub bypass_cache: bool,
    pub request_proxy: Option<String>,
    pub request_timeout_secs: Option<f64>,
    pub request_verify_tls: bool,
}

impl PoTokenRequest {
    /// Create a minimal `PoTokenRequest` for a given context and Innertube client context JSON.
    pub fn new(context: PoTokenContext, innertube_context: Value) -> Self {
        Self {
            context,
            innertube_context,
            innertube_host: None,
            session_index: None,
            player_url: None,
            is_authenticated: false,
            visitor_data: None,
            data_sync_id: None,
            video_id: None,
            gvs_bind_to_video_id: false,
            bypass_cache: false,
            request_proxy: None,
            request_timeout_secs: None,
            request_verify_tls: true,
        }
    }
}

/// Response returned by a [`PoTokenProvider`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoTokenResponse {
    pub po_token: String,
    /// Unix timestamp (seconds) at which the token expires, if known.
    pub expires_at: Option<u64>,
}

/// Trait for PO Token providers.
pub trait PoTokenProvider: Send + Sync {
    fn provider_name(&self) -> &'static str;
    fn is_available(&self) -> bool;
    fn request_pot(&self, request: &PoTokenRequest) -> Result<PoTokenResponse, ExtractorError>;
}

#[derive(Debug, Clone)]
struct CacheEntry {
    value: String,
    expires_at: Option<u64>,
}

#[derive(Debug)]
struct LruInner {
    capacity: usize,
    map: HashMap<String, CacheEntry>,
    order: VecDeque<String>,
}

/// Thread-safe in-memory LRU cache with TTL expiration for PO Tokens.
#[derive(Debug)]
pub struct MemoryLruCache {
    inner: Mutex<LruInner>,
}

impl MemoryLruCache {
    /// Create a new `MemoryLruCache` with `capacity` maximum entries (minimum 1).
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Mutex::new(LruInner {
                capacity: capacity.max(1),
                map: HashMap::new(),
                order: VecDeque::new(),
            }),
        }
    }

    /// Retrieve a cached token if present and not expired. Updates LRU recency.
    pub fn get(&self, key: &str) -> Result<Option<String>, ExtractorError> {
        self.get_at(key, now_secs())
    }

    /// Retrieve a cached token at an explicit Unix timestamp `now` (useful for deterministic tests).
    pub fn get_at(&self, key: &str, now: u64) -> Result<Option<String>, ExtractorError> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| ExtractorError::PoToken("PO Token cache lock poisoned".to_owned()))?;

        let Some(entry) = guard.map.get(key).cloned() else {
            return Ok(None);
        };

        if let Some(exp) = entry.expires_at
            && now >= exp
        {
            guard.map.remove(key);
            guard.order.retain(|k| k != key);
            return Ok(None);
        }

        // Move to back (most recently used)
        guard.order.retain(|k| k != key);
        guard.order.push_back(key.to_owned());
        Ok(Some(entry.value))
    }

    /// Store a token with an optional `expires_at` Unix timestamp (seconds).
    pub fn store(
        &self,
        key: impl Into<String>,
        value: impl Into<String>,
        expires_at: Option<u64>,
    ) -> Result<(), ExtractorError> {
        let key = key.into();
        let entry = CacheEntry {
            value: value.into(),
            expires_at,
        };

        let mut guard = self
            .inner
            .lock()
            .map_err(|_| ExtractorError::PoToken("PO Token cache lock poisoned".to_owned()))?;

        if guard.map.contains_key(&key) {
            guard.order.retain(|k| k != &key);
        } else if guard.map.len() >= guard.capacity
            && let Some(oldest) = guard.order.pop_front()
        {
            guard.map.remove(&oldest);
        }

        guard.map.insert(key.clone(), entry);
        guard.order.push_back(key);
        Ok(())
    }

    /// Store a token with a relative TTL duration from now.
    pub fn store_with_ttl(
        &self,
        key: impl Into<String>,
        value: impl Into<String>,
        ttl: Duration,
    ) -> Result<(), ExtractorError> {
        let expires_at = now_secs().saturating_add(ttl.as_secs());
        self.store(key, value, Some(expires_at))
    }

    /// Remove an entry from the cache.
    pub fn delete(&self, key: &str) -> Result<bool, ExtractorError> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| ExtractorError::PoToken("PO Token cache lock poisoned".to_owned()))?;
        let removed = guard.map.remove(key).is_some();
        if removed {
            guard.order.retain(|k| k != key);
        }
        Ok(removed)
    }

    /// Number of entries currently in the cache.
    pub fn len(&self) -> Result<usize, ExtractorError> {
        let guard = self
            .inner
            .lock()
            .map_err(|_| ExtractorError::PoToken("PO Token cache lock poisoned".to_owned()))?;
        Ok(guard.map.len())
    }

    /// Returns `true` if the cache is empty.
    pub fn is_empty(&self) -> Result<bool, ExtractorError> {
        Ok(self.len()? == 0)
    }

    /// Clear all entries.
    pub fn clear(&self) -> Result<(), ExtractorError> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| ExtractorError::PoToken("PO Token cache lock poisoned".to_owned()))?;
        guard.map.clear();
        guard.order.clear();
        Ok(())
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Default TTL (6 hours) applied to cached PO Tokens without an explicit expiry.
pub const DEFAULT_POT_TTL_SECS: u64 = 6 * 3600;

/// Parsed manual `--extractor-args "youtube:po_token=..."` specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoTokenSpec {
    pub clients: Vec<String>,
    pub context: PoTokenContext,
    pub token: String,
}

impl PoTokenSpec {
    /// Parse a single PO Token spec (`[<client>[.<client2>...].]<context>+<token>`).
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let (left, token) = trimmed.split_once('+')?;
        let token = token.trim();
        if token.is_empty() {
            return None;
        }
        let (clients_part, ctx_str) = match left.rsplit_once('.') {
            Some((c, ctx)) => (c, ctx),
            None => ("web", left),
        };
        let context = match ctx_str.trim().to_ascii_lowercase().as_str() {
            "gvs" => PoTokenContext::Gvs,
            "player" => PoTokenContext::Player,
            "subs" => PoTokenContext::Subs,
            _ => return None,
        };
        let clients: Vec<String> = clients_part
            .split(',')
            .map(|c| normalize_client_key(c.trim()))
            .filter(|c| !c.is_empty())
            .collect();
        Some(Self {
            clients: if clients.is_empty() {
                vec!["all".to_owned()]
            } else {
                clients
            },
            context,
            token: token.to_owned(),
        })
    }

    /// Check if this spec applies to `req` based on context and Innertube client name.
    pub fn matches(&self, req: &PoTokenRequest) -> bool {
        if self.context != req.context {
            return false;
        }
        if self.clients.iter().any(|c| c == "all" || c == "*") {
            return true;
        }
        let client_name = req
            .innertube_context
            .get("client")
            .and_then(|c| c.get("clientName"))
            .and_then(Value::as_str)
            .map(normalize_client_key)
            .unwrap_or_default();
        self.clients.iter().any(|c| c == &client_name)
    }
}

fn normalize_client_key(raw: &str) -> String {
    raw.to_ascii_lowercase().replace('-', "_")
}

/// Static PO Token provider backed by user-supplied `--extractor-args "youtube:po_token=..."`.
#[derive(Debug, Default, Clone)]
pub struct ManualPoTokenProvider {
    pub specs: Vec<PoTokenSpec>,
}

impl ManualPoTokenProvider {
    /// Parse a list of raw `po_token` extractor-arg values (comma-separated or multi-arg).
    pub fn from_args(args: &[String]) -> Self {
        let mut specs = Vec::new();
        for arg in args {
            for part in arg.split(',') {
                if let Some(spec) = PoTokenSpec::parse(part) {
                    specs.push(spec);
                }
            }
        }
        Self { specs }
    }
}

impl PoTokenProvider for ManualPoTokenProvider {
    fn provider_name(&self) -> &'static str {
        "manual"
    }

    fn is_available(&self) -> bool {
        !self.specs.is_empty()
    }

    fn request_pot(&self, request: &PoTokenRequest) -> Result<PoTokenResponse, ExtractorError> {
        for spec in &self.specs {
            if spec.matches(request) {
                return Ok(PoTokenResponse {
                    po_token: spec.token.clone(),
                    expires_at: None,
                });
            }
        }
        Err(ExtractorError::PoToken(format!(
            "No manual PO Token configured for context {:?}",
            request.context
        )))
    }
}

/// Health-check response from a `bgutil-ytdlp-pot-provider` HTTP server (`GET /ping`).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BgUtilPingResponse {
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub server_uptime: Option<f64>,
}

/// Request JSON sent to `bgutil-ytdlp-pot-provider` (`POST /get_pot`).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct BgUtilGetPotRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_binding: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy: Option<String>,
    pub bypass_cache: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_address: Option<String>,
}

/// Response JSON returned by `bgutil-ytdlp-pot-provider` (`POST /get_pot`).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BgUtilGetPotResponse {
    #[serde(default)]
    pub po_token: Option<String>,
    #[serde(default, rename = "poToken")]
    pub po_token_camel: Option<String>,
    #[serde(default)]
    pub content_binding: Option<String>,
    #[serde(default)]
    pub expires_at: Option<u64>,
    #[serde(default)]
    pub error: Option<String>,
}

impl BgUtilGetPotResponse {
    /// Extract non-empty token string from either `po_token` or `poToken`.
    pub fn token(&self) -> Option<&str> {
        self.po_token
            .as_deref()
            .or(self.po_token_camel.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}

/// Choose the content-binding identifier expected by `bgutil` (`video_id` or `visitor_data`).
pub fn select_content_binding(req: &PoTokenRequest) -> Option<String> {
    if req.context == PoTokenContext::Player || req.gvs_bind_to_video_id {
        req.video_id.clone().or_else(|| req.visitor_data.clone())
    } else if req.is_authenticated {
        req.data_sync_id
            .clone()
            .or_else(|| req.visitor_data.clone())
            .or_else(|| req.video_id.clone())
    } else {
        req.visitor_data.clone().or_else(|| req.video_id.clone())
    }
}

/// Build a [`BgUtilGetPotRequest`] payload from a [`PoTokenRequest`].
pub fn build_bgutil_get_pot_request(req: &PoTokenRequest) -> BgUtilGetPotRequest {
    BgUtilGetPotRequest {
        content_binding: select_content_binding(req),
        proxy: req.request_proxy.clone(),
        bypass_cache: req.bypass_cache,
        source_address: None,
    }
}

/// Build deterministic cache key for [`MemoryLruCache`].
pub fn cache_key_for_request(req: &PoTokenRequest) -> String {
    let client_name = req
        .innertube_context
        .get("client")
        .and_then(|c| c.get("clientName"))
        .and_then(Value::as_str)
        .unwrap_or("unknown");
    let binding = select_content_binding(req).unwrap_or_default();
    format!(
        "{:?}:{}:{}:{}",
        req.context, client_name, binding, req.is_authenticated
    )
}

/// Coordinates [`MemoryLruCache`] lookup and ordered synchronous [`PoTokenProvider`]s.
pub struct PoTokenManager {
    pub cache: MemoryLruCache,
    pub default_ttl: Duration,
    providers: Vec<Box<dyn PoTokenProvider>>,
}

impl PoTokenManager {
    /// Create a new [`PoTokenManager`] with the given LRU cache capacity.
    pub fn new(capacity: usize) -> Self {
        Self {
            cache: MemoryLruCache::new(capacity),
            default_ttl: Duration::from_secs(DEFAULT_POT_TTL_SECS),
            providers: Vec::new(),
        }
    }

    /// Register an additional [`PoTokenProvider`] in priority order.
    pub fn add_provider(&mut self, provider: Box<dyn PoTokenProvider>) {
        self.providers.push(provider);
    }

    /// Resolve a PO Token from cache or registered providers, storing successful results in cache.
    pub fn resolve(&self, req: &PoTokenRequest) -> Option<PoTokenResponse> {
        let key = cache_key_for_request(req);
        if !req.bypass_cache
            && let Ok(Some(tok)) = self.cache.get(&key)
        {
            return Some(PoTokenResponse {
                po_token: tok,
                expires_at: None,
            });
        }

        for provider in &self.providers {
            if !provider.is_available() {
                continue;
            }
            if let Ok(resp) = provider.request_pot(req)
                && !resp.po_token.trim().is_empty()
            {
                if let Some(exp) = resp.expires_at {
                    let _ = self.cache.store(key, resp.po_token.clone(), Some(exp));
                } else {
                    let _ = self
                        .cache
                        .store_with_ttl(key, resp.po_token.clone(), self.default_ttl);
                }
                return Some(resp);
            }
        }
        None
    }
}
