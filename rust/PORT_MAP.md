# Port map: yt-dlp-rs

2 of 17 units have a Rust port; no original changed since it was recorded.

## Ports

| Unit | Crate | In Rust | Kept in the original | Cases | Last diff | Original |
| --- | --- | --- | --- | ---: | ---: | --- |
| `yt_dlp/aes.py` | `rust/aes-rs` | `unpad_pkcs7`, `pkcs7_padding`, `pad_block`, `aes_ecb_encrypt`, `aes_ecb_decrypt`, `aes_ctr_decrypt`, `aes_ctr_encrypt`, `aes_cbc_decrypt`, `aes_cbc_encrypt`, `aes_gcm_decrypt_and_verify`, `aes_encrypt`, `aes_decrypt`, `aes_decrypt_text`, `key_expansion` | `aes_cbc_encrypt_bytes` | 2064 | 2064/2064 | unchanged |
| `yt_dlp/utils/jslib/` | `rust/jslib-rs` | `parse` | `parse_iter` | 261 | 261/261 | unchanged |

## Not ported yet

In the order `analyze` suggests.

| Unit | Status | Lines | Exports | Readiness |
| --- | --- | ---: | ---: | ---: |
| `yt_dlp/extractor/youtube/pot/_builtin/` | ready | 100 | 4 | 100 |
| `yt_dlp/extractor/youtube/jsc/` | ready | 365 | 19 | 64 |
| `yt_dlp/__pyinstaller/` | ready | 29 | 3 | 83 |
| `yt_dlp/extractor/youtube/jsc/_builtin/vendor/` | caution | 22 | 1 | 99 |
| `yt_dlp/compat/` | blocked | 254 | 0 | 59 |
| `yt_dlp/dependencies/` | caution | 103 | 0 | 48 |
| `yt_dlp/extractor/youtube/jsc/_builtin/` | caution | 609 | 13 | 54 |
| `yt_dlp/extractor/youtube/pot/` | caution | 860 | 35 | 41 |
| `yt_dlp/utils/` | caution | 5621 | 281 | 0 |
| `yt_dlp/postprocessor/` | caution | 1956 | 37 | 0 |
| `yt_dlp/downloader/` | caution | 3468 | 44 | 0 |
| `yt_dlp/extractor/youtube/` | caution | 8064 | 31 | 0 |
| `yt_dlp/networking/` | caution | 1961 | 61 | 0 |
| `yt_dlp/extractor/` | caution | 164727 | 2043 | 0 |
| `devscripts/` | blocked | 2017 | 0 | 0 |

2 of these units have no port on purpose (2 blocked, 0 kept in the original), so 13 units are left to port:

- `yt_dlp/compat/`: blocked, Uses dynamic code (eval, new Function or computed imports)
- `devscripts/`: blocked, Uses dynamic code (eval, new Function or computed imports)

Regenerate with `rust-anything map --write`. Commit this file: when the original changes upstream, the next map marks every port whose recording it outdated.
