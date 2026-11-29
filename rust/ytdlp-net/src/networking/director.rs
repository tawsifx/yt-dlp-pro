use std::sync::Arc;

use async_trait::async_trait;

use super::error::NetError;
use super::request::{Request, Response};

/// Pluggable transport handler trait matching `yt_dlp/networking/common.py::RequestHandler`.
#[async_trait]
pub trait RequestHandler: Send + Sync {
    fn rh_name(&self) -> &str;

    fn rh_key(&self) -> &str {
        self.rh_name()
    }

    /// Validates whether this handler can process `request`.
    /// Should return `Err(NetError::UnsupportedRequest(_))` if unsupported.
    fn validate(&self, request: &Request) -> Result<(), NetError>;

    /// Executes the request and returns a `Response` (or `NetError` on failure/non-2xx).
    async fn send(&self, request: &Request) -> Result<Response, NetError>;
}

/// Preference scoring function for `RequestDirector` handler selection.
pub type PreferenceFn = Arc<dyn Fn(&dyn RequestHandler, &Request) -> i32 + Send + Sync>;

/// Routes requests to registered `RequestHandler`s ordered by preference.
#[derive(Default)]
pub struct RequestDirector {
    handlers: Vec<(String, Arc<dyn RequestHandler>)>,
    preferences: Vec<PreferenceFn>,
}

impl RequestDirector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers or replaces a handler by its `rh_key()`.
    pub fn add_handler(&mut self, handler: Arc<dyn RequestHandler>) {
        let key = handler.rh_key().to_string();
        if let Some(slot) = self.handlers.iter_mut().find(|(k, _)| k == &key) {
            slot.1 = handler;
        } else {
            self.handlers.push((key, handler));
        }
    }

    /// Registers a preference scoring function.
    pub fn add_preference(&mut self, pref: PreferenceFn) {
        self.preferences.push(pref);
    }

    fn sorted_handlers(&self, request: &Request) -> Vec<Arc<dyn RequestHandler>> {
        let mut scored: Vec<(i32, usize, Arc<dyn RequestHandler>)> = self
            .handlers
            .iter()
            .enumerate()
            .map(|(idx, (_, h))| {
                let score: i32 = self
                    .preferences
                    .iter()
                    .map(|p| p(h.as_ref(), request))
                    .sum();
                (score, idx, Arc::clone(h))
            })
            .collect();
        // Higher preference first; preserve insertion order on ties.
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        scored.into_iter().map(|(_, _, h)| h).collect()
    }

    /// Sends a request through the highest-preference supporting handler.
    pub async fn send(&self, request: &Request) -> Result<Response, NetError> {
        if self.handlers.is_empty() {
            return Err(NetError::InvalidRequest(
                "No request handlers configured".to_string(),
            ));
        }

        let mut unsupported_reasons = Vec::new();
        for handler in self.sorted_handlers(request) {
            if let Err(err) = handler.validate(request) {
                match err {
                    NetError::UnsupportedRequest(reason) => {
                        unsupported_reasons.push(format!("{reason} ({})", handler.rh_name()));
                        continue;
                    }
                    other => return Err(other),
                }
            }
            return handler.send(request).await;
        }

        Err(NetError::NoSupportingHandlers(
            unsupported_reasons.join(", "),
        ))
    }
}
