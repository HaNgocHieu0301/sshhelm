use std::path::Path;
use std::time::Duration;

use crate::domain::{ConfigFileInfo, Server};
use crate::key_files::{KeyCandidate, KeyFingerprint, KeyType};

pub type AppResult<T> = Result<T, String>;

pub trait ServerRepository: Send + Sync {
    fn list_servers(&self, query: &str) -> AppResult<Vec<Server>>;
    fn update_server(&self, server: &Server, new_server: &Server) -> AppResult<()>;
    fn add_server(&self, server: &Server) -> AppResult<()>;
    fn delete_server(&self, server: &Server) -> AppResult<()>;
    fn set_pinned(&self, alias: &str, pinned: bool) -> AppResult<()>;
    fn record_ssh(&self, alias: &str) -> AppResult<()>;
    /// Non-fatal problems from the last load (e.g. an unreadable `Include`).
    fn config_warnings(&self) -> Vec<String> {
        Vec::new()
    }
    /// Config files of the last load, main config first.
    fn config_files(&self) -> Vec<ConfigFileInfo> {
        Vec::new()
    }
    /// Spaces before key lines in the main config (2 when it has no hosts).
    fn config_indent(&self) -> usize {
        2
    }
    /// The main config when it is not ssh's default `~/.ssh/config`; ssh then
    /// gets `-F <file>` so it reads the same file as the app.
    fn custom_config_path(&self) -> Option<std::path::PathBuf> {
        None
    }
}

/// How an interactive `ssh` ended: exit code (`None` when killed by a signal)
/// and the last lines it wrote to stderr (they were also shown on the terminal).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SshExit {
    pub code: Option<i32>,
    pub stderr_tail: Vec<String>,
}

pub trait ServerService: Send + Sync {
    fn list_servers(&self, query: &str) -> AppResult<Vec<Server>>;
    fn update_server(&self, server: &Server, new_server: &Server) -> AppResult<()>;
    fn add_server(&self, server: &Server) -> AppResult<()>;
    fn delete_server(&self, server: &Server) -> AppResult<()>;
    fn set_pinned(&self, alias: &str, pinned: bool) -> AppResult<()>;
    /// Interactive `ssh <alias>`. `Err` only when ssh could not be started.
    fn ssh(&self, alias: &str) -> AppResult<SshExit>;
    fn ssh_with_args(&self, alias: &str, extra_args: &[String]) -> AppResult<SshExit>;
    fn start_forward(&self, alias: &str, extra_args: &[String]) -> AppResult<u32>;
    fn stop_forwarding(&self, alias: &str) -> AppResult<()>;
    fn is_forwarding(&self, alias: &str) -> bool;
    /// TCP connect to where ssh would go. Latency covers the connect only;
    /// name lookup and connect each give up after `timeout`.
    fn ping(&self, server: &Server, timeout: Duration) -> (bool, Duration, Option<String>);
    /// Non-fatal problems from the last load (e.g. an unreadable `Include`).
    fn config_warnings(&self) -> Vec<String> {
        Vec::new()
    }
    /// Config files of the last load, main config first.
    fn config_files(&self) -> Vec<ConfigFileInfo> {
        Vec::new()
    }
    /// Spaces before key lines in the main config (2 when it has no hosts).
    fn config_indent(&self) -> usize {
        2
    }
    /// Private-key files in `~/.ssh` (stat only; never reads key bytes).
    fn key_candidates(&self) -> Vec<KeyCandidate> {
        Vec::new()
    }
    /// Type and fingerprint of `<key_path>.pub` via `ssh-keygen -l`; `None`
    /// without a `.pub`. Never opens the private key.
    /// Modification time of the key's `.pub` (cache stamp of its fingerprint).
    fn key_stamp(&self, _key_path: &str) -> Option<std::time::SystemTime> {
        None
    }
    fn key_fingerprint(&self, _key_path: &str) -> Option<KeyFingerprint> {
        None
    }
    /// `ssh-add -l` fingerprints; `None` when no agent is running.
    fn agent_fingerprints(&self) -> Option<Vec<String>> {
        None
    }
    /// Interactive `ssh-add <key>` (it asks for the passphrase itself, on the
    /// terminal). Returns its exit code; `Err` when it could not start.
    fn ssh_add(&self, _key_path: &str) -> AppResult<i32> {
        Err("ssh-add is not available".into())
    }

    /// New key pair at `path`. `overwrite` only after the user confirmed with `y`.
    /// Never logs or returns the passphrase or private-key bytes.
    fn generate_key(
        &self,
        _path: &Path,
        _key_type: KeyType,
        _comment: &str,
        _passphrase: &str,
        _overwrite: bool,
    ) -> AppResult<()> {
        Err("key generation is not available".into())
    }
}
