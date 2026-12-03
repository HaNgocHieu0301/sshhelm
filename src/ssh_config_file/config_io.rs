use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use chrono::Local;

use crate::ssh_config_file::ast::Config;
use crate::ssh_config_file::backup::{create_backup, create_original_backup_if_needed};
use crate::ssh_config_file::crud::{SSH_CONFIG_PERMS, TEMP_SUFFIX};

pub fn load_config(config_path: &Path) -> Result<Config, String> {
    match fs::read_to_string(config_path) {
        Ok(content) => {
            Config::decode(&content).map_err(|e| format!("failed to decode config: {e}"))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(format!("failed to open config file: {e}")),
    }
}

pub fn save_config(config_path: &Path, cfg: &Config) -> Result<(), String> {
    let config_dir = config_path
        .parent()
        .ok_or_else(|| "invalid config path".to_string())?;
    fs::create_dir_all(config_dir).map_err(|e| format!("failed to create config dir: {e}"))?;

    let temp_file = create_temp_file(config_dir)?;

    let write_res = (|| -> Result<(), String> {
        write_config_to_file(&temp_file, cfg)?;
        create_original_backup_if_needed(config_path)?;
        create_backup(config_path)?;
        fs::rename(&temp_file, config_path)
            .map_err(|e| format!("failed to atomically replace config file: {e}"))?;
        Ok(())
    })();

    if write_res.is_err() {
        let _ = fs::remove_file(&temp_file);
    }
    write_res
}

fn write_config_to_file(file_path: &Path, cfg: &Config) -> Result<(), String> {
    let mut opts = OpenOptions::new();
    opts.write(true).truncate(true).create(true);
    let mut file = opts
        .open(file_path)
        .map_err(|e| format!("failed to open file for writing: {e}"))?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(file_path, fs::Permissions::from_mode(SSH_CONFIG_PERMS));
    }
    let content = cfg.to_string();
    file.write_all(content.as_bytes())
        .map_err(|e| format!("failed to write config content: {e}"))?;
    file.sync_all()
        .map_err(|e| format!("failed to sync file to disk: {e}"))?;
    Ok(())
}

fn create_temp_file(dir: &Path) -> Result<PathBuf, String> {
    let timestamp = Local::now().format("%Y%m%d%H%M%S");
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let temp_name = format!("config{timestamp}{nanos}{TEMP_SUFFIX}");
    let temp_path = dir.join(temp_name);
    let _f =
        File::create(&temp_path).map_err(|e| format!("failed to create temporary file: {e}"))?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(&temp_path, fs::Permissions::from_mode(SSH_CONFIG_PERMS));
    }
    Ok(temp_path)
}
