use std::collections::HashMap;
use std::pin::Pin;
use std::time::Duration;

use bytes::Bytes;
use futures::Stream;
use futures::StreamExt;
use http::HeaderMap;
use url::Url;

use super::cookies::CookieJar;
use super::error::NetError;

/// HTTP methods supported by `Request`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HttpMethod {
    Get,
    Head,
    Post,
    Put,
    Patch,
    Delete,
    Options,
}

impl HttpMethod {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Head => "HEAD",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Options => "OPTIONS",
        }
    }

    /// Implements `yt_dlp/networking/_helper.py::get_redirect_method`.
    pub fn redirect_method(self, status: u16) -> Self {
        if status == 303 && self != Self::Head {
            return Self::Get;
        }
        if (status == 301 || status == 302) && self == Self::Post {
            return Self::Get;
        }
        self
    }
}

/// Outgoing HTTP request matching `yt_dlp/networking/common.py::Request`.
#[derive(Debug, Clone)]
pub struct Request {
    pub url: String,
    pub method: HttpMethod,
    pub headers: HeaderMap,
    pub body: Option<Bytes>,
    pub proxies: HashMap<String, String>,
    pub timeout: Option<Duration>,
    pub cookie_jar: Option<CookieJar>,
}

impl Request {
    pub fn new(url: impl Into<String>) -> Result<Self, NetError> {
        let mut raw = url.into();
        if raw.starts_with("//") {
            raw = format!("http:{raw}");
        }
        // Validate URL while preserving original string (including lowercase %xx).
        let _ = Url::parse(&raw).map_err(|e| NetError::InvalidRequest(e.to_string()))?;
        Ok(Self {
            url: raw,
            method: HttpMethod::Get,
            headers: HeaderMap::new(),
            body: None,
            proxies: HashMap::new(),
            timeout: None,
            cookie_jar: None,
        })
    }

    pub fn get(url: impl Into<String>) -> Result<Self, NetError> {
        Self::new(url)
    }

    pub fn head(url: impl Into<String>) -> Result<Self, NetError> {
        let mut req = Self::new(url)?;
        req.method = HttpMethod::Head;
        Ok(req)
    }

    pub fn post(url: impl Into<String>, body: impl Into<Bytes>) -> Result<Self, NetError> {
        let mut req = Self::new(url)?;
        req.method = HttpMethod::Post;
        req.body = Some(body.into());
        Ok(req)
    }

    pub fn with_method(mut self, method: HttpMethod) -> Self {
        self.method = method;
        self
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Result<Self, NetError> {
        let header_name = http::header::HeaderName::from_bytes(name.as_bytes())
            .map_err(|e| NetError::InvalidRequest(e.to_string()))?;
        let header_value = http::header::HeaderValue::from_str(value)
            .map_err(|e| NetError::InvalidRequest(e.to_string()))?;
        self.headers.insert(header_name, header_value);
        Ok(self)
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    pub fn with_proxy(mut self, scheme: impl Into<String>, proxy_url: impl Into<String>) -> Self {
        self.proxies.insert(scheme.into(), proxy_url.into());
        self
    }
}

pub type ByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, NetError>> + Send>>;

/// Streaming HTTP response matching `yt_dlp/networking/common.py::Response`.
pub struct Response {
    pub url: String,
    pub status: u16,
    pub reason: String,
    pub headers: HeaderMap,
    stream: Option<ByteStream>,
    buffered: Option<Bytes>,
}

impl Response {
    pub fn from_stream(
        url: String,
        status: u16,
        reason: String,
        headers: HeaderMap,
        stream: ByteStream,
    ) -> Self {
        Self {
            url,
            status,
            reason,
            headers,
            stream: Some(stream),
            buffered: None,
        }
    }

    pub fn from_bytes(
        url: String,
        status: u16,
        reason: String,
        headers: HeaderMap,
        body: Bytes,
    ) -> Self {
        Self {
            url,
            status,
            reason,
            headers,
            stream: None,
            buffered: Some(body),
        }
    }

    /// Returns the first header value matching `name` (case-insensitive).
    pub fn get_header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }

    /// Consumes the response stream and returns the full body as `Bytes`.
    pub async fn bytes(mut self) -> Result<Bytes, NetError> {
        if let Some(buf) = self.buffered.take() {
            return Ok(buf);
        }
        let Some(mut stream) = self.stream.take() else {
            return Ok(Bytes::new());
        };
        let mut out = Vec::new();
        while let Some(chunk) = stream.next().await {
            out.extend_from_slice(&chunk?);
        }
        Ok(Bytes::from(out))
    }

    /// Consumes the response stream and decodes the body as UTF-8 text.
    pub async fn text(self) -> Result<String, NetError> {
        let bytes = self.bytes().await?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    /// Takes ownership of the underlying byte stream for incremental reading.
    pub fn into_stream(mut self) -> ByteStream {
        if let Some(stream) = self.stream.take() {
            return stream;
        }
        let buf = self.buffered.take().unwrap_or_default();
        Box::pin(futures::stream::once(async move { Ok(buf) }))
    }
}
