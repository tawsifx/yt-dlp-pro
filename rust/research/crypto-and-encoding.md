# Crypto, Encoding, Certificates, XAttr & SecretStorage Research

Primary-source audit of `crypto`/`cryptodome`, `brotli`/`brotlicffi`, `certifi`, `xattr`, and `secretstorage` in `yt_dlp/` with concrete Rust crate recommendations and semantic traps.

---

## 1. `crypto` / `cryptodome` (`pycryptodomex`)

### Primary-Source Usages (`yt_dlp/`)
- **Dependency wrapper**: `yt_dlp/dependencies/Cryptodome.py:3-38` tries `import Cryptodome` first, then `import Crypto` (detecting legacy `pycrypto` at `yt_dlp/dependencies/Cryptodome.py:32-38` by calling `AES.new(b'abcdefghijklmnop')` without mode). Exports `AES`, `PKCS1_OAEP`, `Blowfish`, `PKCS1_v1_5`, `CMAC`, `SHA1`, `RSA`.
- **AES module (`yt_dlp/aes.py`)**:
  - `yt_dlp/aes.py:7-24`: `aes_cbc_decrypt_bytes` and `aes_gcm_decrypt_and_verify_bytes` delegate to `Cryptodome.AES` (`MODE_CBC`, `MODE_GCM`) when available, and fall back to pure-Python implementations (`aes_cbc_decrypt`, `aes_gcm_decrypt_and_verify`) when absent.
  - `yt_dlp/aes.py:26-27`: `aes_cbc_encrypt_bytes` always uses the pure-Python `aes_cbc_encrypt`.
  - `yt_dlp/aes.py:33-74`: `unpad_pkcs7`, `pkcs7_padding`, and `pad_block` (supports `'pkcs7'`, `'iso7816'`, `'whitespace'`, `'zero'`).
  - `yt_dlp/aes.py:76-244`: `aes_ecb_encrypt`, `aes_ecb_decrypt`, `aes_ctr_decrypt`, `aes_ctr_encrypt`, `aes_cbc_decrypt`, `aes_cbc_encrypt`, `aes_gcm_decrypt_and_verify`.
  - `yt_dlp/aes.py:286-312`: `aes_decrypt_text(data, password, key_size_bytes)` (base64 + custom key-derivation by encrypting first 16 bytes of zero-padded password + 8-byte nonce + AES-CTR).
- **AES callers**:
  - `yt_dlp/cookies.py:23-25, 475, 484, 518, 557, 1044-1060`: Decrypts Chromium/Chrome cookies using `aes_cbc_decrypt_bytes` + `unpad_pkcs7` (with `b' ' * 16` IV) and `aes_gcm_decrypt_and_verify_bytes`.
  - `yt_dlp/downloader/hls.py:10, 97`: Checks `Cryptodome.AES` for `#EXT-X-KEY:METHOD=AES-128` (warns/errors if fast AES is missing, though `fragment.py` handles decryption).
  - `yt_dlp/downloader/fragment.py:11, 363`: `unpad_pkcs7(aes_cbc_decrypt_bytes(frag_content, decrypt_info['KEY'], iv))`.
  - `yt_dlp/extractor/shemaroome.py:4, 72`: `unpad_pkcs7(aes_cbc_decrypt_bytes(url_data, key, iv))`.
  - `yt_dlp/extractor/adn.py:9, 107`: `unpad_pkcs7(aes_cbc_decrypt_bytes(...))`.
  - `yt_dlp/extractor/tencent.py:7, 38`: `aes_cbc_encrypt_bytes(...)`.
  - `yt_dlp/extractor/tube8.py:5, 71`: `aes_decrypt_text(...)`.
  - `yt_dlp/extractor/neteasemusic.py:9, 46`: `aes_ecb_encrypt(data, list(b'e82ckenh8dichen8'))` + `pkcs7_padding`.
  - `yt_dlp/extractor/abematv.py:14, 81`: `aes_ecb_decrypt(encvideokey, enckey)`.
  - `yt_dlp/extractor/anvato.py:9, 235`: `aes_encrypt` (single-block raw AES).
  - `yt_dlp/extractor/tarangplus.py:8, 99-102`: Direct `Cryptodome.AES.new(base64.b64decode(key), Cryptodome.AES.MODE_CBC, iv)`.
- **Non-AES `Cryptodome` callers (extractors)**:
  - `yt_dlp/extractor/ivi.py:5, 94, 108-109`: `Cryptodome.CMAC.new(self._LIGHT_KEY, ..., Cryptodome.Blowfish).hexdigest()`.
  - `yt_dlp/extractor/wrestleuniverse.py:8, 127-140`: `Cryptodome.RSA.generate(2048)` + `Cryptodome.PKCS1_OAEP.new(private_key, hashAlgo=Cryptodome.SHA1)` + `public_key().export_key('DER')`.
  - `yt_dlp/extractor/bilibili.py:15, 2234-2242`: `Cryptodome.RSA.importKey(...)` + `Cryptodome.PKCS1_v1_5.new(public_key).encrypt(...)`.

### Recommended Rust Crates
- **AES (core + `yt_dlp/aes.py`)**: `aes` + `cbc` + `ctr` + `ecb` + `aes-gcm` (RustCrypto crates). Note `cipher` trait (`BlockEncryptMut`, `BlockDecryptMut`, `KeyIvInit`, `StreamCipher`) provides zero-allocation, constant-time primitives.
- **Blowfish + CMAC (if `ivi.py` is ported later)**: `blowfish` + `cmac` (RustCrypto).
- **RSA PKCS1-OAEP / PKCS1-v1.5 (if `wrestleuniverse.py` / `bilibili.py` are ported later)**: `rsa` + `sha1` (RustCrypto).

### Semantic Traps
1. **Unpadded vs. PKCS#7-padded CBC**: `yt_dlp/aes.py:8-10, 151-172` `aes_cbc_decrypt_bytes` returns *raw* un-unpadded bytes; callers explicitly call `unpad_pkcs7` (`yt_dlp/aes.py:33-34`). In RustCrypto `cbc::Decryptor`, use `.decrypt_padded_vec_mut::<NoPadding>(...)` when matching `aes_cbc_decrypt_bytes`, and handle `unpad_pkcs7` separately (note `unpad_pkcs7` in Python does `data[:-data[-1]]` without validating padding bytes!).
2. **Non-standard AES-GCM nonce lengths**: `yt_dlp/aes.py:219-224` supports non-12-byte GCM nonces via GHASH. `aes-gcm` defaults to 96-bit (12-byte) nonces (`Aes128Gcm`, `Aes256Gcm`); if non-12-byte nonces are needed, parameterize `AesGcm<Aes128, U16>` or implement the GHASH J0 path.
3. **Partial-block ECB/CBC in pure-Python `aes.py`**: `yt_dlp/aes.py:96-112` `aes_ecb_decrypt` and `yt_dlp/aes.py:165-172` `aes_cbc_decrypt` zero-pad short trailing blocks and truncate to `len(data)`. Standard block ciphers error on non-multiple-of-16 input.
4. **`pad_block` modes**: `yt_dlp/aes.py:49-73` supports `'pkcs7'`, `'iso7816'`, `'whitespace'` (`0x20`), and `'zero'` (`0x00`). Implement `pad_block` directly to match all 4 modes.

---

## 2. `brotli` / `brotlicffi`

### Primary-Source Usages (`yt_dlp/`)
- **Dependency import**: `yt_dlp/dependencies/__init__.py:5-11` tries `import brotlicffi as brotli`, falls back to `import brotli`, else `None`.
- **`requests` handler**: `yt_dlp/networking/_requests.py:9, 65-66` appends `'br'` to `SUPPORTED_ENCODINGS` if `brotli is not None` (so `Accept-Encoding` advertises `br` and `urllib3`/`requests` transparently decompresses `Content-Encoding: br`).
- **`urllib` handler**: `yt_dlp/networking/_urllib.py:40, 48-50, 115-118, 158-159` appends `'br'` to `SUPPORTED_ENCODINGS`, registers `brotli.error` in `CONTENT_DECODE_ERRORS`, and calls `brotli.decompress(data)` when `Content-Encoding` contains `br` (iterating encodings in reverse order per RFC 9110).

### Recommended Rust Crates
- **`brotli`** (pure-Rust `brotli` crate, `brotli::Decompressor`) or enable `reqwest` feature `brotli` (which pulls in `async-compression` / `brotli` automatically for HTTP responses).

### Semantic Traps
1. **Empty payload handling**: `yt_dlp/networking/_urllib.py:115-118` explicitly returns `data` unchanged if `not data` (`b''`) before calling `brotli.decompress(data)`. Ensure empty bodies don't trigger decompression errors.
2. **Stacked `Content-Encoding`**: `yt_dlp/networking/_urllib.py:153-159` splits `Content-Encoding` on `,` and decodes in reverse order. If using `reqwest` with automatic decompression, verify how it handles multi-value `Content-Encoding` headers or decode manually when `raw` streaming is used.

---

## 3. `certifi`

### Primary-Source Usages (`yt_dlp/`)
- **Dependency import**: `yt_dlp/dependencies/__init__.py:14-23` imports `certifi` and sets `certifi = None` if `not os.path.exists(certifi.where())`.
- **SSL context creation**: `yt_dlp/networking/_helper.py:14, 23-26, 102-122` `ssl_load_certs(context, use_certifi=True)` loads `certifi.where()` when `certifi` is available and `use_certifi` is `True` (controlled by `--compat-options no-certifi` via `prefer_system_certs='no-certifi' in self.params['compat_opts']` at `yt_dlp/YoutubeDL.py:4357` and `yt_dlp/networking/common.py:256`).
- **`curl_cffi` proxy CA**: `yt_dlp/networking/_curlcffi.py:27, 289` sets `CurlOpt.PROXY_CAINFO` to `certifi.where()` because `curl_cffi` did not set proxy CA info automatically.
- **Legacy helper**: `yt_dlp/utils/_legacy.py:12, 31, 237`.

### Recommended Rust Crates
- **`rustls-native-certs`** (system trust store, matching `prefer_system_certs=True`) + **`webpki-roots`** (bundled Mozilla CA roots, matching `certifi`).
- In `reqwest`, `rustls-tls` (`default-tls` or `rustls-tls-webpki-roots` / `rustls-tls-native-roots`) handles both cleanly.

### Semantic Traps
1. **`--compat-options no-certifi` behavior**: By default, `yt-dlp` prefers `certifi` (Mozilla CA bundle) over OS certs (`use_certifi=True`), and falls back to OS certs only when `no-certifi` is set or `certifi` is absent. On macOS/corporate networks with custom root CAs, `webpki-roots` alone will reject enterprise CAs unless native certs are also loaded or `no-certifi` selects `rustls-native-certs`.
2. **Invalid/corrupt system certs on Windows**: `yt_dlp/networking/_helper.py:29-55` skips bad certs in Windows certificate stores; `rustls-native-certs` handles platform store quirks, but errors loading individual certs should log/warn rather than panic.

---

## 4. `xattr`

### Primary-Source Usages (`yt_dlp/`)
- **Dependency import**: `yt_dlp/dependencies/__init__.py:69-75` imports `xattr` (either `xattr` or `pyxattr`, tagging `pyxattr` with `_yt_dlp__identifier = 'pyxattr'` if `hasattr(xattr, 'set')`).
- **Low-level writer**: `yt_dlp/utils/_utils.py:4540-4589` `write_xattr(path, key, value)`:
  - On Windows (`os.name == 'nt'`): writes NTFS Alternate Data Stream `open(f'{path}:{key}', 'wb')` (`yt_dlp/utils/_utils.py:4545-4550`).
  - On Unix: tries `os.setxattr` (`4555-4556`), then `pyxattr.set` (`4557-4561`), then `xattr.setxattr` (`4562-4563`), then falls back to `setfattr` / `xattr` CLI binaries (`4572-4588`).
- **Postprocessor**: `yt_dlp/postprocessor/xattrpp.py:14-79` `XAttrMetadataPP` writes `user.xdg.referrer.url`, `user.dublincore.title`, `user.dublincore.date`, `user.dublincore.contributor`, `user.dublincore.format`, `user.dublincore.description`, and (only when `sys.platform == 'darwin'`, `xattrpp.py:57-61`) `com.apple.metadata:kMDItemWhereFroms` formatted as an Apple XML plist (`APPLE_PLIST_TEMPLATE`), then restores `mtime` via `try_utime`.

### Recommended Rust Crates
- **`xattr`** (`xattr::set(path, key, value)`): Idiomatic pure-Rust wrapper over macOS `setxattr`, Linux `setxattr`, and BSD `extattr_set_file`.

### Semantic Traps
1. **macOS-only `com.apple.metadata:kMDItemWhereFroms`**: `yt_dlp/postprocessor/xattrpp.py:57-60` skips this key on non-macOS (`sys.platform != 'darwin'`) because colons in xattr names fail on Linux/NTFS.
2. **Error classification (`NO_SPACE` / `VALUE_TOO_LONG`)**: `yt_dlp/postprocessor/xattrpp.py:66-76` distinguishes `ENOSPC`/`EDQUOT` (`NO_SPACE` -> warning) and `E2BIG`/`ERANGE` (`VALUE_TOO_LONG` -> warning) from unsupported filesystem (`ENOTSUP`/`EOPNOTSUPP` -> `PostProcessingError`). Map `std::io::Error::raw_os_error()` (`libc::ENOSPC`, `libc::EDQUOT`, `libc::E2BIG`, `libc::ERANGE`) accordingly.
3. **Windows ADS fallback**: The `xattr` crate does not write Windows NTFS Alternate Data Streams; on Windows, preserve the `std::fs::write(format!("{path}:{key}"), value)` path.

---

## 5. `secretstorage`

### Primary-Source Usages (`yt_dlp/`)
- **Dependency import**: `yt_dlp/dependencies/__init__.py:32-41` imports `secretstorage` (captures both `ImportError` and general `Exception` into `_SECRETSTORAGE_UNAVAILABLE_REASON`).
- **Linux GNOME Keyring cookie decryption**: `yt_dlp/cookies.py:30, 958-972` `_get_gnome_keyring_password(browser_keyring_name, logger)`:
  - Calls `secretstorage.dbus_init()`, `secretstorage.get_default_collection(con)`, iterates `col.get_all_items()`, and returns `item.get_secret()` (bytes) for the first item where `item.get_label() == f'{browser_keyring_name} Safe Storage'`.
  - Note: macOS uses `/usr/bin/security find-generic-password` (`yt_dlp/cookies.py:995-1010`), and KDE uses `kwallet-query` (`yt_dlp/cookies.py:935-955`).

### Recommended Rust Crates
- **`secret-service`** (with `rt-tokio-crypto-rust` or `rt-async-io-crypto-rust` feature) or **`keyring`** (if only `get_password` is needed, though `secret-service` directly mirrors `col.get_all_items()` + `item.get_label()`).
- On macOS (`aarch64-apple-darwin` Wave 0/1 target), `secretstorage` is **Linux-only** (`#[cfg(target_os = "linux")]`), so it is not compiled on macOS/Windows.

### Semantic Traps
1. **Label-based search across all items**: `yt_dlp/cookies.py:962-970` explicitly iterates `col.get_all_items()` and checks `item.get_label() == f'{browser_keyring_name} Safe Storage'` rather than querying by attributes, because Chromium stores its Safe Storage key without consistent D-Bus attributes across versions.
2. **Unlocked vs. locked collection**: `secretstorage.get_default_collection()` may return a locked collection; `secret-service` should check `collection.is_locked()` and unlock if needed, or return `b""` on failure without crashing.
