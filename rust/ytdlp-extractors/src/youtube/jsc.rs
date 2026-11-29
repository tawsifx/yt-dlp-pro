//! Native JS Challenge (`jsc`) solver framework for YouTube `n` and `sig` challenges,
//! supporting an embedded zero-dependency QuickJS-NG runtime alongside external runtimes.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use indexmap::IndexMap;
use regex::Regex;
use rquickjs::{CatchResultExt, Context, Ctx, Runtime};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha3::{Digest, Sha3_512};

use crate::model::ExtractorError;

/// Vendored `yt-dlp-ejs` version (`yt_dlp/extractor/youtube/jsc/_builtin/vendor/_info.py`).
pub const VENDORED_EJS_VERSION: &str = "0.8.0";

/// Embedded minified `yt-dlp-ejs` v0.8.0 AST library bundle (`meriyah` + `astring`).
pub const VENDORED_EJS_LIB_MIN_JS: &str =
    include_str!("../../assets/ejs/0.8.0/yt.solver.lib.min.js");

/// Embedded minified `yt-dlp-ejs` v0.8.0 core challenge solver (`jsc()`).
pub const VENDORED_EJS_CORE_MIN_JS: &str =
    include_str!("../../assets/ejs/0.8.0/yt.solver.core.min.js");

/// Player JS input passed to `yt-dlp-ejs`: either raw `base.js` or cached `preprocessed_player`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerSource<'a> {
    Raw(&'a str),
    Preprocessed(&'a str),
}

/// Full output of a JS challenge solve batch, optionally carrying `preprocessed_player` for caching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsChallengeSolveResult {
    pub responses: Vec<JsChallengeProviderResponse>,
    pub preprocessed_player: Option<String>,
}

/// Known SHA3-512 hashes for `yt-dlp-ejs` v0.8.0 scripts.
pub const VENDORED_EJS_HASHES: &[(&str, &str)] = &[
    (
        "yt.solver.bun.lib.js",
        "6ff45e94de9f0ea936a183c48173cfa9ce526ee4b7544cd556428427c1dd53c8073ef0174e79b320252bf0e7c64b0032cc1cf9c4358f3fda59033b7caa01c241",
    ),
    (
        "yt.solver.core.js",
        "c163a6f376db6ce3da47d516a28a8f2a0554ae95c58dc766f0a6e2b3894f2cef1ee07fa84beb442fa471aac4f300985added1657c7c94c4d1cfefe68920ab599",
    ),
    (
        "yt.solver.core.min.js",
        "ee5b307d07f55e91e4723edf5ac205cc877a474187849d757dc1322e38427b157a9d706d510c1723d3670f98e5a3f8cbcde77874a80406bd7204bc9fea30f283",
    ),
    (
        "yt.solver.deno.lib.js",
        "9c8ee3ab6c23e443a5a951e3ac73c6b8c1c8fb34335e7058a07bf99d349be5573611de00536dcd03ecd3cf34014c4e9b536081de37af3637c5390c6a6fd6a0f0",
    ),
    (
        "yt.solver.lib.js",
        "1ee3753a8222fc855f5c39db30a9ccbb7967dbe1fb810e86dc9a89aa073a0907f294c720e9b65427d560a35aa1ce6af19ef854d9126a05ca00afe03f72047733",
    ),
    (
        "yt.solver.lib.min.js",
        "8420c259ad16e99ce004e4651ac1bcabb53b4457bf5668a97a9359be9a998a789fee8ab124ee17f91a2ea8fd84e0f2b2fc8eabcaf0b16a186ba734cf422ad053",
    ),
];

/// JS challenge type (`n` parameter throttling or `sig` signature cipher).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JsChallengeType {
    N,
    Sig,
}

/// Input payload for a JS challenge request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsChallengeInput {
    pub player_url: String,
    pub challenges: Vec<String>,
}

/// Request to solve one or more `n` or `sig` challenges for a YouTube player.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsChallengeRequest {
    #[serde(rename = "type")]
    pub challenge_type: JsChallengeType,
    pub input: JsChallengeInput,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_id: Option<String>,
}

impl JsChallengeRequest {
    /// Validate that the request has a non-empty `player_url` and at least one challenge.
    pub fn validate(&self) -> Result<(), ExtractorError> {
        if self.input.player_url.trim().is_empty() {
            return Err(ExtractorError::JsChallenge(
                "JsChallengeRequest missing player_url".to_owned(),
            ));
        }
        if self.input.challenges.is_empty() {
            return Err(ExtractorError::JsChallenge(
                "JsChallengeRequest has empty challenges list".to_owned(),
            ));
        }
        Ok(())
    }
}

/// Output mapping original challenge string -> solved string.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct JsChallengeOutput {
    pub results: IndexMap<String, String>,
}

/// Solved JS challenge response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsChallengeResponse {
    #[serde(rename = "type")]
    pub challenge_type: JsChallengeType,
    pub output: JsChallengeOutput,
}

/// Per-request outcome returned by a JS challenge provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JsChallengeProviderResponse {
    pub request: JsChallengeRequest,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response: Option<JsChallengeResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// External JavaScript runtime kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum JsRuntimeKind {
    Deno,
    Node,
    Bun,
    QuickJs,
}

impl JsRuntimeKind {
    /// Default executable name on `PATH`.
    pub const fn default_executable(self) -> &'static str {
        match self {
            Self::Deno => "deno",
            Self::Node => "node",
            Self::Bun => "bun",
            Self::QuickJs => "quickjs",
        }
    }

    /// Default preference priority matching `yt-dlp`.
    pub const fn default_preference(self) -> i32 {
        match self {
            Self::Deno => 1000,
            Self::QuickJs => 850,
            Self::Node => 800,
            Self::Bun => 750,
        }
    }
}

/// Compute lowercase hex SHA3-512 digest of `data`.
pub fn sha3_512_hex(data: &[u8]) -> String {
    let mut hasher = Sha3_512::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

/// Verify `data` matches `expected_hex` under SHA3-512 (case-insensitive).
pub fn verify_sha3_512(data: &[u8], expected_hex: &str) -> Result<(), ExtractorError> {
    let actual = sha3_512_hex(data);
    if !actual.eq_ignore_ascii_case(expected_hex.trim()) {
        return Err(ExtractorError::JsChallenge(format!(
            "SHA3-512 hash mismatch: expected {}, got {actual}",
            expected_hex.trim()
        )));
    }
    Ok(())
}

/// External JS runtime solver shelling out to `deno` / `node` / `bun` / `quickjs`
/// via `std::process::Command`.
#[derive(Debug, Clone)]
pub struct ExternalJsRuntime {
    pub kind: JsRuntimeKind,
    pub executable: PathBuf,
    pub verify_hashes: bool,
}

impl ExternalJsRuntime {
    /// Create a new `ExternalJsRuntime` using the default executable name for `kind`.
    pub fn new(kind: JsRuntimeKind) -> Self {
        Self {
            kind,
            executable: PathBuf::from(kind.default_executable()),
            verify_hashes: true,
        }
    }

    /// Create an `ExternalJsRuntime` with an explicit executable path.
    pub fn with_executable(kind: JsRuntimeKind, executable: impl Into<PathBuf>) -> Self {
        Self {
            kind,
            executable: executable.into(),
            verify_hashes: true,
        }
    }

    /// Build CLI arguments for the selected runtime.
    ///
    /// For `QuickJs`, `script_path` is passed to `--script <path>` (since QuickJS
    /// reads from a file); for `Deno`, `Node`, and `Bun`, stdin (`-`) is used.
    pub fn build_command_args(&self, script_path: Option<&Path>) -> Vec<String> {
        match self.kind {
            JsRuntimeKind::Deno => vec![
                "run".into(),
                "--ext=js".into(),
                "--no-code-cache".into(),
                "--no-prompt".into(),
                "--no-remote".into(),
                "--no-lock".into(),
                "--node-modules-dir=none".into(),
                "--no-config".into(),
                "-".into(),
            ],
            JsRuntimeKind::Node => vec!["--input-type=module".into(), "-".into()],
            JsRuntimeKind::Bun => vec!["run".into(), "--no-install".into(), "-".into()],
            JsRuntimeKind::QuickJs => {
                let path_str = script_path
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "-".into());
                vec!["--script".into(), path_str]
            }
        }
    }

    /// Build the IPC JS payload combining `lib_js`, `core_js`, and `jsc(<input_json>)`.
    pub fn build_ipc_payload(
        lib_js: &str,
        core_js: &str,
        player_js: &str,
        requests: &[JsChallengeRequest],
    ) -> Result<String, ExtractorError> {
        Self::build_ipc_payload_with_source(
            lib_js,
            core_js,
            PlayerSource::Raw(player_js),
            false,
            requests,
        )
    }

    /// Build the IPC JS payload supporting either raw `base.js` or cached `preprocessed_player`.
    pub fn build_ipc_payload_with_source(
        lib_js: &str,
        core_js: &str,
        player: PlayerSource<'_>,
        output_preprocessed: bool,
        requests: &[JsChallengeRequest],
    ) -> Result<String, ExtractorError> {
        let input_json = build_jsc_input_json(player, output_preprocessed, requests)?;
        Ok(format!(
            "{lib_js}\nObject.assign(globalThis, typeof lib !== 'undefined' ? lib : {{}});\n{core_js}\nconsole.log(JSON.stringify(jsc({input_json})));\n"
        ))
    }

    /// Parse the JSON stdout returned by `yt.solver.core.js` into [`JsChallengeProviderResponse`]s.
    pub fn parse_ipc_output(
        stdout: &str,
        requests: &[JsChallengeRequest],
    ) -> Result<Vec<JsChallengeProviderResponse>, ExtractorError> {
        Ok(Self::parse_ipc_output_full(stdout, requests)?.responses)
    }

    /// Parse the JSON stdout returned by `yt.solver.core.js`, including `preprocessed_player`.
    pub fn parse_ipc_output_full(
        stdout: &str,
        requests: &[JsChallengeRequest],
    ) -> Result<JsChallengeSolveResult, ExtractorError> {
        let trimmed = stdout.trim();
        let val: Value = serde_json::from_str(trimmed).map_err(|e| {
            ExtractorError::parse("jsc stdout", format!("Invalid JSON from JS runtime: {e}"))
        })?;

        let msg_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        if msg_type == "error" {
            let err_msg = val
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("Unknown JS solver error");
            return Err(ExtractorError::JsChallenge(err_msg.to_owned()));
        }
        if msg_type != "result" {
            return Err(ExtractorError::JsChallenge(format!(
                "Unexpected jsc response type: '{msg_type}'"
            )));
        }

        let preprocessed_player = val
            .get("preprocessed_player")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        let responses = val
            .get("responses")
            .and_then(Value::as_array)
            .ok_or_else(|| ExtractorError::MissingField("jsc.responses".to_owned()))?;

        if responses.len() != requests.len() {
            return Err(ExtractorError::JsChallenge(format!(
                "Expected {} jsc responses, got {}",
                requests.len(),
                responses.len()
            )));
        }

        let mut out = Vec::with_capacity(requests.len());
        for (req, resp_val) in requests.iter().zip(responses.iter()) {
            let status = resp_val
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("error");
            if status == "result" {
                let mut results = IndexMap::new();
                if let Some(data) = resp_val.get("data").and_then(Value::as_object) {
                    for (k, v) in data {
                        if let Some(s) = v.as_str() {
                            results.insert(k.clone(), s.to_owned());
                        }
                    }
                }
                out.push(JsChallengeProviderResponse {
                    request: req.clone(),
                    response: Some(JsChallengeResponse {
                        challenge_type: req.challenge_type,
                        output: JsChallengeOutput { results },
                    }),
                    error: None,
                });
            } else {
                let err_msg = resp_val
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("Challenge failed")
                    .to_owned();
                out.push(JsChallengeProviderResponse {
                    request: req.clone(),
                    response: None,
                    error: Some(err_msg),
                });
            }
        }

        Ok(JsChallengeSolveResult {
            responses: out,
            preprocessed_player,
        })
    }

    /// Verify script SHA3-512 hashes (if enabled) and execute the external JS runtime.
    pub fn solve(
        &self,
        lib_js: &str,
        core_js: &str,
        expected_lib_hash: Option<&str>,
        expected_core_hash: Option<&str>,
        player_js: &str,
        requests: &[JsChallengeRequest],
    ) -> Result<Vec<JsChallengeProviderResponse>, ExtractorError> {
        Ok(self
            .solve_with_source(
                lib_js,
                core_js,
                expected_lib_hash,
                expected_core_hash,
                PlayerSource::Raw(player_js),
                false,
                requests,
            )?
            .responses)
    }

    /// Execute the external JS runtime against either raw `base.js` or cached `preprocessed_player`.
    #[allow(clippy::too_many_arguments)]
    pub fn solve_with_source(
        &self,
        lib_js: &str,
        core_js: &str,
        expected_lib_hash: Option<&str>,
        expected_core_hash: Option<&str>,
        player: PlayerSource<'_>,
        output_preprocessed: bool,
        requests: &[JsChallengeRequest],
    ) -> Result<JsChallengeSolveResult, ExtractorError> {
        if self.verify_hashes {
            if let Some(h) = expected_lib_hash {
                verify_sha3_512(lib_js.as_bytes(), h)?;
            }
            if let Some(h) = expected_core_hash {
                verify_sha3_512(core_js.as_bytes(), h)?;
            }
        }

        let payload = Self::build_ipc_payload_with_source(
            lib_js,
            core_js,
            player,
            output_preprocessed,
            requests,
        )?;

        let output = if self.kind == JsRuntimeKind::QuickJs {
            let tmp_path =
                std::env::temp_dir().join(format!("ytdlp_jsc_{}.js", std::process::id()));
            std::fs::write(&tmp_path, payload.as_bytes())?;
            let args = self.build_command_args(Some(&tmp_path));
            let res = Command::new(&self.executable).args(&args).output();
            let _ = std::fs::remove_file(&tmp_path);
            res?
        } else {
            let args = self.build_command_args(None);
            let mut child = Command::new(&self.executable)
                .args(&args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()?;

            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(payload.as_bytes())?;
            }
            child.wait_with_output()?
        };

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(ExtractorError::JsChallenge(format!(
                "JS runtime exited with {}: {}",
                output.status,
                stderr.trim()
            )));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        Self::parse_ipc_output_full(&stdout, requests)
    }
}

fn build_jsc_input_json(
    player: PlayerSource<'_>,
    output_preprocessed: bool,
    requests: &[JsChallengeRequest],
) -> Result<String, ExtractorError> {
    for req in requests {
        req.validate()?;
    }

    let req_items: Vec<Value> = requests
        .iter()
        .map(|r| {
            json!({
                "type": match r.challenge_type {
                    JsChallengeType::N => "n",
                    JsChallengeType::Sig => "sig",
                },
                "challenges": r.input.challenges,
            })
        })
        .collect();

    let input = match player {
        PlayerSource::Raw(player_js) => json!({
            "type": "player",
            "player": player_js,
            "requests": req_items,
            "output_preprocessed": output_preprocessed,
        }),
        PlayerSource::Preprocessed(preprocessed) => json!({
            "type": "preprocessed",
            "preprocessed_player": preprocessed,
            "requests": req_items,
        }),
    };

    serde_json::to_string(&input).map_err(|e| ExtractorError::JsChallenge(e.to_string()))
}

/// Embedded sandboxed QuickJS-NG runtime (`rquickjs`) with memory, stack, and deadline limits.
#[derive(Debug, Clone)]
pub struct EmbeddedJsRuntime {
    pub memory_limit_bytes: usize,
    pub max_stack_bytes: usize,
    pub timeout: Duration,
}

impl Default for EmbeddedJsRuntime {
    fn default() -> Self {
        Self {
            memory_limit_bytes: 256 * 1024 * 1024,
            max_stack_bytes: 1024 * 1024,
            timeout: Duration::from_secs(15),
        }
    }
}

impl EmbeddedJsRuntime {
    /// Create a new [`EmbeddedJsRuntime`] with default safety limits.
    pub fn new() -> Self {
        Self::default()
    }

    fn run_on_sized_thread<F, T>(&self, task: F) -> Result<T, ExtractorError>
    where
        F: FnOnce(&Ctx<'_>) -> Result<T, ExtractorError> + Send,
        T: Send,
    {
        let memory_limit_bytes = self.memory_limit_bytes;
        let max_stack_bytes = self.max_stack_bytes;
        let timeout = self.timeout;

        std::thread::scope(|s| {
            // macOS secondary threads default to 512 KB stack; allocate 8 MB so deep
            // QuickJS-NG parser/AST calls never hit host stack overflow before JS stack limit.
            let builder = std::thread::Builder::new()
                .name("ytdlp-qjs".to_owned())
                .stack_size(8 * 1024 * 1024);
            let handle = builder
                .spawn_scoped(s, move || {
                    let runtime = Runtime::new().map_err(|e| {
                        ExtractorError::JsChallenge(format!("QuickJS-NG init failed: {e}"))
                    })?;
                    runtime.set_memory_limit(memory_limit_bytes);
                    runtime.set_max_stack_size(max_stack_bytes);
                    let deadline = Instant::now() + timeout;
                    runtime.set_interrupt_handler(Some(Box::new(move || {
                        Instant::now() >= deadline
                    })));

                    let context = Context::full(&runtime).map_err(|e| {
                        ExtractorError::JsChallenge(format!("QuickJS-NG context init failed: {e}"))
                    })?;
                    let res = context.with(|ctx| {
                        let _ = ctx.eval::<(), _>(
                            "var console = { log: function(){}, warn: function(){}, error: function(){} };",
                        );
                        task(&ctx)
                    });
                    runtime.set_interrupt_handler(None);
                    res
                })
                .map_err(|e| {
                    ExtractorError::JsChallenge(format!("Failed to spawn QuickJS-NG thread: {e}"))
                })?;

            match handle.join() {
                Ok(res) => res,
                Err(_) => Err(ExtractorError::JsChallenge(
                    "QuickJS-NG worker thread panicked".to_owned(),
                )),
            }
        })
    }

    /// Evaluate a JS snippet in a sandboxed QuickJS-NG `Context` and return the result as a `String`.
    pub fn eval_expression(&self, js: &str) -> Result<String, ExtractorError> {
        let code = js.to_owned();
        self.run_on_sized_thread(move |ctx| {
            let expr = format!("String((function() {{ return ({code}); }})())");
            match ctx.eval::<String, _>(expr) {
                Ok(s) => Ok(s),
                Err(_) => {
                    let val: rquickjs::Value<'_> =
                        ctx.eval(code.as_bytes()).catch(ctx).map_err(|e| {
                            ExtractorError::JsChallenge(format!("QuickJS-NG eval error: {e}"))
                        })?;
                    val.get::<String>().or_else(|_| {
                        let global = ctx.globals();
                        let s_fn: rquickjs::Function<'_> = global.get("String").map_err(|e| {
                            ExtractorError::JsChallenge(format!("QuickJS-NG String error: {e}"))
                        })?;
                        s_fn.call::<_, String>((val,)).map_err(|e| {
                            ExtractorError::JsChallenge(format!(
                                "QuickJS-NG string conversion error: {e}"
                            ))
                        })
                    })
                }
            }
        })
    }

    /// Solve `yt-dlp-ejs` challenges in-process without spawning any external runtime.
    pub fn solve_ejs(
        &self,
        lib_js: &str,
        core_js: &str,
        player_js: &str,
        requests: &[JsChallengeRequest],
    ) -> Result<Vec<JsChallengeProviderResponse>, ExtractorError> {
        Ok(self
            .solve_ejs_with_source(lib_js, core_js, PlayerSource::Raw(player_js), requests)?
            .responses)
    }

    /// Solve `yt-dlp-ejs` challenges from either raw `base.js` (returning `preprocessed_player`)
    /// or an already-cached `preprocessed_player`.
    pub fn solve_ejs_with_source(
        &self,
        lib_js: &str,
        core_js: &str,
        player: PlayerSource<'_>,
        requests: &[JsChallengeRequest],
    ) -> Result<JsChallengeSolveResult, ExtractorError> {
        let output_preprocessed = matches!(player, PlayerSource::Raw(_));
        let input_json = build_jsc_input_json(player, output_preprocessed, requests)?;
        let script = format!(
            "{lib_js}\nObject.assign(globalThis, typeof lib !== 'undefined' ? lib : {{}});\n{core_js}\nJSON.stringify(jsc({input_json}));\n"
        );
        let output = self.run_on_sized_thread(move |ctx| {
            ctx.eval::<String, _>(script.as_bytes())
                .catch(ctx)
                .map_err(|e| ExtractorError::JsChallenge(format!("QuickJS-NG EJS error: {e}")))
        })?;
        ExternalJsRuntime::parse_ipc_output_full(&output, requests)
    }

    /// Solve `sig` and `n` challenges directly from YouTube `base.js` source code in-process.
    pub fn solve_player_js(
        &self,
        player_js: &str,
        requests: &[JsChallengeRequest],
    ) -> Result<Vec<JsChallengeProviderResponse>, ExtractorError> {
        for req in requests {
            req.validate()?;
        }

        let mut sig_program: Option<(String, String)> = None;
        let mut n_program: Option<(String, String)> = None;
        let mut responses = Vec::with_capacity(requests.len());

        for req in requests {
            let solved = match req.challenge_type {
                JsChallengeType::Sig => {
                    if sig_program.is_none() {
                        sig_program = extract_sig_program(player_js);
                    }
                    match &sig_program {
                        Some((fn_name, program)) => {
                            self.run_single_fn_batch(fn_name, program, &req.input.challenges)
                        }
                        None => Err(ExtractorError::JsChallenge(
                            "Could not locate sig decipher function in player JS".to_owned(),
                        )),
                    }
                }
                JsChallengeType::N => {
                    if n_program.is_none() {
                        n_program = extract_n_program(player_js);
                    }
                    match &n_program {
                        Some((fn_name, program)) => {
                            self.run_single_fn_batch(fn_name, program, &req.input.challenges)
                        }
                        None => Err(ExtractorError::JsChallenge(
                            "Could not locate n-parameter transform function in player JS"
                                .to_owned(),
                        )),
                    }
                }
            };

            match solved {
                Ok(results) => responses.push(JsChallengeProviderResponse {
                    request: req.clone(),
                    response: Some(JsChallengeResponse {
                        challenge_type: req.challenge_type,
                        output: JsChallengeOutput { results },
                    }),
                    error: None,
                }),
                Err(err) => responses.push(JsChallengeProviderResponse {
                    request: req.clone(),
                    response: None,
                    error: Some(err.to_string()),
                }),
            }
        }

        Ok(responses)
    }

    fn run_single_fn_batch(
        &self,
        fn_name: &str,
        program: &str,
        challenges: &[String],
    ) -> Result<IndexMap<String, String>, ExtractorError> {
        let program_owned = program.to_owned();
        let fn_name_owned = fn_name.to_owned();
        let challenges_owned = challenges.to_vec();

        self.run_on_sized_thread(move |ctx| {
            ctx.eval::<(), _>(program_owned.as_bytes())
                .catch(ctx)
                .map_err(|e| ExtractorError::JsChallenge(format!("Player JS load failed: {e}")))?;

            let mut results = IndexMap::with_capacity(challenges_owned.len());
            for ch in &challenges_owned {
                let arg_json = serde_json::to_string(ch)
                    .map_err(|e| ExtractorError::JsChallenge(e.to_string()))?;
                let call_expr = format!("String({fn_name_owned}({arg_json}))");
                let solved = ctx
                    .eval::<String, _>(call_expr.as_bytes())
                    .catch(ctx)
                    .map_err(|e| {
                        ExtractorError::JsChallenge(format!(
                            "Player JS call {fn_name_owned}(...) failed: {e}"
                        ))
                    })?;
                results.insert(ch.clone(), solved);
            }
            Ok(results)
        })
    }
}

/// Orchestrates embedded QuickJS-NG + vendored `yt-dlp-ejs` and optional external JS runtimes.
#[derive(Debug, Clone)]
pub struct JsChallengeDirector {
    pub embedded: EmbeddedJsRuntime,
    pub external: Vec<ExternalJsRuntime>,
    pub ejs_bundle: Option<(String, String)>,
    /// Automatically fall back to `deno` on `PATH` if embedded QuickJS-NG fails and no
    /// explicit `--js-runtimes` were configured.
    pub auto_deno_fallback: bool,
}

impl Default for JsChallengeDirector {
    fn default() -> Self {
        Self {
            embedded: EmbeddedJsRuntime::new(),
            external: Vec::new(),
            ejs_bundle: Some((
                VENDORED_EJS_LIB_MIN_JS.to_owned(),
                VENDORED_EJS_CORE_MIN_JS.to_owned(),
            )),
            auto_deno_fallback: true,
        }
    }
}

impl JsChallengeDirector {
    /// Construct a director from CLI `--js-runtimes` specs (`runtime[:path]`) with bundled `yt-dlp-ejs`.
    pub fn from_runtime_specs(specs: &[String]) -> Self {
        let mut external = Vec::new();
        for raw in specs {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let (kind_str, path_opt) = match trimmed.split_once(':') {
                Some((k, p)) => (k.trim(), Some(p.trim()).filter(|p| !p.is_empty())),
                None => (trimmed, None),
            };
            let kind = match kind_str.to_ascii_lowercase().as_str() {
                "deno" => JsRuntimeKind::Deno,
                "quickjs" | "qjs" => JsRuntimeKind::QuickJs,
                "node" | "nodejs" => JsRuntimeKind::Node,
                "bun" => JsRuntimeKind::Bun,
                _ => continue,
            };
            let rt = match path_opt {
                Some(p) => ExternalJsRuntime::with_executable(kind, p),
                None => ExternalJsRuntime::new(kind),
            };
            external.push(rt);
        }
        external.sort_by(|a, b| {
            b.kind
                .default_preference()
                .cmp(&a.kind.default_preference())
        });
        let auto_deno_fallback = external.is_empty();
        Self {
            embedded: EmbeddedJsRuntime::new(),
            external,
            ejs_bundle: Some((
                VENDORED_EJS_LIB_MIN_JS.to_owned(),
                VENDORED_EJS_CORE_MIN_JS.to_owned(),
            )),
            auto_deno_fallback,
        }
    }

    /// Attach a `(lib_js, core_js)` bundle for in-process or external `yt-dlp-ejs` solving.
    pub fn with_ejs_bundle(mut self, lib_js: String, core_js: String) -> Self {
        self.ejs_bundle = Some((lib_js, core_js));
        self
    }

    /// Solve challenges using embedded QuickJS-NG + EJS, external `--js-runtimes` if configured,
    /// and returning any `preprocessed_player` for subsequent instant solves.
    pub fn solve_with_source(
        &self,
        player: PlayerSource<'_>,
        requests: &[JsChallengeRequest],
    ) -> Result<JsChallengeSolveResult, ExtractorError> {
        if let Some((lib_js, core_js)) = &self.ejs_bundle {
            if matches!(player, PlayerSource::Raw(_)) && !self.external.is_empty() {
                for ext in &self.external {
                    if let Ok(res) =
                        ext.solve_with_source(lib_js, core_js, None, None, player, true, requests)
                        && all_requests_solved(&res.responses)
                    {
                        return Ok(res);
                    }
                }
            }

            if let Ok(res) = self
                .embedded
                .solve_ejs_with_source(lib_js, core_js, player, requests)
                && all_requests_solved(&res.responses)
            {
                return Ok(res);
            }

            if matches!(player, PlayerSource::Preprocessed(_)) && !self.external.is_empty() {
                for ext in &self.external {
                    if let Ok(res) =
                        ext.solve_with_source(lib_js, core_js, None, None, player, false, requests)
                        && all_requests_solved(&res.responses)
                    {
                        return Ok(res);
                    }
                }
            }

            if self.auto_deno_fallback {
                let deno = ExternalJsRuntime::new(JsRuntimeKind::Deno);
                let save_preprocessed = matches!(player, PlayerSource::Raw(_));
                if let Ok(res) = deno.solve_with_source(
                    lib_js,
                    core_js,
                    None,
                    None,
                    player,
                    save_preprocessed,
                    requests,
                ) && all_requests_solved(&res.responses)
                {
                    return Ok(res);
                }
            }
        }

        match player {
            PlayerSource::Raw(player_js) => {
                let responses = self.embedded.solve_player_js(player_js, requests)?;
                Ok(JsChallengeSolveResult {
                    responses,
                    preprocessed_player: None,
                })
            }
            PlayerSource::Preprocessed(_) => Err(ExtractorError::JsChallenge(
                "Preprocessed player solving requires an EJS bundle".to_owned(),
            )),
        }
    }

    /// Solve challenges from raw `base.js` using embedded QuickJS-NG + EJS first, then fallbacks.
    pub fn solve(
        &self,
        player_js: &str,
        requests: &[JsChallengeRequest],
    ) -> Result<Vec<JsChallengeProviderResponse>, ExtractorError> {
        Ok(self
            .solve_with_source(PlayerSource::Raw(player_js), requests)?
            .responses)
    }
}

fn all_requests_solved(resps: &[JsChallengeProviderResponse]) -> bool {
    !resps.is_empty() && resps.iter().all(|r| r.response.is_some())
}

fn extract_sig_program(player_js: &str) -> Option<(String, String)> {
    let patterns = [
        r#"(?s)set\(["']alr["'],\s*["']yes["']\);\s*[a-zA-Z0-9_$]+\s*&&\s*\([a-zA-Z0-9_$]+\s*=\s*([a-zA-Z0-9_$]+)\(decodeURIComponent\("#,
        r"\b[a-zA-Z0-9_$]+\s*&&\s*\(\s*[a-zA-Z0-9_$]+\s*=\s*([a-zA-Z0-9_$]{2,})\(\s*decodeURIComponent\(\s*[a-zA-Z0-9_$]+\s*\)\s*\)\s*\)",
        r"\bm=([a-zA-Z0-9_$]{2,})\(decodeURIComponent\(h\.s\)\)",
        r#"(?m)(?:^|[;,\s])(?:var\s+)?([a-zA-Z0-9_$]+)\s*=\s*function\(\s*[a-zA-Z0-9_$]+\s*\)\s*\{\s*[a-zA-Z0-9_$]+\s*=\s*[a-zA-Z0-9_$]+\.split\(\s*""\s*\)\s*;"#,
    ];

    let mut fn_name = None;
    for pat in patterns {
        if let Ok(re) = Regex::new(pat)
            && let Some(caps) = re.captures(player_js)
        {
            fn_name = Some(caps[1].to_owned());
            break;
        }
    }
    let fn_name = fn_name?;
    let fn_decl = extract_function_decl(player_js, &fn_name)?;

    let mut program = String::new();
    let mut seen_helpers = HashSet::new();
    if let Ok(call_re) = Regex::new(r"\b([a-zA-Z_$][a-zA-Z0-9_$]*)\.[a-zA-Z_$][a-zA-Z0-9_$]*\(") {
        for caps in call_re.captures_iter(&fn_decl) {
            let helper = &caps[1];
            if helper == fn_name
                || matches!(
                    helper,
                    "a" | "Math" | "String" | "Array" | "Object" | "Number" | "JSON" | "RegExp"
                )
            {
                continue;
            }
            if seen_helpers.insert(helper.to_owned())
                && let Some(obj_decl) = extract_object_decl(player_js, helper)
            {
                program.push_str(&obj_decl);
                program.push('\n');
            }
        }
    }

    program.push_str(&fn_decl);
    Some((fn_name, program))
}

fn extract_n_program(player_js: &str) -> Option<(String, String)> {
    let mut fn_name = None;
    if let Ok(re) =
        Regex::new(r#"\.get\("n"\)\)\s*&&\s*\(\s*b\s*=\s*([a-zA-Z0-9_$]+)(?:\[(\d+)\])?\(b\)"#)
        && let Some(caps) = re.captures(player_js)
    {
        let raw_name = &caps[1];
        if let Some(idx_m) = caps.get(2) {
            let idx: usize = idx_m.as_str().parse().ok()?;
            let arr_pat = format!(
                r"(?s)(?:var\s+)?{}\s*=\s*\[([^\]]+)\]",
                regex::escape(raw_name)
            );
            if let Ok(arr_re) = Regex::new(&arr_pat)
                && let Some(arr_caps) = arr_re.captures(player_js)
            {
                let item = arr_caps[1].split(',').nth(idx)?.trim();
                fn_name = Some(item.to_owned());
            }
        } else {
            fn_name = Some(raw_name.to_owned());
        }
    }

    if fn_name.is_none()
        && let Ok(re) = Regex::new(
            r#"(?m)(?:^|[;,\s])(?:var\s+)?([a-zA-Z0-9_$]+)\s*=\s*function\(\s*[a-zA-Z0-9_$]+\s*\)\s*\{\s*var\s+[a-zA-Z0-9_$]+\s*=\s*[a-zA-Z0-9_$]+\.split\(\s*""\s*\)"#,
        )
        && let Some(caps) = re.captures(player_js)
    {
        fn_name = Some(caps[1].to_owned());
    }

    let fn_name = fn_name?;
    let fn_decl = extract_function_decl(player_js, &fn_name)?;
    Some((fn_name, fn_decl))
}

fn extract_function_decl(src: &str, name: &str) -> Option<String> {
    let escaped = regex::escape(name);
    let assign_pat = format!(
        r"(?:^|[;,\s])(?:var\s+|let\s+|const\s+)?{escaped}\s*=\s*function\s*\([^)]*\)\s*\{{"
    );
    if let Ok(re) = Regex::new(&assign_pat)
        && let Some(m) = re.find(src)
        && let Some(rel_brace) = m.as_str().rfind('{')
        && let Some(block) = extract_js_block(src, m.start() + rel_brace)
    {
        let prefix_params = &m.as_str()[..rel_brace + 1];
        let fn_start = prefix_params.find("function").unwrap_or(0);
        let sig_and_open = &prefix_params[fn_start..];
        return Some(format!(
            "var {name} = {}{};",
            sig_and_open.trim_end_matches('{'),
            block
        ));
    }

    let decl_pat = format!(r"(?:^|[;\s])function\s+{escaped}\s*\([^)]*\)\s*\{{");
    if let Ok(re) = Regex::new(&decl_pat)
        && let Some(m) = re.find(src)
        && let Some(rel_brace) = m.as_str().rfind('{')
        && let Some(block) = extract_js_block(src, m.start() + rel_brace)
    {
        let fn_header = &m.as_str()[..rel_brace];
        let fn_start = fn_header.find("function").unwrap_or(0);
        return Some(format!("{}{}", &fn_header[fn_start..], block));
    }
    None
}

fn extract_object_decl(src: &str, name: &str) -> Option<String> {
    let escaped = regex::escape(name);
    let pat = format!(r"(?:^|[;\s])(?:var\s+|let\s+|const\s+)?{escaped}\s*=\s*\{{");
    let re = Regex::new(&pat).ok()?;
    let m = re.find(src)?;
    let rel_brace = m.as_str().rfind('{')?;
    let block = extract_js_block(src, m.start() + rel_brace)?;
    Some(format!("var {name} = {block};"))
}

fn extract_js_block(src: &str, open_brace_idx: usize) -> Option<&str> {
    let bytes = src.as_bytes();
    if bytes.get(open_brace_idx).copied() != Some(b'{') {
        return None;
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum State {
        Normal,
        SingleQuote,
        DoubleQuote,
        Template,
        LineComment,
        BlockComment,
    }

    let mut depth = 0usize;
    let mut state = State::Normal;
    let mut i = open_brace_idx;
    while i < bytes.len() {
        let b = bytes[i];
        match state {
            State::Normal => match b {
                b'\'' => state = State::SingleQuote,
                b'"' => state = State::DoubleQuote,
                b'`' => state = State::Template,
                b'/' if bytes.get(i + 1) == Some(&b'/') => {
                    state = State::LineComment;
                    i += 1;
                }
                b'/' if bytes.get(i + 1) == Some(&b'*') => {
                    state = State::BlockComment;
                    i += 1;
                }
                b'{' => depth += 1,
                b'}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(&src[open_brace_idx..=i]);
                    }
                }
                _ => {}
            },
            State::SingleQuote => {
                if b == b'\\' {
                    i += 1;
                } else if b == b'\'' {
                    state = State::Normal;
                }
            }
            State::DoubleQuote => {
                if b == b'\\' {
                    i += 1;
                } else if b == b'"' {
                    state = State::Normal;
                }
            }
            State::Template => {
                if b == b'\\' {
                    i += 1;
                } else if b == b'`' {
                    state = State::Normal;
                }
            }
            State::LineComment => {
                if b == b'\n' {
                    state = State::Normal;
                }
            }
            State::BlockComment => {
                if b == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    state = State::Normal;
                    i += 1;
                }
            }
        }
        i += 1;
    }
    None
}
