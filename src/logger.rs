use std::fs::{self, OpenOptions};
use std::io;
use std::path::PathBuf;
use std::sync::OnceLock;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use tracing_subscriber::EnvFilter;

static LOGGER_INIT: OnceLock<Result<(), String>> = OnceLock::new();

/// `$XDG_STATE_HOME/sshhelm` when that variable is an absolute path, else `~/.local/state/sshhelm`.
pub fn log_dir(home: &std::path::Path, xdg_state_home: Option<&std::ffi::OsStr>) -> PathBuf {
    xdg_state_home
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".local/state"))
        .join("sshhelm")
}

pub fn init_logger() -> io::Result<PathBuf> {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "HOME not set"))?;
    let log_dir = log_dir(&home, std::env::var_os("XDG_STATE_HOME").as_deref());
    fs::create_dir_all(&log_dir)?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(&log_dir, fs::Permissions::from_mode(0o750));
    }
    let log_path = log_dir.join("sshhelm.log");

    let _ = LOGGER_INIT.get_or_init(|| {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .map_err(|e| e.to_string())?;
        let subscriber = tracing_subscriber::fmt()
            .json()
            .with_env_filter(EnvFilter::new("debug"))
            .with_writer(std::sync::Mutex::new(file))
            .with_ansi(false)
            .finish();
        let _ = tracing::subscriber::set_global_default(subscriber);
        Ok(())
    });

    Ok(log_path)
}
