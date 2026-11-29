<div align="center">

<img src=".github/logo.png" alt="yt-dlp-pro Rust logo: metallic Rust gear, fiery play button, cyan download arrow, and parallel speed streaks" width="210" />

# yt-dlp-pro

**A fast, self-contained Rust `yt-dlp` CLI media downloader with an embedded QuickJS-NG solver and a 16-connection parallel HTTP/HTTPS download engine.**

[![Rust 1.97+](https://img.shields.io/badge/Rust-1.97%2B%20(2024)-f97316?style=for-the-badge&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Parallel Engine](https://img.shields.io/badge/Parallel%20Engine-16%20Connections-06b6d4?style=for-the-badge)](#architecture)
[![Platforms](https://img.shields.io/badge/OS-macOS%20%7C%20Linux%20%7C%20Windows-3b82f6?style=for-the-badge)](#installation)
[![License: MIT](https://img.shields.io/badge/License-MIT-94a3b8?style=for-the-badge)](LICENSE)

[Features](#features) · [Why yt-dlp-pro](#why-yt-dlp-pro) · [Installation](#installation) · [Quick Start](#quick-start) · [Architecture](#architecture) · [CLI Options](#cli-options) · [Development](#development--testing)

</div>

---

**`yt-dlp-pro`** is a native Rust audio and video downloader for YouTube and 1,600+ media sites. It compiles to a single standalone binary with **zero Python, Deno, Node.js, or OpenSSL runtime dependencies**, while delivering `yt-dlp`-compatible CLI flags and a multi-connection parallel downloader with an anti-throttle watchdog.

> [!TIP]
> **No Python or JS runtime install needed:** YouTube signature/n-challenge solving runs inside an embedded QuickJS-NG engine (`rquickjs` + vendored `yt-dlp-ejs`), with automatic fallback to **Deno** (if installed on `PATH`) for unusually complex scripts, and TLS uses pure-Rust `rustls`.

---

## Features

- **Single Native Binary (Zero Python)**: No Python interpreter, no `pip`/`venv`, no external `deno`/`node`, and no system OpenSSL dependency.
- **16-Connection Parallel Download Engine + Watchdog**: Resumable HTTP/HTTPS streams (`>= 256 KB`) automatically split across up to 16 parallel range connections (`-N` / `--concurrent-fragments`) with adaptive stall/throttle detection and crash-safe `.pdl.part`/`.pdl.json` resume.
- **Broad Extractor & Streaming Support**: Native extractors for YouTube (`watch`, `shorts`, `ytsearch:`), HLS (`.m3u8` + AES-128), DASH (`.mpd`), direct HTTP/HTTPS media, and 1,600+ site extractors.
- **Full CLI Compatibility**: Supports format selection (`-f`, `-F`, `-S`), output templates (`-o`, `-P`), audio extraction (`-x --audio-format mp3`), metadata & thumbnail embedding (`--embed-metadata`, `--embed-thumbnail`, `--write-info-json`), subtitles, cookies, proxies, download archives, and `--exec` hooks.
- **Cross-Platform**: Works natively on **macOS** (Apple Silicon & Intel), **Linux** (`x86_64`), and **Windows** (`x86_64`).

---

## Why yt-dlp-pro

| Capability | `yt-dlp-pro` (Rust) | Classic Python `yt-dlp` |
|---|---|---|
| **Runtime Dependencies** | Single standalone binary (`rustls`) | Python 3.9+ & external JS runtime (`deno`/`node`) for YouTube |
| **YouTube EJS Solver** | Embedded QuickJS-NG (`rquickjs`) | External JS runtime subprocess |
| **HTTP/HTTPS Stream Downloads** | Built-in 16-connection parallel engine + watchdog | Single-stream HTTP (or external `aria2c`) |
| **Crash-Safe Resume** | `.pdl.part` + `.pdl.json` + `.part` | `.part` |
| **OS Support** | macOS, Linux, Windows | macOS, Linux, Windows |

---

## Architecture

```mermaid
flowchart LR
    CLI["yt-dlp-pro CLI<br/>(200+ flags)"] --> EXT["Native Extractors<br/>(1,600+ sites · ytsearch)"]
    EXT --> JS["Embedded QuickJS-NG<br/>(yt-dlp-ejs 0.8.0 · PO Token)"]
    JS --> FMT["Format Selector<br/>(-f / -F / -S)"]
    FMT -->|"HTTP/HTTPS >= 256 KB"| PDL["Parallel Engine (16x)<br/>+ Anti-Throttle Watchdog"]
    FMT -->|"HLS / DASH / Small"| NET["Native Stream Downloader<br/>(m3u8 · AES-128 · mpd)"]
    PDL --> PP["Optional ffmpeg<br/>(mux · -x mp3 · metadata)"]
    NET --> PP
```

---

## Installation

### Option 1: Homebrew (macOS / Linux)

```bash
# Tap directly from the GitHub repository (uses Formula/yt-dlp-pro.rb)
brew tap tawsifx/yt-dlp-pro https://github.com/tawsifx/yt-dlp-pro
brew install yt-dlp-pro

# Or, if you publish a separate homebrew-tap repository:
brew install tawsifx/tap/yt-dlp-pro
```

### Option 2: Prebuilt Release Binaries

Download the archive for your platform from **GitHub Releases**, verify its checksum against `SHA256SUMS.txt`, and place `yt-dlp-pro` on your `PATH`.

<details>
<summary><b>Platform archives & install commands (macOS / Linux / Windows)</b></summary>

| Platform | Archive |
|---|---|
| **macOS (Apple Silicon)** | `yt-dlp-pro-<tag>-aarch64-apple-darwin.tar.gz` |
| **macOS (Intel)** | `yt-dlp-pro-<tag>-x86_64-apple-darwin.tar.gz` |
| **Linux (`x86_64`)** | `yt-dlp-pro-<tag>-x86_64-unknown-linux-gnu.tar.gz` |
| **Windows (`x86_64`)** | `yt-dlp-pro-<tag>-x86_64-pc-windows-msvc.zip` |

```bash
# macOS / Linux
tar -xzf yt-dlp-pro-v0.1.0-aarch64-apple-darwin.tar.gz
sudo mv yt-dlp-pro-v0.1.0-aarch64-apple-darwin/yt-dlp-pro /usr/local/bin/
yt-dlp-pro --version
```

```powershell
# Windows (PowerShell)
Expand-Archive yt-dlp-pro-v0.1.0-x86_64-pc-windows-msvc.zip -DestinationPath $env:LOCALAPPDATA\yt-dlp-pro
```

</details>

### Option 3: Install from Source with Cargo

**Build requirements:** `rustc >= 1.97` (Edition 2024) and a C compiler (`clang`/`gcc` on macOS/Linux, MSVC Build Tools on Windows) for `rquickjs-sys`.

```bash
# Install directly from GitHub
cargo install --git https://github.com/tawsifx/yt-dlp-pro --locked yt-dlp-pro

# Or install from a local clone
git clone https://github.com/tawsifx/yt-dlp-pro.git
cd yt-dlp-pro
cargo install --path rust/app --locked
```

### Required Packages to Run This Release

- **Prebuilt release binary (`yt-dlp-pro` / `yt-dlp-pro.exe`)**: **No external packages required** for core extraction and parallel downloading (only standard OS libraries; TLS uses `rustls` and YouTube JS solving uses embedded QuickJS-NG).
- **Optional (for media muxing & post-processing)**:
  - **`ffmpeg` & `ffprobe`** on `PATH` — required only when merging separate video+audio streams, extracting/transcoding audio (`-x` / `--audio-format`), or embedding metadata/thumbnails (`--embed-metadata`, `--embed-thumbnail`).
    - macOS: `brew install ffmpeg`
    - Ubuntu/Debian: `sudo apt install ffmpeg`
    - Windows: `winget install Gyan.FFmpeg`
- **Building from source only**:
  - **Rust toolchain** (`rustc >= 1.97`, Edition 2024) and **C compiler** (`clang` / `gcc` / MSVC Build Tools for `rquickjs-sys`).

---

## Quick Start

```bash
# Verify installation and list supported extractors
yt-dlp-pro --version
yt-dlp-pro --list-extractors

# Download best quality video/audio
yt-dlp-pro "https://www.youtube.com/watch?v=dQw4w9WgXcQ"

# List available formats
yt-dlp-pro -F "https://www.youtube.com/watch?v=dQw4w9WgXcQ"

# Download best audio only
yt-dlp-pro -f ba "https://www.youtube.com/watch?v=dQw4w9WgXcQ"

# Search YouTube and extract MP3 with embedded metadata and info JSON (requires ffmpeg)
yt-dlp-pro "ytsearch:আমার সোনার বাংলা" -x --audio-format mp3 --embed-metadata --write-info-json -o "%(title)s [%(id)s].%(ext)s"

# Control parallel connections (default: 16 for resumable HTTP/HTTPS >= 256 KB)
yt-dlp-pro -N 8 -f ba "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
```

---

## CLI Options

<details>
<summary><b>Browse common CLI flags (Formats, Parallel/Network, Output, Post-Processing, Subtitles)</b></summary>

| Category | Examples |
|---|---|
| **Formats** | `-F` / `--list-formats`, `-f bv*+ba/b`, `-f ba`, `-S` / `--format-sort` |
| **Parallel & Network** | `-N` / `--concurrent-fragments`, `--proxy`, `--limit-rate`, `--retries`, `--cookies`, `--cookies-from-browser` |
| **Output & Filesystem** | `-o` / `--output`, `-P` / `--paths`, `--no-overwrites`, `--continue`, `--write-info-json`, `--download-archive` |
| **Post-Processing** | `-x` / `--extract-audio`, `--audio-format`, `--audio-quality`, `--embed-metadata`, `--embed-thumbnail`, `--exec` |
| **Subtitles** | `--write-subs`, `--write-auto-subs`, `--sub-langs`, `--embed-subs` |
| **Inspection** | `-j` / `--dump-json`, `-O` / `--print`, `--get-url`, `--simulate` |

Run `yt-dlp-pro --help` for the complete list of supported options.

</details>

---

## Development & Testing

```bash
# Type-check the entire workspace
cargo check --workspace

# Run core unit & integration tests
cargo test -p yt-dlp-pro -p ytdlp-net -p ytdlp-extractors -p ytdlp-utils

# Build optimized release binary
cargo build --release -p yt-dlp-pro
```

---

## Contributing

Contributions from the open-source community are welcome! See [CONTRIBUTING.md](CONTRIBUTING.md) for setup, formatting, testing, and pull request guidelines.

---

## License

Licensed under the [MIT License](LICENSE). Unless explicitly stated otherwise, any contribution intentionally submitted for inclusion in `yt-dlp-pro` is licensed under the MIT License.
