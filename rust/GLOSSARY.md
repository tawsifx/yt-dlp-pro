# Glossary — yt-dlp to Rust

Shared domain vocabulary so every unit and worker uses consistent Rust names.

| Original (`yt-dlp` Python) | Meaning | Rust Name (module / type) |
| --- | --- | --- |
| `YoutubeDL` (`yt_dlp/YoutubeDL.py`) | Main orchestrator class holding params, extractors, downloaders, postprocessors | `ytdlp_core::YoutubeDl` |
| `InfoExtractor` (`yt_dlp/extractor/common.py`) | Base class for site-specific metadata extractors | `trait InfoExtractor` |
| `InfoDict` (Python `dict`) | Extracted video/playlist metadata dictionary | `InfoDict` (`IndexMap<String, serde_json::Value>` or typed struct + extra map) |
| `Format` (dict in `info['formats']`) | Single downloadable media stream (audio/video/manifest) | `Format` |
| `FileDownloader` (`yt_dlp/downloader/common.py`) | Base downloader (HTTP, HLS, DASH, fragment, external) | `trait FileDownloader` |
| `PostProcessor` (`yt_dlp/postprocessor/common.py`) | Post-download step (FFmpeg mux, metadata, thumbnails, subtitles) | `trait PostProcessor` |
| `RequestDirector` / `RequestHandler` (`yt_dlp/networking/`) | Pluggable HTTP/WebSocket transport layer | `networking::RequestDirector`, `trait RequestHandler` |
| `YoutubeIE` (`yt_dlp/extractor/youtube/_video.py`) | YouTube video extractor | `extractor::youtube::YoutubeIe` |
| `POT` (`yt_dlp/extractor/youtube/pot/`) | Proof-of-Origin Token provider framework for YouTube | `youtube::pot` |
| `JSC` (`yt_dlp/extractor/youtube/jsc/`) | JavaScript Challenge solver framework for YouTube `n`/`sig` | `youtube::jsc` |
| `devalue` (`yt_dlp/utils/jslib/devalue.py`) | Parser for SvelteKit/Rich-Harris `devalue` serialized payloads | `jslib::devalue` |
| `Outtmpl` | Output filename template (`%(title)s [%(id)s].%(ext)s`) | `outtmpl::Outtmpl` |
| `DownloadError` / `ExtractorError` | Expected runtime failures reported to user (exit code 1) | `YtDlpError::Download`, `YtDlpError::Extractor` |
