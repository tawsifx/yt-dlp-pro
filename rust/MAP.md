# Port Map — yt-dlp to Rust (COMPLETE — Zero Python, Zero Adult Sites)

- **Goal:** 100% pure-Rust `yt-dlp` (`2026.11.23`) CLI with all non-adult extractors ported, all adult site extractors excluded/removed, and zero Python involvement.
- **Status:** **COMPLETE** (2026-11-27)
- **Release binary:** `/Users/tawsifx/yt-dlp-rs/rust/app/target/release/yt-dlp-rs` (13 MB, `aarch64-apple-darwin`, links only macOS system libs)
- **ADRs:** [DECISIONS.md](DECISIONS.md) (`ADR-001`–`ADR-008`)
- **Glossary & Rules:** [GLOSSARY.md](GLOSSARY.md), [RULES.md](RULES.md)
- **Cutover script:** [cutover.sh](cutover.sh)

## Completed Crates (All fmt, clippy `--all-targets -D warnings`, 0 `unsafe`)

| Crate | Scope | Extractors | Tests |
| --- | --- | ---: | ---: |
| `rust/app` | Pure-Rust CLI (323 options, config, `--help`, `--version`, `--compat-options`, `--ap-list-mso`, `--list-extractors`, `--extractor-descriptions`) + `YoutubeDl` engine (`original.rs` deleted) | Routes all 1,527 | 17/17 (incl. 3 E2E) |
| `rust/ytdlp-utils` | `sanitize`, `format`, `traversal`, `outtmpl`, `webvtt`, `cache` | — | 17/17 |
| `rust/ytdlp-net` | `reqwest`, Netscape `cookies.txt`, HTTP/HLS/DASH downloaders, FFmpeg/`lofty`/`xattr` | — | 15/15 (5 loopback) |
| `rust/ytdlp-extractors` | `model`, `-f`/`-S` `format_selector`, `GenericIe`, `YoutubeIe` + `pot` + `jsc` | 2 | 14/14 |
| `rust/ytdlp-ext-bases` | 10 shared base extractors (`brightcove`, `theplatform`, `kaltura`, `jwplatform`, `mtv`, `turner`, `streaks`, `amp`, `anvato`, `zype`) | 12 | 14/14 |
| `rust/ytdlp-ext-social` | Twitter/X, TikTok, Instagram, Reddit, Facebook | 17 | 10/10 |
| `rust/ytdlp-ext-streaming` | Twitch, Vimeo, Dailymotion, SoundCloud, Bandcamp, Rumble, Kick | 27 | 9/9 |
| `rust/ytdlp-ext-media` | Bilibili, BBC, CNN, LBRY, Archive.org | 15 | 8/8 |
| `rust/ytdlp-ext-tier1-video` | Niconico, VK, Odnoklassniki, Rutube, PeerTube, Nebula, Dropout, Floatplane, Streamable, Wistia | 26 | 11/11 |
| `rust/ytdlp-ext-tier1-social2` | Patreon, Newgrounds, Bluesky, Tumblr, Pinterest, Imgur, LinkedIn, Loom, Vidyard | 19 | 10/10 |
| `rust/ytdlp-ext-tier1-broadcast` | ARTE, ARD, ZDF, FranceTV, RAI, RTVE, SVT, NRK, PBS, CBC | 35 | 11/11 |
| `rust/ytdlp-ext-tier1-asia-audio` | Mixcloud, Audiomack, TED, Crunchyroll, AbemaTV, TVer, NHK, iQIYI, Youku, Naver | 26 | 10/10 |
| `rust/ytdlp-ext-catalog` | All 1,348 remaining non-adult extractors across 785 files (`100%` regex compile, `99.97%` test URL match) | 1,348 | 4/4 |
| `rust/jslib-rs` & `rust/aes-rs` | `rust-anything` gated PyO3 reference ports (`261/261` + `2,064/2,064`, 2.7x faster) | — | 8/8 |

## Excluded (ADR-002, ADR-008)
- **53 adult site files (86 extractors)** listed in [adult_exclusions.json](adult_exclusions.json) — completely excluded from porting and removed from `extractors_data.rs`.
- `devscripts/` and `yt_dlp/__pyinstaller/`.
