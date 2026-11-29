# Rust migration plan: yt-dlp-rs (Python)

1 package, 1065 source files (200930 lines), 53 test files, 0 UI files, grouped into 17 units.

| Ready | Caution | Blocked | Keep in source language |
| ---: | ---: | ---: | ---: |
| 4 | 10 | 3 | 0 |

## Start here

Best first ports: safe to port (readiness) and worth porting (loops and string work, tests, size).

| # | Unit | Lines | Priority | Readiness | Tests | Bridge | Main risks |
| ---: | --- | ---: | ---: | ---: | ---: | --- | --- |
| 1 | `yt_dlp/extractor/youtube/pot/_builtin/` | 100 | 75 | 100 | 2 | PyO3 | Class inheritance (2); Number semantics (2); Exceptions (1) |
| 2 | `yt_dlp/utils/jslib/` | 195 | 72 | 63 | 1 | PyO3 | String offsets and slicing (7); Regexes built at runtime (1); Dynamic typing (18) |
| 3 | `yt_dlp/extractor/youtube/jsc/` | 365 | 69 | 64 | 2 | PyO3 | String offsets and slicing (2); Hash iteration order (1); Dynamic typing (18) |
| 4 | `yt_dlp/__pyinstaller/` | 29 | 59 | 83 | 0 | PyO3 | Generators (10); Exceptions (2) |

### `yt_dlp/extractor/youtube/pot/_builtin/`

100 lines in 3 files, wave 1, priority 75, readiness 100, bridge **PyO3**.

- Import cycle with yt_dlp/postprocessor/, yt_dlp/extractor/youtube/pot/, yt_dlp/extractor/youtube/jsc/_builtin/, yt_dlp/extractor/youtube/jsc/, yt_dlp/extractor/youtube/, yt_dlp/extractor/, yt_dlp/downloader/, yt_dlp/utils/, yt_dlp/networking/, yt_dlp/dependencies/, yt_dlp/compat/, yt_dlp/: port them together.
- Imports `yt_dlp/extractor/youtube/pot/`, `yt_dlp/utils/`: port them first, or port them together.
- 2 test files import it directly.
- Class inheritance x2: `yt_dlp/extractor/youtube/pot/_builtin/memory_cache.py:33`, `yt_dlp/extractor/youtube/pot/_builtin/webpo_cachespec.py:18`
- Number semantics x2: `yt_dlp/extractor/youtube/pot/_builtin/memory_cache.py:49`, `yt_dlp/extractor/youtube/pot/_builtin/webpo_cachespec.py:21`
- Exceptions x1: `yt_dlp/extractor/youtube/pot/_builtin/memory_cache.py:23`

### `yt_dlp/utils/jslib/`

195 lines in 2 files, wave 0, priority 72, readiness 63, bridge **PyO3**.

- Leaf: imports no other unit.
- 1 test file imports it directly.
- String offsets and slicing x7: `yt_dlp/utils/jslib/devalue.py:107`, `yt_dlp/utils/jslib/devalue.py:112`, `yt_dlp/utils/jslib/devalue.py:131`
- Regexes built at runtime x1: `yt_dlp/utils/jslib/devalue.py:121`
- Dynamic typing x18: `yt_dlp/utils/jslib/devalue.py:44`, `yt_dlp/utils/jslib/devalue.py:48`, `yt_dlp/utils/jslib/devalue.py:60`
- Generators x16: `yt_dlp/utils/jslib/devalue.py:65`, `yt_dlp/utils/jslib/devalue.py:75`, `yt_dlp/utils/jslib/devalue.py:81`
- Division and modulo x2: `yt_dlp/utils/jslib/devalue.py:191`, `yt_dlp/utils/jslib/devalue.py:198`
- Exceptions x22: `yt_dlp/utils/jslib/devalue.py:46`, `yt_dlp/utils/jslib/devalue.py:49`, `yt_dlp/utils/jslib/devalue.py:51`

### `yt_dlp/extractor/youtube/jsc/`

365 lines in 4 files, wave 1, priority 69, readiness 64, bridge **PyO3**.

- Import cycle with yt_dlp/postprocessor/, yt_dlp/extractor/youtube/pot/_builtin/, yt_dlp/extractor/youtube/pot/, yt_dlp/extractor/youtube/jsc/_builtin/, yt_dlp/extractor/youtube/, yt_dlp/extractor/, yt_dlp/downloader/, yt_dlp/utils/, yt_dlp/networking/, yt_dlp/dependencies/, yt_dlp/compat/, yt_dlp/: port them together.
- Imports `yt_dlp/`, `yt_dlp/extractor/youtube/jsc/_builtin/`, `yt_dlp/extractor/youtube/pot/`, `yt_dlp/utils/`: port them first, or port them together.
- 2 test files import it directly.
- String offsets and slicing x2: `yt_dlp/extractor/youtube/jsc/_director.py:102`, `yt_dlp/extractor/youtube/jsc/_director.py:182`
- Hash iteration order x1: `yt_dlp/extractor/youtube/jsc/_registry.py:4`
- Dynamic typing x18: `yt_dlp/extractor/youtube/jsc/_director.py:72`, `yt_dlp/extractor/youtube/jsc/_director.py:78`, `yt_dlp/extractor/youtube/jsc/_director.py:138`
- Generators x4: `yt_dlp/extractor/youtube/jsc/provider.py:120`, `yt_dlp/extractor/youtube/jsc/provider.py:122`
- Class inheritance x4: `yt_dlp/extractor/youtube/jsc/provider.py:36`, `yt_dlp/extractor/youtube/jsc/provider.py:83`, `yt_dlp/extractor/youtube/jsc/provider.py:91`
- Exceptions x8: `yt_dlp/extractor/youtube/jsc/_director.py:110`, `yt_dlp/extractor/youtube/jsc/_director.py:128`, `yt_dlp/extractor/youtube/jsc/provider.py:102`
- Number semantics x8: `yt_dlp/extractor/youtube/jsc/_director.py:256`, `yt_dlp/extractor/youtube/jsc/_director.py:265`, `yt_dlp/extractor/youtube/jsc/_director.py:281`

### `yt_dlp/__pyinstaller/`

29 lines in 2 files, wave 0, priority 59, readiness 83, bridge **PyO3**.

- 3 PyPI dependencies not in the crate table: check them by hand.
- Leaf: imports no other unit.
- Generators x10: `yt_dlp/__pyinstaller/hook-yt_dlp.py:21`, `yt_dlp/__pyinstaller/hook-yt_dlp.py:22`, `yt_dlp/__pyinstaller/hook-yt_dlp.py:23`
- Exceptions x2: `yt_dlp/__pyinstaller/hook-yt_dlp.py:7`, `yt_dlp/__pyinstaller/hook-yt_dlp.py:10`

## Order by package

Packages come after the workspace packages they use. Inside a package, port by wave: a unit's imports are in earlier waves.

### 1. yt-dlp (`.`, portable, 53 test files)

| Wave | Unit | Status | Lines | Readiness | Bridge | Main risks |
| ---: | --- | --- | ---: | ---: | --- | --- |
| 0 | `yt_dlp/extractor/youtube/jsc/_builtin/vendor/` | caution | 22 | 99 | PyO3 | Dynamic typing (1); Exceptions (1) |
| 0 | `yt_dlp/__pyinstaller/` | ready | 29 | 83 | PyO3 | Generators (10); Exceptions (2) |
| 0 | `yt_dlp/utils/jslib/` | ready | 195 | 63 | PyO3 | String offsets and slicing (7); Regexes built at runtime (1) |
| 1 | `yt_dlp/extractor/youtube/pot/_builtin/` | ready | 100 | 100 | PyO3 | Class inheritance (2); Number semantics (2) |
| 1 | `yt_dlp/extractor/youtube/jsc/` | ready | 365 | 64 | PyO3 | String offsets and slicing (2); Hash iteration order (1) |
| 1 | `yt_dlp/compat/` | blocked | 254 | 59 | PyO3 | String offsets and slicing (3); Dynamic code (eval, new Function, computed import) (3) |
| 1 | `yt_dlp/extractor/youtube/jsc/_builtin/` | caution | 609 | 54 | PyO3 | String offsets and slicing (3); Generators (14) |
| 1 | `yt_dlp/dependencies/` | caution | 103 | 48 | PyO3 | Dynamic typing (1); Reflection and prototypes (1) |
| 1 | `yt_dlp/extractor/youtube/pot/` | caution | 860 | 41 | PyO3 | String offsets and slicing (4); Hash iteration order (2) |
| 1 | `yt_dlp/` | blocked | 10579 | 0 | PyO3 | String offsets and slicing (123); Hash iteration order (48) |
| 1 | `yt_dlp/downloader/` | caution | 3468 | 0 | PyO3 | String offsets and slicing (22); Hash iteration order (7) |
| 1 | `yt_dlp/extractor/` | caution | 164727 | 0 | PyO3 | Hash iteration order (4529); String offsets and slicing (274) |
| 1 | `yt_dlp/extractor/youtube/` | caution | 8064 | 0 | PyO3 | Hash iteration order (120); String offsets and slicing (25) |
| 1 | `yt_dlp/networking/` | caution | 1961 | 0 | PyO3 | String offsets and slicing (6); Hash iteration order (3) |
| 1 | `yt_dlp/postprocessor/` | caution | 1956 | 0 | PyO3 | String offsets and slicing (12); Regexes built at runtime (9) |
| 1 | `yt_dlp/utils/` | caution | 5621 | 0 | PyO3 | String offsets and slicing (87); Regexes built at runtime (27) |
| 2 | `devscripts/` | blocked | 2017 | 0 | PyO3 | String offsets and slicing (23); Hash iteration order (9) |

## PyPI dependencies

| Package | Units | Rust | Fit | Note |
| --- | ---: | --- | --- | --- |
| `crypto` | 2 | ? | unknown |  |
| `cryptodome` | 2 | ? | unknown |  |
| `curl-cffi` | 2 | ? | unknown |  |
| `mutagen` | 2 | ? | unknown |  |
| `yt-dlp-ejs` | 2 | ? | unknown |  |
| `brotli` | 1 | ? | unknown |  |
| `brotlicffi` | 1 | ? | unknown |  |
| `certifi` | 1 | ? | unknown |  |
| `pyinstaller` | 1 | ? | unknown |  |
| `secretstorage` | 1 | ? | unknown |  |
| `xattr` | 1 | ? | unknown |  |
| `requests` | 3 | reqwest | good |  |
| `urllib3` | 2 | reqwest | good |  |
| `websockets` | 2 | tokio-tungstenite | good |  |

## Blocked

- `devscripts/`: Uses dynamic code (eval, new Function or computed imports).
- `yt_dlp/`: Uses dynamic code (eval, new Function or computed imports).
- `yt_dlp/compat/`: Uses dynamic code (eval, new Function or computed imports).

## Risk guide

- **String offsets and slicing** (High): Rust slices strings at UTF-8 byte offsets that fall on character boundaries. Convert offsets from the source's indexing units as needed and test with non-ASCII text.
- **Regex features the `regex` crate lacks** (High): Lookaround, backreferences and the `y` flag are not in the `regex` crate. Use `fancy-regex` for those patterns, or rewrite them, and test them on non-ASCII text: `\w`, `\b` and case-insensitive matching differ between engines even where a pattern compiles. JS `/i` without `u` never matches a non-ASCII letter to an ASCII one, Rust `(?i)` does (`ſ` matches `s`, the Kelvin sign `K` matches `k`): write `(?i-u)` or compare with `eq_ignore_ascii_case`.
- **Regexes built at runtime** (High): Patterns come from data or config in JS syntax. Rust regex syntax differs, so user-visible behavior can change. Pin it with tests on real patterns.
- **Dynamic code (eval, new Function, computed import)** (High): eval, new Function and computed imports have no Rust equivalent. Keep this part in JS or replace it with an explicit registry.
- **Dynamic typing** (Medium): Values whose shape is checked at runtime need an explicit Rust enum or `serde_json::Value`.
- **Exceptions** (Low): Represent source exceptions with `Result`. Preserve the original exception type and message when errors cross the bridge.
- **Async and promises** (Medium): Promises become futures. Bridge with napi-rs `async fn` or `wasm-bindgen-futures`, or keep the async shell in JS and port the sync core.
- **Generators** (Medium): Lazy generators become iterators, or return a collected Vec across the bridge.
- **Class inheritance** (Medium): Class hierarchies become traits plus composition; `instanceof` checks become enums.
- **Reflection and prototypes** (Medium): Proxy, Reflect, Symbol and prototype tricks need a redesign, not a translation.
- **Number semantics** (Low): JS numbers are f64; bitwise ops truncate to i32; parseInt is lenient. Pick Rust integer types deliberately. Printing differs: `${n}` gives `1e+21`, `1e-7` and `0` for -0 where Rust's `{}` does not, so use `js::number_to_string`. `Math.round` rounds halves up (-2.5 gives -2), Rust's `round` away from zero: use `js::math_round`. `toFixed` rounds exact halves up ((2.5).toFixed(0) is "3"), Rust's `{:.0}` to even.
- **Integer width and overflow** (Medium): Python ints never overflow; C, Go and Java ints wrap or are undefined on overflow. Pick i64, i128 or a bignum crate deliberately, and use wrapping_* where the source wraps.
- **Division and modulo** (Medium): Python `//` and `%` floor toward negative infinity; Rust `/` and `%` truncate: use `div_euclid`/`rem_euclid` or explicit floor math. C division by zero is undefined.
- **Hash iteration order** (High): Set and map iteration order comes from the source language's hash function. A port cannot reproduce it: sort before output, or make the order part of the contract.
- **Concurrency** (Medium): Threads, goroutines and locks need a design in Rust (channels, Send/Sync), not a line-by-line translation; keep concurrency in the caller where possible.
- **Runtime changes to code** (High): Code that rewrites classes or modules at runtime has no Rust equivalent: keep it in the source language and port the stable parts.
- **Clock and random numbers** (Low): Results that depend on the time or on random numbers differ on every run, so a plain recording cannot pin them down. Record with `record --pin-clock` (TS/JS with the napi bridge, Python): `Date.now()`, `new Date()` and `Math.random` (`time.time`, `datetime.now` and `random`) then return fixed values during record, diff and gate, and the port reads the same ones from `src/port/pinned.rs` (`now_ms()`, `random()`, a documented mulberry32). Or pass the time and the seed in as parameters.

## Whole app

Shape: **cli**.

| Entry point | Kind | Found from |
| --- | --- | --- |
| yt-dlp: `yt_dlp:main` | cli | pyproject.toml scripts |
| `devscripts/cli_to_api.py` | cli | `if __name__ == '__main__'` at devscripts/cli_to_api.py:45 |
| `devscripts/generate_third_party_licenses.py` | cli | `if __name__ == '__main__'` at devscripts/generate_third_party_licenses.py:393 |
| `devscripts/install_deps.py` | cli | `if __name__ == '__main__'` at devscripts/install_deps.py:102 |
| `devscripts/make_changelog.py` | cli | `if __name__ == '__main__'` at devscripts/make_changelog.py:520 |
| `devscripts/make_issue_template.py` | cli | `if __name__ == '__main__'` at devscripts/make_issue_template.py:74 |
| `devscripts/make_lazy_extractors.py` | cli | `if __name__ == '__main__'` at devscripts/make_lazy_extractors.py:114 |
| `devscripts/make_supportedsites.py` | cli | `if __name__ == '__main__'` at devscripts/make_supportedsites.py:30 |
| `devscripts/prepare_manpage.py` | cli | `if __name__ == '__main__'` at devscripts/prepare_manpage.py:118 |
| `devscripts/run_tests.py` | cli | `if __name__ == '__main__'` at devscripts/run_tests.py:85 |
| `devscripts/setup_variables.py` | cli | `if __name__ == '__main__'` at devscripts/setup_variables.py:115 |
| `devscripts/update-version.py` | cli | `if __name__ == '__main__'` at devscripts/update-version.py:40 |
| `devscripts/update_changelog.py` | cli | `if __name__ == '__main__'` at devscripts/update_changelog.py:16 |
| `yt_dlp/__main__.py` | cli | `if __name__ == '__main__'` at yt_dlp/__main__.py:16 |

### Every dependency

| Dependency | Declared | Used by | Rust | Fit | Note |
| --- | --- | --- | --- | --- | --- |
| `crypto` | no | 2 | ? | unknown |  |
| `cryptodome` | no | 2 | ? | unknown |  |
| `curl-cffi` | no | 2 | ? | unknown |  |
| `mutagen` | no | 2 | ? | unknown |  |
| `yt-dlp-ejs` | no | 2 | ? | unknown |  |
| `brotli` | no | 1 | ? | unknown |  |
| `brotlicffi` | no | 1 | ? | unknown |  |
| `certifi` | no | 1 | ? | unknown |  |
| `pyinstaller` | no | 1 | ? | unknown |  |
| `secretstorage` | no | 1 | ? | unknown |  |
| `xattr` | no | 1 | ? | unknown |  |
| `requests` (also `urllib3`) | no | 3 | reqwest | good |  |
| `websockets` | no | 2 | tokio-tungstenite | good |  |

### Pieces, in port order

- wave 0: `yt_dlp/__pyinstaller/` (29 lines)
- wave 0: `yt_dlp/extractor/youtube/jsc/_builtin/vendor/` (22 lines)
- wave 0: `yt_dlp/utils/jslib/` (195 lines)
- wave 1: `yt_dlp/`, `yt_dlp/compat/`, `yt_dlp/dependencies/`, `yt_dlp/downloader/`, `yt_dlp/extractor/`, `yt_dlp/extractor/youtube/`, `yt_dlp/extractor/youtube/jsc/`, `yt_dlp/extractor/youtube/jsc/_builtin/`, `yt_dlp/extractor/youtube/pot/`, `yt_dlp/extractor/youtube/pot/_builtin/`, `yt_dlp/networking/`, `yt_dlp/postprocessor/`, `yt_dlp/utils/`, tangled: one piece (198667 lines)
- wave 2: `devscripts/` (2017 lines)

### Decisions for the user

**D1** (shape): The app is a cli, entered through yt-dlp (yt_dlp:main), devscripts/cli_to_api.py, devscripts/generate_third_party_licenses.py, devscripts/install_deps.py, devscripts/make_changelog.py, devscripts/make_issue_template.py, devscripts/make_lazy_extractors.py, devscripts/make_supportedsites.py, devscripts/prepare_manpage.py, devscripts/run_tests.py, devscripts/setup_variables.py, devscripts/update-version.py, devscripts/update_changelog.py, yt_dlp/__main__.py. Port every entry point, in that shape?

> Yes: a clap front door (`app front-door`) takes every command over first

**D2** (blocked devscripts/): devscripts/ is blocked: Uses dynamic code (eval, new Function or computed imports). Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D3** (blocked yt_dlp/): yt_dlp/ is blocked: Uses dynamic code (eval, new Function or computed imports). Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D4** (blocked yt_dlp/compat/): yt_dlp/compat/ is blocked: Uses dynamic code (eval, new Function or computed imports). Rework that part in Rust, or keep the unit outside?

> Research the blocker first; then port it with the piece that uses it

**D5** (dependency crypto): Which crate replaces crypto (used by 2 units)?

> Research it against primary sources into rust/research/crypto.md before porting what uses it

**D6** (dependency cryptodome): Which crate replaces cryptodome (used by 2 units)?

> Research it against primary sources into rust/research/cryptodome.md before porting what uses it

**D7** (dependency curl-cffi): Which crate replaces curl-cffi (used by 2 units)?

> Research it against primary sources into rust/research/curl-cffi.md before porting what uses it

**D8** (dependency mutagen): Which crate replaces mutagen (used by 2 units)?

> Research it against primary sources into rust/research/mutagen.md before porting what uses it

**D9** (dependency yt-dlp-ejs): Which crate replaces yt-dlp-ejs (used by 2 units)?

> Research it against primary sources into rust/research/yt-dlp-ejs.md before porting what uses it

**D10** (dependency brotli): Which crate replaces brotli (used by 1 unit)?

> Research it against primary sources into rust/research/brotli.md before porting what uses it

**D11** (dependency brotlicffi): Which crate replaces brotlicffi (used by 1 unit)?

> Research it against primary sources into rust/research/brotlicffi.md before porting what uses it

**D12** (dependency certifi): Which crate replaces certifi (used by 1 unit)?

> Research it against primary sources into rust/research/certifi.md before porting what uses it

**D13** (dependency pyinstaller): Which crate replaces pyinstaller (used by 1 unit)?

> Research it against primary sources into rust/research/pyinstaller.md before porting what uses it

**D14** (dependency secretstorage): Which crate replaces secretstorage (used by 1 unit)?

> Research it against primary sources into rust/research/secretstorage.md before porting what uses it

**D15** (dependency xattr): Which crate replaces xattr (used by 1 unit)?

> Research it against primary sources into rust/research/xattr.md before porting what uses it

**D16** (tangled units): yt_dlp/, yt_dlp/compat/, yt_dlp/dependencies/, yt_dlp/downloader/, yt_dlp/extractor/, yt_dlp/extractor/youtube/, yt_dlp/extractor/youtube/jsc/, yt_dlp/extractor/youtube/jsc/_builtin/, yt_dlp/extractor/youtube/pot/, yt_dlp/extractor/youtube/pot/_builtin/, yt_dlp/networking/, yt_dlp/postprocessor/, yt_dlp/utils/ import each other (198667 lines). Port them as one piece?

> Yes: one piece in wave 1, no glue between its parts

