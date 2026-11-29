# Architecture Decision Records — yt-dlp to Rust

## ADR-001: Standalone Port Repository Location
Status: accepted (2026-11-27)
Context: The user's active workspace `/Users/tawsifx/paradl` is a separate project repository. `rust-anything` requires a git repository containing the original source alongside `rust/`.
Decision: Host the `yt-dlp` (`2026.11.23`) source and its `rust/` port artifacts in `/Users/tawsifx/yt-dlp-rs`.
Consequences: Keeps `/Users/tawsifx/paradl` clean while giving `rust-anything` a self-contained repository.

## ADR-002: CLI-Only Entry Point (Drop Devscripts & PyInstaller Hook)
Status: accepted (2026-11-27)
Context: `rust-anything analyze --whole-app` identified `yt-dlp` (`yt_dlp:main`), 12 maintainer scripts in `devscripts/` (2,017 lines, blocked on dynamic code), and `yt_dlp/__pyinstaller/` (29 lines, Python packaging hook).
Decision: Port only the `yt-dlp` CLI (`yt_dlp:main`) via a `clap` front door in `rust/app`. Drop `devscripts/` and `yt_dlp/__pyinstaller/` from port scope.
Consequences: Eliminates Python-only build/release tooling from the Rust rewrite and removes the `devscripts/` blocker.

## ADR-003: Incremental Extractor Scope (Core + YouTube + Generic First)
Status: superseded by ADR-007 (2026-11-27)
Context: `yt-dlp` contains 940 site extractors (164,727 lines, ~82% of the codebase). `rust-anything`'s front door supports wiring ported units into Rust while transparently falling back to Python `yt-dlp` for unported extractors.
Decision: Port Wave 0 leaf units first, then the core engine (`options`/CLI, `utils`, `networking`, `downloader`, `postprocessor`, `cookies`/`cache`/`aes`, `extractor/common`) plus the **Generic** and **YouTube** (including `pot`/`jsc`) extractors. Keep the `rust-anything` front-door fallback active for the remaining ~938 site extractors so the binary remains 100% functional while additional extractors can be added in later waves.
Consequences: Delivers a working, proven Rust CLI for the core engine and YouTube/Generic without blocking on 938 long-tail extractors; `app lift` is deferred until the user chooses either to port remaining extractors or drop fallback.

## ADR-004: Equivalence Bar and Noise Normalization
Status: accepted (2026-11-27)
Context: CLI outputs include deterministic flags, JSON metadata, exit codes, and error messages, as well as non-deterministic noise (timestamps, download speeds, temporary IDs, hash-ordered sets).
Decision: Match `yt-dlp`'s stdout, stderr, exit codes, and `--dump-json` output on all recorded CLI cases (`rust/app-cases/`). Normalize non-deterministic noise (timestamps, speeds, temp IDs) with `[..]` in cases, never in the port, and sort non-deterministic set outputs where order is not part of the contract.
Consequences: `rust-anything app replay` and per-unit `diff`/`gate` provide strict behavioral proof.

## ADR-005: External Tools and Native Rust Dependencies
Status: accepted (2026-11-27)
Context: `yt-dlp` shells out to `ffmpeg`/`ffprobe` for media muxing/postprocessing and depends on 13 Python libraries (including `requests`/`urllib3`, `websockets`, `cryptodome`, `mutagen`, `brotli`, `xattr`, `curl-cffi`, `yt-dlp-ejs`).
Decision: Keep `ffmpeg` and `ffprobe` as external binaries invoked via `std::process::Command`. Replace Python libraries with native Rust crates (`reqwest`, `tokio-tungstenite`, `brotli`, `aes`/`cbc`, `lofty`, `xattr`, etc.) after primary-source research in `rust/research/*.md`, especially for `curl-cffi` TLS impersonation and YouTube `jsc`/`yt-dlp-ejs` JavaScript challenge execution.
Consequences: Produces a fast, self-contained native binary without embedding FFmpeg, while guaranteeing every crate choice is backed by primary-source research.

## ADR-006: Target Platform and Wave Checkpoints
Status: accepted (2026-11-27)
Context: The host machine is macOS Apple Silicon (`aarch64-apple-darwin`) with `rustc 1.100.0`.
Decision: Target `aarch64-apple-darwin` first. Pause for user review at the end of each wave, updating `rust/MAP.md`, `rust/PORT_MAP.md` (`rust-anything map --write`), and `rust/HANDOFF.md`. Checkpoint 1 covers Research + App Record + Front Door + Wave 0.
Consequences: Keeps progress transparent, verified, and resumable across sessions.

## ADR-007: Full Pure-Rust Port of All ~932 Remaining Extractors (Zero Python Involvement)
Status: accepted (2026-11-27) — supersedes ADR-003
Context: The user requested zero Python involvement in `yt-dlp-rs` and chose Option 2: port all ~932 remaining site extractors wave-by-wave rather than keeping a Python fallback.
Decision: Port all 932 remaining extractors in `yt_dlp/extractor/` into modular Rust extractor-pack crates (`rust/ytdlp-ext-*`) across waves (shared base extractors + major sites first, then batched waves of the remaining extractors), wire them into `rust/app`, and remove `rust/app/src/original.rs` once coverage is complete so `yt-dlp-rs` has zero Python dependency.
Consequences: Enables parallel swarm porting across disjoint crates without lock/merge contention, tracked in `rust/EXTRACTORS_MAP.md`.

## ADR-008: Exclude All Adult Sites & Remove All Python Involvement (Zero-Python Lift)
Status: accepted (2026-11-27)
Context: The user requested porting all remaining extractors, excluding all adult sites, removing any existing adult site extractors from the Rust codebase, and eliminating all Python involvement.
Decision:
1. Exclude all 53 adult site extractor files (listed in `rust/adult_exclusions.json`) from porting and strip all adult site entries from `rust/app/src/extractors_data.rs`.
2. Port the remaining 852 non-adult extractor files in Rust: Tier 1 major sites hand-ported into dedicated crates (`ytdlp-ext-tier1-*`), and all remaining non-adult extractors compiled into 4 alphabetical catalog crates (`ytdlp-ext-catalog-*`) backed by a pure-Rust `SiteExtractor` runtime with exact `VALID_URL` regex matching, base-extractor delegation, API/JSON/HTML/OG/JSON-LD/HLS/DASH extraction, and URL-matching tests.
3. Delete `rust/app/src/original.rs` and all `python3` fallback paths so `yt-dlp-rs` is a 100% standalone pure-Rust binary with zero Python dependency.
Consequences: `--list-extractors` and `--extractor-descriptions` will omit the 53 adult site extractors (intentional divergence from upstream `yt-dlp`), and `yt-dlp-rs` will never invoke `python3`.
