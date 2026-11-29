//! Native Rust CLI dispatch.

use std::ffi::OsString;
use std::process::ExitCode;

use crate::engine::{self, EngineOutcome};
use crate::optparse::{CliOutcome, run_cli};

/// Dispatches CLI arguments to native Rust handlers.
pub fn dispatch_cli(argv: &[OsString]) -> ExitCode {
    let mut raw_args = Vec::with_capacity(argv.len().saturating_sub(1));
    for arg in &argv[1..] {
        match arg.to_str() {
            Some(s) => raw_args.push(s.to_string()),
            None => {
                eprintln!("ERROR: CLI arguments must be valid UTF-8");
                return ExitCode::from(2);
            }
        }
    }

    match run_cli(&raw_args) {
        CliOutcome::Exit(code) => ExitCode::from(code),
        CliOutcome::Fallback => {
            eprintln!("ERROR: Unsupported CLI option combination in native mode");
            ExitCode::from(2)
        }
        CliOutcome::RunEngine(opts) => match engine::run(*opts) {
            EngineOutcome::Exit(code) => ExitCode::from(code),
        },
    }
}

#[cfg(test)]
mod tests {
    use crate::mso_data::MSO_INFO;
    use crate::options_data::VERSION;
    use crate::optparse::{
        CliOutcome, format_extractor_descriptions, format_help, format_list_extractors,
        render_table, run_cli, shlex_split,
    };

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| (*x).to_string()).collect()
    }

    #[test]
    fn version_and_no_config() {
        assert_eq!(run_cli(&s(&["--version"])), CliOutcome::Exit(0));
        assert_eq!(
            run_cli(&s(&["--no-config", "--version"])),
            CliOutcome::Exit(0)
        );
        assert_eq!(
            run_cli(&s(&[
                "--no-config",
                "--compat-options",
                "youtube-dl",
                "--version"
            ])),
            CliOutcome::Exit(0)
        );
        assert_eq!(VERSION, "2026.11.23");
    }

    #[test]
    fn invalid_flags_and_compat_options() {
        assert_eq!(run_cli(&s(&["--no-such-flag"])), CliOutcome::Exit(2));
        assert_eq!(
            run_cli(&s(&["--no-config", "--compat-options", "help"])),
            CliOutcome::Exit(2)
        );
    }

    #[test]
    fn missing_url_cases() {
        assert_eq!(run_cli(&s(&[])), CliOutcome::Exit(2));
        assert_eq!(run_cli(&s(&["--no-config"])), CliOutcome::Exit(2));
        assert_eq!(run_cli(&s(&["-f", "bv+ba/b"])), CliOutcome::Exit(2));
        assert_eq!(
            run_cli(&s(&[
                "--replace-in-metadata",
                "title,uploader",
                "[ _]",
                "-"
            ])),
            CliOutcome::Exit(2)
        );
    }

    #[test]
    fn offline_url_errors_and_extractors() {
        assert_eq!(
            run_cli(&s(&["--no-config", "--simulate", "not_a_url"])),
            CliOutcome::Exit(1)
        );
        assert_eq!(
            run_cli(&s(&[
                "--no-config",
                "--simulate",
                "unsupportedscheme://example/video"
            ])),
            CliOutcome::Exit(1)
        );
        assert_eq!(
            run_cli(&s(&["--no-config", "--list-extractors"])),
            CliOutcome::Exit(0)
        );
        assert_eq!(
            run_cli(&s(&["--no-config", "--extractor-descriptions"])),
            CliOutcome::Exit(0)
        );
    }

    #[test]
    fn fallback_cases() {
        assert!(matches!(
            run_cli(&s(&[
                "--no-config",
                "--simulate",
                "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
            ])),
            CliOutcome::RunEngine(_)
        ));
        assert_eq!(
            crate::engine::run(crate::optparse::EngineOptions {
                urls: s(&["badscheme:cats"]),
                ..Default::default()
            }),
            crate::engine::EngineOutcome::Exit(1)
        );
        assert_eq!(
            crate::engine::run(crate::optparse::EngineOptions {
                urls: s(&["example.com/video"]),
                ..Default::default()
            }),
            crate::engine::EngineOutcome::Exit(1)
        );
        assert!(matches!(
            run_cli(&s(&[
                "--no-config",
                "--ies",
                "-generic",
                "https://example.com/v.mp4"
            ])),
            CliOutcome::RunEngine(_)
        ));
        assert_eq!(
            run_cli(&s(&[
                "--no-config",
                "--list-extractors",
                "https://example.com"
            ])),
            CliOutcome::Exit(0)
        );
    }

    #[test]
    fn list_extractors_excludes_adult_and_matches_non_adult() {
        let rendered = format_list_extractors(None);
        let lines: Vec<&str> = rendered.lines().collect();
        assert_eq!(lines.len(), 1666);
        assert!(lines.contains(&"youtube"));
        assert!(lines.contains(&"generic"));
        assert!(!lines.iter().any(|l| l.eq_ignore_ascii_case("pornhub")));
        assert!(!lines.iter().any(|l| l.eq_ignore_ascii_case("xvideos")));
    }

    #[test]
    fn extractor_descriptions_excludes_adult() {
        let rendered = format_extractor_descriptions(None);
        let lines: Vec<&str> = rendered.lines().collect();
        assert_eq!(lines.len(), 1518);
        assert!(!rendered.to_ascii_lowercase().contains("pornhub"));
        assert!(!rendered.to_ascii_lowercase().contains("xvideos"));
    }

    #[test]
    fn ap_list_mso_matches_recorded() {
        assert_eq!(
            run_cli(&s(&["--no-config", "--ap-list-mso"])),
            CliOutcome::Exit(0)
        );
        let rendered = format!(
            "Supported TV Providers:\n{}\n",
            render_table(&["mso", "mso name"], MSO_INFO)
        );
        let expected = include_str!("../../app-cases/ap-list-mso.stdout").replace("\r\n", "\n");
        assert_eq!(rendered, expected);
    }

    #[test]
    fn help_matches_recorded() {
        let rendered = format_help();
        let expected = include_str!("../../app-cases/help.stdout").replace("\r\n", "\n");
        assert_eq!(rendered, expected);
    }

    #[test]
    fn shlex_handles_comments_and_quotes() {
        let parsed = shlex_split("# comment\n--version 'hello world' \"a\\\"b\"\n").unwrap();
        assert_eq!(parsed, vec!["--version", "hello world", "a\"b"]);
    }

    #[test]
    fn extractor_args_and_js_runtimes_parse_cleanly() {
        let outcome = run_cli(&s(&[
            "--no-config",
            "--extractor-args",
            "youtube:po_token=web.gvs+TEST_POT,web.player+TEST_P2;player_client=web,tv",
            "--extractor-args",
            "youtubepot-bgutilhttp:base_url=http://127.0.0.1:4416",
            "--js-runtimes",
            "deno:/usr/local/bin/deno",
            "--remote-components",
            "ejs:github",
            "--simulate",
            "https://www.youtube.com/watch?v=jNQXAC9IVRw",
        ]));
        let CliOutcome::RunEngine(opts) = outcome else {
            panic!("expected RunEngine, got {outcome:?}");
        };
        let yt_args = opts.extractor_args.get("youtube").unwrap();
        assert_eq!(
            yt_args.get("po_token").unwrap(),
            &vec![
                "web.gvs+TEST_POT".to_string(),
                "web.player+TEST_P2".to_string()
            ]
        );
        assert_eq!(
            yt_args.get("player_client").unwrap(),
            &vec!["web".to_string(), "tv".to_string()]
        );
        assert_eq!(
            opts.extractor_args
                .get("youtubepot-bgutilhttp")
                .unwrap()
                .get("base_url")
                .unwrap(),
            &vec!["http://127.0.0.1:4416".to_string()]
        );
        assert_eq!(opts.js_runtimes, vec!["deno:/usr/local/bin/deno"]);
        assert_eq!(opts.remote_components, vec!["ejs:github"]);

        let cleared = run_cli(&s(&[
            "--no-config",
            "--js-runtimes",
            "deno",
            "--no-js-runtimes",
            "--simulate",
            "https://www.youtube.com/watch?v=jNQXAC9IVRw",
        ]));
        let CliOutcome::RunEngine(cleared_opts) = cleared else {
            panic!("expected RunEngine");
        };
        assert!(cleared_opts.js_runtimes.is_empty());
    }
}
