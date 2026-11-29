use bytes::Bytes;
use http::HeaderMap;
use thiserror::Error;

/// Errors returned by the networking layer.
#[derive(Debug, Error)]
pub enum NetError {
    /// Non-2xx HTTP response, preserving status code, headers, and body.
    #[error("HTTP Error {status}: {reason}{}", if *.redirect_loop { " (redirect loop detected)" } else { "" })]
    HttpError {
        status: u16,
        reason: String,
        url: String,
        headers: Box<HeaderMap>,
        body: Bytes,
        redirect_loop: bool,
    },

    /// Generic transport failure (connection, timeout, DNS, etc.).
    #[error("Transport error: {0}")]
    TransportError(String),

    /// TLS/SSL failure.
    #[error("SSL error: {0}")]
    SslError(String),

    /// TLS certificate verification failure.
    #[error("Certificate verification failed: {0}")]
    CertificateVerifyError(String),

    /// Proxy connection or configuration error.
    #[error("Proxy error: {0}")]
    ProxyError(String),

    /// Stream ended before expected Content-Length bytes were received.
    #[error("Incomplete read: {partial} bytes read{}", expected.map(|e| format!(", {e} expected")).unwrap_or_default())]
    IncompleteRead { partial: u64, expected: Option<u64> },

    /// Handler cannot process the given request (scheme, proxy, extension).
    #[error("Unsupported request: {0}")]
    UnsupportedRequest(String),

    /// No registered handler could process the request.
    #[error("Unable to handle request: {0}")]
    NoSupportingHandlers(String),

    /// Invalid URL or header value.
    #[error("Invalid request: {0}")]
    InvalidRequest(String),

    /// Netscape cookie parsing/serialization error.
    #[error("Cookie error: {0}")]
    CookieError(String),

    /// I/O error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl NetError {
    /// Returns the HTTP status code if this is an `HttpError`.
    pub fn status(&self) -> Option<u16> {
        match self {
            Self::HttpError { status, .. } => Some(*status),
            _ => None,
        }
    }

    /// Returns the HTTP response body if this is an `HttpError`.
    pub fn body(&self) -> Option<&Bytes> {
        match self {
            Self::HttpError { body, .. } => Some(body),
            _ => None,
        }
    }
}
