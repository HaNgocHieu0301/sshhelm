//! Small UI preferences remembered between runs (`ui-state.json` next to the
//! metadata file, e.g. `~/.config/sshhelm/ui-state.json`). Never stored in the
//! ssh config or in `metadata.json`.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::ui::tree::ViewMode;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiState {
    /// Last tree view (`v`).
    #[serde(default)]
    pub view: ViewMode,
}

impl UiState {
    /// Missing or unreadable file gives the defaults.
    pub fn load(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("mkdir '{}': {e}", dir.display()))?;
        }
        let data = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(path, data).map_err(|e| format!("write '{}': {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_defaults() {
        let dir = crate::test_support::unique_temp_dir("ui_state_roundtrip");
        let path = dir.join("sshhelm/ui-state.json");
        assert_eq!(UiState::load(&path).view, ViewMode::Tag);
        UiState {
            view: ViewMode::File,
        }
        .save(&path)
        .unwrap();
        assert_eq!(UiState::load(&path).view, ViewMode::File);
        fs::write(&path, "not json").unwrap();
        assert_eq!(UiState::load(&path).view, ViewMode::Tag);
        let _ = fs::remove_dir_all(&dir);
    }
}
