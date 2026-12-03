use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ssh_config_file::crud::{BACKUP_SUFFIX, MAX_BACKUPS, ORIGINAL_BACKUP_NAME};

pub fn create_backup(config_path: &Path) -> Result<(), String> {
    if !config_path.exists() {
        return Ok(());
    }
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let backup_path = PathBuf::from(format!(
        "{}-{}-{}",
        config_path.display(),
        timestamp,
        BACKUP_SUFFIX
    ));

    copy_file(config_path, &backup_path)
        .map_err(|e| format!("failed to copy config to backup: {e}"))?;

    let config_dir = config_path
        .parent()
        .ok_or_else(|| "invalid config path".to_string())?;
    let mut backup_files = find_backup_files(config_dir)?;
    if backup_files.len() <= MAX_BACKUPS {
        return Ok(());
    }

    backup_files.sort_by_key(|a| std::cmp::Reverse(a.1));
    for (path, _) in backup_files.into_iter().skip(MAX_BACKUPS) {
        let _ = fs::remove_file(path);
    }
    Ok(())
}

pub fn create_original_backup_if_needed(config_path: &Path) -> Result<(), String> {
    if !config_path.exists() {
        return Ok(());
    }
    let config_dir = config_path
        .parent()
        .ok_or_else(|| "invalid config path".to_string())?;
    let original_backup_path = config_dir.join(ORIGINAL_BACKUP_NAME);
    if original_backup_path.exists() {
        return Ok(());
    }
    copy_file(config_path, &original_backup_path)
        .map_err(|e| format!("failed to create original backup: {e}"))?;
    Ok(())
}

fn copy_file(src: &Path, dst: &Path) -> io::Result<()> {
    let mut src_file = File::open(src)?;
    let src_meta = fs::metadata(src)?;
    let mut dst_file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(dst)?;
    io::copy(&mut src_file, &mut dst_file)?;
    dst_file.sync_all()?;
    fs::set_permissions(dst, src_meta.permissions())?;
    Ok(())
}

fn find_backup_files(dir: &Path) -> Result<Vec<(PathBuf, SystemTime)>, String> {
    let entries = fs::read_dir(dir).map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(BACKUP_SUFFIX)
            && let Ok(meta) = entry.metadata()
        {
            let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
            files.push((entry.path(), mtime));
        }
    }
    Ok(files)
}
