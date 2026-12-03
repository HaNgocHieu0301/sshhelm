//! Command dispatch: the root command starts the TUI.

use std::process::ExitCode;

use clap::ArgMatches;

mod ui;

pub fn dispatch(command: &str, matches: &ArgMatches) -> Option<ExitCode> {
    match command {
        crate::cli::ROOT => Some(ui::run(command, matches)),
        _ => None,
    }
}
