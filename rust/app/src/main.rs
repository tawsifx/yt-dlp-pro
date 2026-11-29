mod cli;
mod cli_handler;
mod cli_ops;
mod engine;
mod extractors_data;
mod mso_data;
mod options_data;
mod optparse;
mod paradl_worker;
mod units;
mod youtube_pot;

use std::ffi::OsString;
use std::process::ExitCode;

fn main() -> ExitCode {
    let argv: Vec<OsString> = std::env::args_os().collect();
    if argv.get(1).and_then(|s| s.to_str()) == Some("--paradl-worker") {
        return paradl_worker::run();
    }
    if let Ok(matches) = cli::command().try_get_matches_from(&argv) {
        let (command, sub) = matches.subcommand().unwrap_or((cli::ROOT, &matches));
        if let Some(code) = units::dispatch(command, sub) {
            return code;
        }
    }
    cli_handler::dispatch_cli(&argv)
}
