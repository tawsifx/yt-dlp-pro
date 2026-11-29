# Media Tagging, YouTube JS Challenges (`jsc`/`yt-dlp-ejs`), `jsinterp.py` & Dynamic-Code Blockers Research

Primary-source audit of `mutagen`, `yt-dlp-ejs` & `yt_dlp/extractor/youtube/jsc/`, `yt_dlp/jsinterp.py`, and the dynamic-code blockers in `yt_dlp/` and `yt_dlp/compat/`.

---

## 1. `mutagen` (Audio/Video Thumbnail & Metadata Tagging)

### Primary-Source Usages (`yt_dlp/`)
- **Dependency import**: `yt_dlp/dependencies/__init__.py:26-29` imports `mutagen` (optional).
- **Only caller**: `yt_dlp/postprocessor/embedthumbnail.py:9, 19-23, 115-220`:
  - `embedthumbnail.py:19-23` imports `mutagen.flac.FLAC`, `mutagen.flac.Picture`, `mutagen.mp4.MP4`, `mutagen.mp4.MP4Cover`, `mutagen.oggopus.OggOpus`, `mutagen.oggvorbis.OggVorbis`.
  - **MP3 (`mp3`)** (`embedthumbnail.py:90-96`) and **Matroska (`mkv`, `mka`)** (`embedthumbnail.py:98-113`): Do **not** use `mutagen`; they shell out directly to `ffmpeg`.
  - **MP4/M4A (`m4a`, `mp4`, `m4v`, `mov`)** (`embedthumbnail.py:115-142`): Uses `mutagen.mp4.MP4(filename)` to set `meta.tags['covr'] = [MP4Cover(data=thumb_data, imageformat=FORMAT_JPEG|FORMAT_PNG)]` and `meta.save()`. Falls back to `AtomicParsley` (`144-174`) then `ffmpeg` (`179-195`) if `mutagen` is unavailable or `--compat-options embed-thumbnail-atomicparsley` is set.
  - **Ogg/Opus/FLAC (`ogg`, `opus`, `flac`)** (`embedthumbnail.py:197-220`): **Requires** `mutagen` (no `ffmpeg` fallback; raises `EmbedThumbnailPPError` if missing). Builds a FLAC `Picture` block (`mime`, `data`, `type=3` front cover, `width`, `height` via `ffmpeg` probe):
    - For `flac`: calls `f.add_picture(pic)`.
    - For `ogg` / `opus`: base64-encodes `pic.write()` into VorbisComment tag `METADATA_BLOCK_PICTURE`.

### Recommended Rust Crates
- **`lofty`**: Supports reading/writing MP4 (`covr` atom), FLAC (`Picture` block), Ogg Vorbis, and Ogg Opus (`METADATA_BLOCK_PICTURE` base64 VorbisComment) in pure Rust with a unified `TaggedFile` / `Picture` API.

### Semantic Traps
1. **`METADATA_BLOCK_PICTURE` on Ogg Vorbis / Opus**: `embedthumbnail.py:217` stores `base64(Picture.write())` in `METADATA_BLOCK_PICTURE` per the Xiph spec, whereas FLAC stores a binary `METADATA_BLOCK_PICTURE` block (`f.add_picture(pic)`). Verify `lofty`'s `Picture` insertion for `Opus` and `Vorbis` writes `METADATA_BLOCK_PICTURE` identically.
2. **JPEG/PNG detection & WebP conversion**: `embedthumbnail.py:80-85, 127-131` converts non-JPEG/PNG thumbnails (e.g. WebP) to PNG via `ffmpeg` before embedding, and `MP4Cover` only accepts JPEG or PNG.
3. **`mtime` preservation**: `embedthumbnail.py:87, 227` saves and restores the media file's `mtime` after tagging.

---

## 2. `yt-dlp-ejs` & `yt_dlp/extractor/youtube/jsc/` (YouTube JS Challenges)

### How YouTube JS Challenges Work (`yt_dlp/`)
- **Invocation**: `yt_dlp/extractor/youtube/_video.py:1943, 2983, 3163, 3320-3339` initializes `_jsc_director` (`initialize_jsc_director(self)`) and batches `JsChallengeRequest`s for `JsChallengeType.N` (`n` parameter throttling) and `JsChallengeType.SIG` (signature cipher) into `self._jsc_director.bulk_solve(challenge_requests)`.
- **Provider architecture (`yt_dlp/extractor/youtube/jsc/_builtin/ejs.py`)**:
  - `EJSBaseJCP` (`ejs.py:75-320`) loads two JS scripts: `lib` (`meriyah` JS parser + `astring` JS code generator) and `core` (`yt.solver.core.js`, which defines `jsc(input)`).
  - **How `yt.solver.core.js` works** (`yt_dlp/extractor/youtube/jsc/_builtin/vendor/yt.solver.core.js:5-368`): It parses YouTube's `player.js` into an AST using `meriyah`, structurally pattern-matches the `n` and `sig` solver functions in the AST, extracts/rewrites them with `astring`, and **evaluates** the extracted solver function inside the JS runtime to transform challenge strings!
  - **Script sources** (`ejs.py:259-305`):
    1. `PYPACKAGE`: `yt_dlp_ejs.yt.solver.core()` / `.lib()` (`ejs.py:266-275`, `yt_dlp/dependencies/__init__.py:84-87`).
    2. `CACHE`: cached downloaded scripts (`ejs.py:277-280`).
    3. `BUILTIN`: vendored in `yt_dlp/extractor/youtube/jsc/_builtin/vendor/` (`ejs.py:282-289`, `vendor/__init__.py:8-17`, `vendor/_info.py:3-11` VERSION `'0.8.0'` with SHA3-512 `HASHES`). Note: `yt.solver.core.js` is vendored, while `yt.solver.lib.js` is *not* vendored in full (only `yt.solver.deno.lib.js` / `yt.solver.bun.lib.js` which `await import('npm:meriyah@6.1.4')` and `npm:astring@1.9.0`).
    4. `WEB`: downloads `yt.solver.lib.min.js` / `yt.solver.core.min.js` from GitHub `yt-dlp/ejs` releases when `--remote-components ejs:github` is passed (`ejs.py:291-305`), verifying SHA3-512 against `vendor.HASHES` (`ejs.py:236-244`).
  - **IPC protocol (`ejs.py:168-205`)**: Concatenates `lib` + `Object.assign(globalThis, lib)` + `core` + `console.log(JSON.stringify(jsc(<json>)))` and parses JSON from stdout (`{'type': 'result', 'responses': [...], 'preprocessed_player': ...}`).
- **Built-in JS Runtime Providers**:
  - `DenoJCP` (`yt_dlp/extractor/youtube/jsc/_builtin/deno.py:33-131`, preference `1000`): pipes script to `deno run --ext=js --no-code-cache --no-prompt --no-remote --no-lock --node-modules-dir=none --no-config -` via stdin.
  - `QuickJSJCP` (`yt_dlp/extractor/youtube/jsc/_builtin/quickjs.py:21-67`, preference `850`): writes temp `.js` file and runs `quickjs --script <file>`.
  - `NodeJCP` (`yt_dlp/extractor/youtube/jsc/_builtin/node.py:20-70`) and `BunJCP` (`yt_dlp/extractor/youtube/jsc/_builtin/bun.py:20-165`).

### Recommendation: Shell Out to External Runtime vs. Embed `boa` / `quickjs`
- **Primary recommendation: Keep external runtime shelling (`deno` / `node` / `bun` / `quickjs`) via `std::process::Command` as the primary path, with optional embedded `rquickjs` (QuickJS-NG C bindings) as a zero-external-dependency fallback.**
  - **Why not `boa_engine`?** `boa` is pure Rust, but `yt.solver.core.js` runs `meriyah` to parse multi-megabyte obfuscated `player.js` files (~2–3 MB of JS AST) on every cold player. Pure-Rust `boa` is significantly slower than V8 (Deno/Node) or QuickJS-NG on multi-MB AST parsing, and lacks `npm:` / dynamic `import()` support for `yt.solver.deno.lib.js` (`ejs:npm`).
  - **Why external runtimes (`deno` / `node` / `quickjs`) first?** Matches `yt-dlp`'s exact `DenoJCP` / `NodeJCP` / `BunJCP` / `QuickJSJCP` behavior, supports `--js-runtimes`, `--remote-components ejs:github` / `ejs:npm`, and inherits upstream `yt-dlp/ejs` updates without recompiling `yt-dlp-rs`.
  - **Why optional `rquickjs` (feature-gated)?** If `yt.solver.lib.min.js` + `yt.solver.core.min.js` are bundled/cached, embedding `rquickjs` (`quickjs-ng`) gives `yt-dlp-rs` out-of-the-box YouTube challenge solving even when `deno`/`node` are not installed on the user's machine—with zero temp-file overhead.

### Semantic Traps
1. **Vendored `lib` is import-only**: `yt_dlp/extractor/youtube/jsc/_builtin/vendor/` includes `yt.solver.core.js` (12.6 KB) and `yt.solver.deno.lib.js` / `yt.solver.bun.lib.js` (which import `meriyah@6.1.4` and `astring@1.9.0` from npm), but **not** the full bundled `yt.solver.lib.js` (which comes from `yt_dlp_ejs` PyPI package or `--remote-components ejs:github`). An embedded QuickJS engine cannot run `import('npm:meriyah@6.1.4')`; it requires the pre-bundled `yt.solver.lib.min.js` (from `ejs:github` or bundled at build time).
2. **SHA3-512 hash verification**: `ejs.py:69, 236-244` hashes scripts with `sha3_512` (`sha3::Sha3_512` crate) and rejects mismatches unless `youtube-ejs:dev=true`.
3. **QuickJS version & performance**: `quickjs.py:24-37` warns on `quickjs < 2025.4.26` or `quickjs-ng < 0.12.0` due to slow AST parsing.

---

## 3. `yt_dlp/jsinterp.py`

### Primary-Source Usages (`yt_dlp/`)
- `yt_dlp/jsinterp.py` (971 lines) is `yt-dlp`'s legacy regex/recursive-descent Python JS interpreter (`JSInterpreter`).
- **Actual callers across the entire codebase**:
  - `yt_dlp/extractor/vk.py:12, 61-62`: `jsi = JSInterpreter(f'function salt() {func_code}'); salt = jsi.extract_function('salt')([])` (solves VK's 429 JS challenge).
  - `yt_dlp/extractor/xhamster.py:6`: imports only `int_to_int32` (`yt_dlp/jsinterp.py:21-26`).
  - `yt_dlp/extractor/twitter.py:9`: imports only `js_number_to_string` (`yt_dlp/jsinterp.py:107-150+`).
  - `yt_dlp/utils/jslib/devalue.py:119`: comment only (`# XXX: use jsinterp to translate regex flags`).
- **YouTube no longer uses `jsinterp.py`** (it migrated to `jsc` / `yt-dlp-ejs`).

### Recommended Rust Crates
- For the two utility functions (`int_to_int32`, `js_number_to_string`): implement directly in Rust (~30 lines; `int_to_int32` is `(n as i64 as i32)` / `trunc` semantics).
- For `JSInterpreter` (only needed if `vk.py` is ported later): evaluate small JS snippets using **`rquickjs`** or **`boa_engine`** instead of porting 971 lines of regex-based Python JS interpretation.

### Semantic Traps
1. **JS number & bitwise semantics**: `yt_dlp/jsinterp.py:21-41` `int_to_int32` and `_js_bit_op` truncate `f64` to `i32` (with `NaN`/`None`/`undefined` -> `0`).
2. **Do not hand-port `JSInterpreter` for Wave 1**: Since YouTube uses `jsc/` and only `vk.py` uses `JSInterpreter`, defer `JSInterpreter` until `vk.py` is in scope, and back it with a real JS engine (`rquickjs` / `boa_engine`) rather than translating `jsinterp.py`.

---

## 4. Dynamic-Code Blockers (`yt_dlp/` and `yt_dlp/compat/`)

`rust/plan.md:115-117` flags two in-scope units as blocked on dynamic code (ADR-002 already dropped `devscripts/`):

### 4.1 `yt_dlp/compat/` (`yt_dlp/compat/compat_utils.py:52, 68, 73`)
- **Primary source**: `yt_dlp/compat/compat_utils.py:30-83` implements `EnhancedModule` and `passthrough_module(parent, child, ...)` using `importlib.import_module(...)` at lines `52`, `68`, and `73` to lazily forward attributes from `yt_dlp.compat` -> `yt_dlp.compat._deprecated` (`yt_dlp/compat/__init__.py:7`) and `yt_dlp.compat._deprecated` -> `yt_dlp._legacy` (`yt_dlp/compat/_deprecated.py:7`).
- **Also used by**: `yt_dlp/dependencies/Cryptodome.py:1, 9` (`passthrough_module(__name__, 'no_Cryptodome')`).
- **Rust resolution**: **Do not port `passthrough_module` / `EnhancedModule`.** In Rust, module re-exports are static `pub use` statements, and missing optional dependencies are `Option<...>` or `cfg(feature = "...")` flags. Replace all `compat` / `_legacy` / `Cryptodome` passthroughs with explicit static Rust exports and feature flags.

### 4.2 `yt_dlp/` (`yt_dlp/plugins.py:64, 178, 205-207, 220-226`)
- **Primary source**: `yt_dlp/plugins.py` implements Python's `importlib.abc.MetaPathFinder` (`PluginFinder`) and `importlib.abc.Loader` (`PluginLoader`), scanning directories and `.zip` archives (`dirs_in_zip` at `plugins.py:69-78`) for `yt_dlp_plugins.*` and `ytdlp_plugins/__init__.py`, dynamically importing Python modules via `importlib.import_module(fullname)` (`plugins.py:178`) and `importlib.util.spec_from_file_location` + `spec.loader.exec_module` (`plugins.py:205-207, 220-226`), and discovering classes via `inspect.getmembers` (`plugins.py:182-191`).
- **Rust resolution**: Native Rust cannot dynamically load Python `yt_dlp_plugins` modules without a Python interpreter.
  - **Short-term (hybrid front door, ADR-003)**: When `--plugin-dirs` / Python plugins are present or an unported extractor is hit, delegate via the `rust-anything` Python fallback.
  - **Long-term (pure Rust)**: Replace `plugins.py` with an explicit static plugin registry (`Inventory` / trait-object map) for built-in extractors/request-handlers/postprocessors, and optionally support external out-of-process plugins (JSON-RPC / subprocess) or `libloading` if external plugins are ever required.
