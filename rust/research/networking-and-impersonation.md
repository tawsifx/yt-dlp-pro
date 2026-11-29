# Networking, WebSockets & TLS/Browser Impersonation Research

Primary-source audit of `requests`/`urllib3`, `websockets`, and `curl-cffi` in `yt_dlp/networking/` with concrete Rust crate recommendations and semantic traps.

---

## 1. `requests` / `urllib3`

### Primary-Source Usages (`yt_dlp/`)
- **Dependency import**: `yt_dlp/dependencies/__init__.py:59-67` imports `urllib3` and `requests` (both optional, falling back to `urllib` handler if absent).
- **Version gates**: `yt_dlp/networking/_requests.py:19-27` enforces `urllib3 >= 2.0.2` and `requests >= 2.32.2` (`0x023202`).
- **Custom HTTPAdapter & SSLContext**: `yt_dlp/networking/_requests.py:160-191` `RequestsHTTPAdapter` injects yt-dlp's custom `ssl_context` (`yt_dlp/networking/_helper.py:102-154`: `CERT_REQUIRED`, ALPN `['http/1.1']`, `SSLKEYLOGFILE`, `legacy_support` / `SSL_OP_LEGACY_SERVER_CONNECT`, custom cipher string, client cert + password) and `source_address`.
- **Redirect & URL normalization**: `yt_dlp/networking/_requests.py:194-219` `RequestsSession.rebuild_method` / `rebuild_auth` overrides `requests`'s redirect behavior using `get_redirect_method` (`yt_dlp/networking/_helper.py:86-99`: 301/302 POST->GET, 303 non-HEAD->GET, **keeps headers/body on other redirects**) and calls `normalize_url(prepared_request.url)` to resolve dot segments.
- **Lowercase percent-encoding preservation**: `yt_dlp/networking/_requests.py:68-105` monkey-patches `urllib3.util.url._PERCENT_RE` so lowercase `%xx` in URLs is **not** uppercased (some servers compare percent-encoded URLs case-sensitively).
- **Proxy + SOCKS**: `yt_dlp/networking/_requests.py:110-111, 173-178, 371-418` implements `SocksHTTPConnection` / `SocksHTTPSConnection` / `SocksProxyManager` using yt-dlp's `socks` module, and sets `session.trust_env = False` (`_requests.py:306`) so yt-dlp controls proxy selection.
- **Keep-alive, cookies, streaming, retries**: `yt_dlp/networking/_requests.py:294-333` disables `urllib3` automatic retries (`Retry(False)`), uses `CaseInsensitiveDict` headers, attaches `cookiejar`, streams responses (`stream=True`), and maps `SSLError` (`CERTIFICATE_VERIFY_FAILED` -> `CertificateVerifyError`), `ProxyError`, `TooManyRedirects` -> `HTTPError(..., redirect_loop=True)`, and `IncompleteRead`.

### Recommended Rust Crates
- **`reqwest`** (with `rustls-tls`, `cookies`, `socks`, `gzip`, `deflate`, `brotli`, `stream` features; `tokio` runtime).
  - Supports streaming (`Response::bytes_stream()`), custom `redirect::Policy`, `local_address` (`source_address`), per-client `Proxy::custom`, client certificates (`Identity`), and `danger_accept_invalid_certs` (`--no-check-certificate`).

### Semantic Traps
1. **HTTP errors are exceptions in `yt-dlp`, not `Ok(Response)`**: `yt_dlp/networking/_requests.py:360-361` raises `HTTPError(res)` for any status outside `200..300`. `reqwest` returns `Ok(Response)` for 4xx/5xx; the adapter must check `status.is_success()` and still expose the response body/headers on `HTTPError`.
2. **Case-sensitive percent-encoding in URLs**: `reqwest` / `url::Url` normalizes some URL components. Verify that signed CDN URLs with lowercase `%2f`/`%3d` are not mutated before transmission (e.g., via `url::Url` vs raw `http::Uri`).
3. **Redirect header/body preservation**: `yt_dlp/networking/_requests.py:202-207` preserves `Authorization`/headers/body on 307/308 and custom redirects; `reqwest`'s default redirect policy strips sensitive headers on cross-host redirects. Match `get_redirect_method` explicitly with `reqwest::redirect::Policy::custom`.
4. **Retries disabled at transport layer**: `yt-dlp` handles retries in its own extractor/downloader layer (`Retry(False)` at `_requests.py:299`). Do not enable automatic retries in `reqwest`.
5. **Legacy SSL (`--legacy-server-connect`)**: `rustls` intentionally does not support insecure legacy renegotiation (`SSL_OP_LEGACY_SERVER_CONNECT`). If `--legacy-server-connect` is required, either conditionally use `native-tls` / `openssl` or document the limitation.

---

## 2. `websockets`

### Primary-Source Usages (`yt_dlp/`)
- **Dependency import**: `yt_dlp/dependencies/__init__.py:54-57` imports `websockets`.
- **Version gate**: `yt_dlp/networking/_websockets.py:35-38` requires `websockets >= 13.0` (and passes `legacy=True` for `>= 17.1` at line `171`).
- **Connection & Proxy**: `yt_dlp/networking/_websockets.py:91-194` `WebsocketsRH`:
  - Supports `ws` and `wss` (`_SUPPORTED_URL_SCHEMES`), and `socks4`/`socks4a`/`socks5`/`socks5h` proxies (`_SUPPORTED_PROXY_SCHEMES`).
  - Manually opens a TCP/SOCKS socket via `create_connection` / `create_socks_proxy_socket` (`_websockets.py:145-157`) with `source_address` and `timeout`, wraps with `_make_sslcontext`, and passes `sock=sock` to `websockets.sync.client.connect(...)` (`_websockets.py:159-172`) with `user_agent_header=None` and `close_timeout=0`.
  - Injects `Cookie` header from `cookiejar` in `_prepare_headers` (`_websockets.py:128-133`).
  - Wraps `send()`/`recv()` in `WebsocketsResponseAdapter` (`_websockets.py:54-88`), translating `InvalidStatus` -> `HTTPError`, `InvalidURI` -> `RequestError`, `SSLCertVerificationError` -> `CertificateVerifyError`, `SocksProxyError` -> `ProxyError`, and `WebSocketException` -> `TransportError`.

### Recommended Rust Crates
- **`tokio-tungstenite`** (with `rustls-tls-webpki-roots` or `rustls-tls-native-roots`) + **`tokio-socks`** (for SOCKS4/SOCKS5 proxy tunneling before the TLS/WS handshake).

### Semantic Traps
1. **Default `User-Agent` suppression**: `yt_dlp/networking/_websockets.py:164` passes `user_agent_header=None` so `websockets` doesn't inject its own `User-Agent` header; `yt-dlp` supplies headers explicitly. Ensure `tokio-tungstenite` uses only the merged `yt-dlp` headers.
2. **Non-blocking close (`close_timeout=0`)**: `_websockets.py:166` sets `close_timeout=0` to prevent `yt-dlp` from hanging on servers that don't ACK WebSocket close frames.
3. **Handshake HTTP error body**: `_websockets.py:184-192` captures `e.response.body`, `headers`, `status_code`, and `reason_phrase` into `HTTPError`. With `tokio-tungstenite::connect_async`, `Error::Http(Response<Option<Vec<u8>>>)` provides the same handshake response.

---

## 3. `curl-cffi` (TLS & Browser Impersonation)

### Primary-Source Usages (`yt_dlp/`)
- **Impersonation abstraction**: `yt_dlp/networking/impersonate.py:15-155`:
  - `ImpersonateTarget(client, version, os, os_version)` (`impersonate.py:15-58`) parsed from `<client>[-<version>][:<os>[-<os_version>]]` and matched via wildcard `None` (`__contains__`).
  - `ImpersonateRequestHandler` (`impersonate.py:61-149`) strips default `std_headers` (`User-Agent`, `Accept`, etc.) so the impersonation engine supplies browser-accurate headers (`impersonate.py:138-143`), optionally preserving header casing (`keep_header_casing`).
  - `impersonate_preference` (`impersonate.py:151-155`) boosts handler priority to `1000` whenever `--impersonate` or `request.extensions['impersonate']` is set (otherwise `curl_cffi_preference` is `-100` at `_curlcffi.py:361`).
- **`curl_cffi` handler**: `yt_dlp/networking/_curlcffi.py:30-361`:
  - Supports `curl_cffi` `0.5.10` or `0.10.x..0.17.x` (`_curlcffi.py:36-38`).
  - Maps ~35 browser profiles (`BROWSER_TARGETS` at `_curlcffi.py:116-192`: Chrome 99–152, Edge 99/101, Safari 15.3–27.0 + iOS, Firefox 133–155, Tor 14.5), deprioritizing mobile OSes and unreliable targets (`_DEPRIORITIZED_TARGETS` at `_curlcffi.py:207-210`).
  - Configures proxies (`NOPROXY`, `HTTPPROXYTUNNEL` for HTTPS, `PROXY_CAINFO = certifi.where()`), client certs (`SSLCERT`, `SSLKEY`, `KEYPASSWD`), `LOW_SPEED_LIMIT=1` / `LOW_SPEED_TIME=ceil(timeout)` as read timeout (`_curlcffi.py:272-316`), `max_redirects=5`, and `stream=True`.
  - Streams via `CurlCFFIResponseReader` (`_curlcffi.py:44-84`), closing promptly when exhausted because `curl_cffi` only allows one open response per thread (`_curlcffi.py:70-73`).

### Rust Crate Comparison: `reqwest` vs `wreq` / `rquest` vs `impit`

| Crate | Mechanism | TLS/H2 Fingerprinting | Maintenance & Ergonomics | Fit for `yt-dlp-rs` |
| --- | --- | --- | --- | --- |
| **`reqwest`** | `rustls` / `native-tls` | None (generic Rust TLS/H2 fingerprint; fails Cloudflare/Akamai JA3/JA4 checks) | Industry standard, pure Rust (`rustls`), rock-solid | **Primary default HTTP client** (replaces `requests`/`urllib3`), **cannot** replace `curl-cffi` |
| **`wreq`** (successor to `rquest`) | BoringSSL + custom `hyper` fork (`wreq-util` `Emulation` profiles) | Full JA3/JA4 TLS + HTTP/2 SETTINGS/WINDOW_UPDATE/header-order emulation for Chrome, Firefox, Safari, Edge, OkHttp | Actively maintained pure-Rust/BoringSSL stack; `rquest` was renamed/superseded by `wreq` | **Best native Rust replacement for `curl-cffi`** |
| **`rquest`** | Older name for `wreq` | Same BoringSSL + `hyper` approach | Superseded by `wreq` (some versions yanked/archived) | Avoid in favor of `wreq` |
| **`impit`** (Apify) | `rustls` + `h2` / `reqwest`-like with browser profiles | Good HTTP/2 + header profiles, but `rustls`-based TLS customization is narrower than BoringSSL (`curl-impersonate` / `wreq`) | Newer, smaller ecosystem, fewer browser targets | Viable fallback if BoringSSL build is unwanted, but weaker TLS parity |

### Recommendation
1. Use **`reqwest`** (`rustls-tls`) as the default HTTP handler (replacing `RequestsRH` / `UrllibRH`).
2. Use **`wreq`** + **`wreq-util`** behind a Cargo feature flag (e.g. `impersonate`, enabled by default) to implement `ImpersonateRequestHandler` (replacing `CurlCFFIRH`). Keep `ImpersonateTarget` resolution (`client-version:os-os_version` matching) in `yt-dlp-rs` and map resolved targets to `wreq_util::Emulation` variants.

### Semantic Traps
1. **Build-time dependency for `wreq`**: `wreq` compiles BoringSSL (`boring-sys2`), which requires `cmake` and a C/C++ compiler (or `clang`/LLVM on some targets) at build time. Gate it behind a feature flag so minimal builds can still compile with pure-Rust `reqwest`.
2. **Stripping `std_headers` when impersonating**: `yt_dlp/networking/impersonate.py:138-143` removes default `User-Agent`/`Accept` headers so the impersonation target's real browser headers are sent instead; failing to do so breaks fingerprint consistency.
3. **Target resolution & deprecation**: `yt_dlp/networking/_curlcffi.py:224-240` sorts targets by `(not deprioritized, desktop > mobile, chrome > safari > firefox > edge > tor, newest version)` so `--impersonate chrome` picks the newest desktop Chrome, not Chrome Android or a broken version. Replicate this exact ranking in Rust.
4. **Read timeout semantics**: `_curlcffi.py:314-315` uses `LOW_SPEED_LIMIT=1` + `LOW_SPEED_TIME=ceil(timeout)` (per-read inactivity timeout, not total request timeout). Ensure `wreq`/`reqwest` uses `.read_timeout(timeout)` rather than `.timeout(timeout)` for large media downloads!
