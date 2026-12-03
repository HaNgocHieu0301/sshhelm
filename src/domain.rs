use std::path::PathBuf;

use chrono::{DateTime, FixedOffset};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    pub alias: String,
    pub aliases: Vec<String>,
    pub host: String,
    pub user: String,
    pub port: i32,
    pub identity_files: Vec<String>,
    pub tags: Vec<String>,
    pub last_seen: Option<DateTime<FixedOffset>>,
    pub pinned_at: Option<DateTime<FixedOffset>>,
    pub ssh_count: i32,

    // Connection and proxy settings
    pub proxy_jump: String,
    pub proxy_command: String,
    pub remote_command: String,
    pub request_tty: String,
    pub session_type: String,
    pub connect_timeout: String,
    pub connection_attempts: String,
    pub bind_address: String,
    pub bind_interface: String,
    pub address_family: String,
    pub exit_on_forward_failure: String,
    pub ip_qos: String,
    // Hostname canonicalization
    pub canonicalize_hostname: String,
    pub canonical_domains: String,
    pub canonicalize_fallback_local: String,
    pub canonicalize_max_dots: String,
    pub canonicalize_permitted_cnames: String,

    // Port forwarding settings
    pub local_forward: Vec<String>,
    pub remote_forward: Vec<String>,
    pub dynamic_forward: Vec<String>,
    pub clear_all_forwardings: String,
    pub gateway_ports: String,

    // Authentication and key management
    pub pubkey_authentication: String,
    pub pubkey_accepted_algorithms: String,
    pub hostbased_accepted_algorithms: String,
    pub identities_only: String,
    pub add_keys_to_agent: String,
    pub identity_agent: String,
    pub password_authentication: String,
    pub kbd_interactive_authentication: String,
    pub number_of_password_prompts: String,
    pub preferred_authentications: String,

    // Agent and X11 forwarding
    pub forward_agent: String,
    pub forward_x11: String,
    pub forward_x11_trusted: String,

    // Connection multiplexing
    pub control_master: String,
    pub control_path: String,
    pub control_persist: String,

    // Connection reliability settings
    pub server_alive_interval: String,
    pub server_alive_count_max: String,
    pub compression: String,
    pub tcp_keep_alive: String,
    pub batch_mode: String,

    // Security and cryptography settings
    pub strict_host_key_checking: String,
    pub check_host_ip: String,
    pub fingerprint_hash: String,
    pub user_known_hosts_file: String,
    pub host_key_algorithms: String,
    pub macs: String,
    pub ciphers: String,
    pub kex_algorithms: String,
    pub verify_host_key_dns: String,
    pub update_host_keys: String,
    pub hash_known_hosts: String,
    pub visual_host_key: String,

    // Command execution
    pub local_command: String,
    pub permit_local_command: String,
    pub escape_char: String,

    // Environment settings
    pub send_env: Vec<String>,
    pub set_env: Vec<String>,

    // Debugging settings
    pub log_level: String,

    /// Where the `Host` block is defined. Filled when loading; never persisted.
    #[serde(skip)]
    pub source: ServerSource,
}

/// A config file reached while loading (main config first, then includes).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfigFileInfo {
    pub path: PathBuf,
    pub read_only: bool,
    /// Why the file could not be used (e.g. permission denied); `None` when loaded.
    pub error: Option<String>,
}

/// File and line that define a host, and whether sshhelm may write that file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerSource {
    pub file: PathBuf,
    /// 1-based line of the `Host` header; 0 when unknown.
    pub line: usize,
    /// True for files reached through `Include` (read-only in the MVP) or an
    /// unwritable main config.
    pub read_only: bool,
}

/// Tag that marks production hosts (case-insensitive).
pub const PROD_TAG: &str = "prod";

/// `true` for the `prod` tag, any case.
pub fn is_prod_tag(tag: &str) -> bool {
    tag.eq_ignore_ascii_case(PROD_TAG)
}

impl Server {
    /// Production host: tagged `prod`. Highlighted red and confirmed before ssh / edit.
    pub fn is_prod(&self) -> bool {
        self.tags.iter().any(|t| is_prod_tag(t))
    }
}

impl ServerSource {
    /// `~/.ssh/config:42` style label (home shortened to `~`).
    pub fn label(&self, home: Option<&std::path::Path>) -> String {
        if self.file.as_os_str().is_empty() {
            return String::new();
        }
        let path = match home.and_then(|h| self.file.strip_prefix(h).ok()) {
            Some(rel) => format!("~/{}", rel.display()),
            None => self.file.display().to_string(),
        };
        if self.line > 0 {
            format!("{path}:{}", self.line)
        } else {
            path
        }
    }
}
