use std::ffi::OsString;

use clap::{Arg, ArgAction, Command, value_parser};

/// The command `units::dispatch` gets when argv names no subcommand.
pub const ROOT: &str = "yt-dlp-pro";

fn rest() -> Arg {
    Arg::new("args")
        .num_args(0..)
        .trailing_var_arg(true)
        .allow_hyphen_values(true)
        .value_parser(value_parser!(OsString))
}

/// Routes argv to a command. Anything this parser rejects runs the original, so it never
/// has to match every way the original accepts its arguments.
pub fn command() -> Command {
    Command::new(ROOT)
        .disable_help_flag(true)
        .disable_version_flag(true)
        .arg(
            Arg::new("ap-list-mso")
                .long("ap-list-mso")
                .action(ArgAction::Count),
        )
        .arg(
            Arg::new("compat-options")
                .long("compat-options")
                .action(ArgAction::Count),
        )
        .arg(
            Arg::new("config-locations")
                .long("config-locations")
                .action(ArgAction::Count),
        )
        .arg(
            Arg::new("extractor-descriptions")
                .long("extractor-descriptions")
                .action(ArgAction::Count),
        )
        .arg(Arg::new("help").long("help").action(ArgAction::Count))
        .arg(
            Arg::new("list-extractors")
                .long("list-extractors")
                .action(ArgAction::Count),
        )
        .arg(
            Arg::new("no-config")
                .long("no-config")
                .action(ArgAction::Count),
        )
        .arg(Arg::new("version").long("version").action(ArgAction::Count))
        .arg(rest())
}
