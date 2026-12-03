use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use chrono::Local;
use serde::{Deserialize, Serialize};

use crate::domain::Server;

fn config_base(home: &Path, xdg_config_home: Option<&std::ffi::OsStr>) -> PathBuf {
    xdg_config_home
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".config"))
}

/// `$XDG_CONFIG_HOME/sshhelm/metadata.json` when that variable is an absolute path,
/// otherwise `~/.config/sshhelm/metadata.json`.
pub fn default_metadata_path(home: &Path, xdg_config_home: Option<&std::ffi::OsStr>) -> PathBuf {
    config_base(home, xdg_config_home)
        .join("sshhelm")
        .join("metadata.json")
}

/// Metadata files of earlier tools, most recent format first: the Rust port
/// under its old name, then lazyssh (Go). The same JSON format is used by all.
pub fn legacy_metadata_paths(
    home: &Path,
    xdg_config_home: Option<&std::ffi::OsStr>,
) -> Vec<PathBuf> {
    vec![
        config_base(home, xdg_config_home)
            .join("lazyssh")
            .join("metadata.json"),
        home.join(".lazyssh").join("metadata.json"),
    ]
}

/// First-run migration: when `new_path` does not exist and `legacy_path` does,
/// **copy** the legacy file (it is left untouched). Returns `true` if copied.
pub fn migrate_legacy_metadata(new_path: &Path, legacy_path: &Path) -> Result<bool, String> {
    if new_path.exists() || !legacy_path.is_file() {
        return Ok(false);
    }
    MetadataManager::new(new_path.to_path_buf()).ensure_directory()?;
    fs::copy(legacy_path, new_path).map_err(|e| {
        format!(
            "copy metadata '{}' -> '{}': {e}",
            legacy_path.display(),
            new_path.display()
        )
    })?;
    #[cfg(unix)]
    {
        let _ = fs::set_permissions(new_path, fs::Permissions::from_mode(0o600));
    }
    Ok(true)
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerMetadata {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub last_seen: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub pinned_at: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ssh_count: i32,
}

fn is_zero(v: &i32) -> bool {
    *v == 0
}

#[derive(Debug, Clone)]
pub struct MetadataManager {
    file_path: PathBuf,
}

impl MetadataManager {
    pub fn new(file_path: PathBuf) -> Self {
        Self { file_path }
    }

    pub fn load_all(&self) -> Result<HashMap<String, ServerMetadata>, String> {
        if !self.file_path.exists() {
            return Ok(HashMap::new());
        }
        let data = fs::read(&self.file_path)
            .map_err(|e| format!("read metadata '{}': {e}", self.file_path.display()))?;
        if data.is_empty() {
            return Ok(HashMap::new());
        }
        serde_json::from_slice(&data)
            .map_err(|e| format!("parse metadata JSON '{}': {e}", self.file_path.display()))
    }

    pub fn save_all(&self, metadata: &HashMap<String, ServerMetadata>) -> Result<(), String> {
        self.ensure_directory()?;
        let data = serde_json::to_string_pretty(metadata)
            .map_err(|e| format!("marshal metadata for '{}': {e}", self.file_path.display()))?;
        fs::write(&self.file_path, data)
            .map_err(|e| format!("write metadata '{}': {e}", self.file_path.display()))?;
        #[cfg(unix)]
        {
            let _ = fs::set_permissions(&self.file_path, fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    pub fn update_server(&self, server: &Server, old_alias: &str) -> Result<(), String> {
        let mut metadata = self.load_all().map_err(|e| format!("load metadata: {e}"))?;

        if old_alias != server.alias
            && let Some(old_meta) = metadata.remove(old_alias)
        {
            metadata.insert(server.alias.clone(), old_meta);
        }

        let mut merged = metadata.get(&server.alias).cloned().unwrap_or_default();
        merged.tags = server.tags.clone();

        if let Some(last_seen) = server.last_seen {
            merged.last_seen = last_seen.to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
        }
        if let Some(pinned_at) = server.pinned_at {
            merged.pinned_at = pinned_at.to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
        }
        if server.ssh_count > 0 {
            merged.ssh_count = server.ssh_count;
        }

        metadata.insert(server.alias.clone(), merged);
        self.save_all(&metadata)
    }

    pub fn delete_server(&self, alias: &str) -> Result<(), String> {
        let mut metadata = self.load_all().map_err(|e| format!("load metadata: {e}"))?;
        metadata.remove(alias);
        self.save_all(&metadata)
    }

    pub fn set_pinned(&self, alias: &str, pinned: bool) -> Result<(), String> {
        let mut metadata = self.load_all().map_err(|e| format!("load metadata: {e}"))?;
        let mut meta = metadata.get(alias).cloned().unwrap_or_default();
        if pinned {
            meta.pinned_at = Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
        } else {
            meta.pinned_at.clear();
        }
        metadata.insert(alias.to_string(), meta);
        self.save_all(&metadata)
    }

    pub fn record_ssh(&self, alias: &str) -> Result<(), String> {
        let mut metadata = self.load_all().map_err(|e| format!("load metadata: {e}"))?;
        let mut meta = metadata.get(alias).cloned().unwrap_or_default();
        meta.last_seen = Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
        meta.ssh_count += 1;
        metadata.insert(alias.to_string(), meta);
        self.save_all(&metadata)
    }

    fn ensure_directory(&self) -> Result<(), String> {
        if let Some(dir) = Path::new(&self.file_path).parent() {
            fs::create_dir_all(dir).map_err(|e| format!("mkdir '{}': {e}", dir.display()))?;
            #[cfg(unix)]
            {
                let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o750));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_home(name: &str) -> PathBuf {
        let dir = crate::test_support::unique_temp_dir(&format!("meta-{name}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn metadata_path_defaults_and_xdg() {
        let home = Path::new("/home/u");
        assert_eq!(
            default_metadata_path(home, None),
            PathBuf::from("/home/u/.config/sshhelm/metadata.json")
        );
        assert_eq!(
            default_metadata_path(home, Some(std::ffi::OsStr::new("/xdg"))),
            PathBuf::from("/xdg/sshhelm/metadata.json")
        );
        // Relative XDG values are invalid per the spec and ignored.
        assert_eq!(
            default_metadata_path(home, Some(std::ffi::OsStr::new("rel"))),
            PathBuf::from("/home/u/.config/sshhelm/metadata.json")
        );
        assert_eq!(
            legacy_metadata_paths(home, None),
            [
                PathBuf::from("/home/u/.config/lazyssh/metadata.json"),
                PathBuf::from("/home/u/.lazyssh/metadata.json"),
            ]
        );
    }

    #[test]
    fn migration_copies_once_and_keeps_legacy() {
        let home = temp_home("migrate");
        let legacy = legacy_metadata_paths(&home, None)[1].clone();
        let new = default_metadata_path(&home, None);
        fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        let body = r#"{"web":{"tags":["prod"],"ssh_count":3}}"#;
        fs::write(&legacy, body).unwrap();

        assert!(migrate_legacy_metadata(&new, &legacy).unwrap());
        assert_eq!(fs::read_to_string(&new).unwrap(), body);
        assert_eq!(fs::read_to_string(&legacy).unwrap(), body, "legacy kept");
        let loaded = MetadataManager::new(new.clone()).load_all().unwrap();
        assert_eq!(loaded["web"].tags, vec!["prod"]);
        assert_eq!(loaded["web"].ssh_count, 3);

        // Second run: new file exists, nothing is copied or overwritten.
        fs::write(&new, "{}").unwrap();
        assert!(!migrate_legacy_metadata(&new, &legacy).unwrap());
        assert_eq!(fs::read_to_string(&new).unwrap(), "{}");
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn migration_without_legacy_does_nothing() {
        let home = temp_home("nolegacy");
        let new = default_metadata_path(&home, None);
        for legacy in legacy_metadata_paths(&home, None) {
            assert!(!migrate_legacy_metadata(&new, &legacy).unwrap());
        }
        assert!(!new.exists());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn rename_moves_metadata_to_new_alias() {
        let home = temp_home("rename");
        let mm = MetadataManager::new(home.join("m.json"));
        let srv = Server {
            alias: "old".into(),
            tags: vec!["db".into()],
            ..Default::default()
        };
        mm.update_server(&srv, "old").unwrap();
        mm.set_pinned("old", true).unwrap();
        mm.record_ssh("old").unwrap();
        let renamed = Server {
            alias: "new".into(),
            ..srv
        };
        mm.update_server(&renamed, "old").unwrap();
        let all = mm.load_all().unwrap();
        assert!(!all.contains_key("old"));
        let m = &all["new"];
        assert_eq!(m.tags, vec!["db"]);
        assert!(!m.pinned_at.is_empty());
        assert_eq!(m.ssh_count, 1);
        let _ = fs::remove_dir_all(&home);
    }
}
