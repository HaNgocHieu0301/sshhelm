use std::ffi::OsString;
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use clap::ArgMatches;

use sshhelm::logger::init_logger;
use sshhelm::services::ServerServiceImpl;
use sshhelm::ssh_config_file::SshConfigRepository;
use sshhelm::ssh_config_file::metadata_manager::{
    default_metadata_path, legacy_metadata_paths, migrate_legacy_metadata,
};
use sshhelm::ui::tui::Tui;

const HELP: &str = "\
sshhelm: browse, edit and connect to the hosts in ~/.ssh/config

Usage:
  sshhelm [flags]

Flags:
  -h, --help      print this help
  -v, --version   print the version

Press ? inside the app for every key.";

fn version() -> String {
    option_env!("SSHHELM_VERSION")
        .unwrap_or(concat!("v", env!("CARGO_PKG_VERSION")))
        .to_string()
}

pub fn run(_command: &str, matches: &ArgMatches) -> ExitCode {
    let help_count = matches.get_count("help") + matches.get_count("short-h");
    if help_count > 0 {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }

    let args: Vec<String> = matches
        .get_many::<OsString>("args")
        .into_iter()
        .flatten()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();

    for arg in &args {
        if arg == "--help" || arg == "-h" {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        if arg == "--version" || arg == "-v" {
            let commit = option_env!("SSHHELM_COMMIT").unwrap_or("unknown");
            println!("sshhelm {} ({commit})", version());
            return ExitCode::SUCCESS;
        }
        if arg.starts_with('-') && arg != "-" {
            let msg = if arg.starts_with("--") {
                format!("unknown flag: {arg}")
            } else {
                let short = arg.chars().nth(1).unwrap_or('?');
                format!("unknown shorthand flag: '{short}' in {arg}")
            };
            eprintln!("Error: {msg}");
            eprintln!("Run 'sshhelm --help' for usage.");
            return ExitCode::from(1);
        }
        if arg != "-" {
            eprintln!("Error: unknown command \"{arg}\" for \"sshhelm\"");
            eprintln!("Run 'sshhelm --help' for usage.");
            return ExitCode::from(1);
        }
    }

    if let Err(e) = init_logger() {
        println!("{e}");
        return ExitCode::from(1);
    }

    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        eprintln!("Error: failed to get user home directory");
        return ExitCode::from(1);
    };

    let ssh_config_file = home.join(".ssh").join("config");
    let metadata_file =
        default_metadata_path(&home, std::env::var_os("XDG_CONFIG_HOME").as_deref());

    // Only migrate when the TUI can actually start (keeps non-interactive runs side-effect free).
    let interactive = io::stdout().is_terminal() && io::stdin().is_terminal();
    let mut notice = None;
    if interactive {
        let xdg = std::env::var_os("XDG_CONFIG_HOME");
        let legacy = legacy_metadata_paths(&home, xdg.as_deref())
            .into_iter()
            .find(|p| p.is_file())
            .unwrap_or_default();
        match migrate_legacy_metadata(&metadata_file, &legacy) {
            Ok(true) => {
                notice = Some(format!(
                    "Copied metadata from {} to {} (old file kept)",
                    tilde(&legacy, &home),
                    tilde(&metadata_file, &home)
                ))
            }
            Ok(false) => {}
            Err(e) => notice = Some(format!("Metadata migration failed: {e}")),
        }
    }

    let ui_state_file = metadata_file
        .parent()
        .map(|d| d.join("ui-state.json"))
        .unwrap_or_else(|| home.join(".config/sshhelm/ui-state.json"));
    let repo = Arc::new(SshConfigRepository::with_home(
        ssh_config_file,
        metadata_file,
        Some(home.clone()),
    ));
    let service = Arc::new(ServerServiceImpl::new(repo));
    let version = version();
    let commit = option_env!("SSHHELM_COMMIT")
        .unwrap_or("unknown")
        .to_string();

    let mut tui = Tui::new(service, version, commit);
    tui.set_ui_state_path(ui_state_file);
    if let Some(msg) = notice {
        tui.notify(msg);
    }
    if let Err(e) = tui.run() {
        eprintln!("Error: {e}");
        return ExitCode::from(1);
    }

    ExitCode::SUCCESS
}

/// `/Users/x/.config/...` -> `~/.config/...` for messages.
fn tilde(p: &Path, home: &Path) -> String {
    match p.strip_prefix(home) {
        Ok(rel) => format!("~/{}", rel.display()),
        Err(_) => p.display().to_string(),
    }
}
