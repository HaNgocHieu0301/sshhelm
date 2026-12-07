//! Quick Add / edit form (`a`, `e`).
//!
//! Basic fields first (Alias, Host, User, Port, Key, Tags), each on its own
//! line; the rest of the SSH options sit in a folded "Advanced" block
//! (`Ctrl+A`). Fields are validated as you type, and a live preview shows the
//! exact `Host` block that will be written to `~/.ssh/config`. Tags go to the
//! metadata file only, so they never appear in the preview.

use std::collections::{HashMap, HashSet};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use crate::domain::Server;
use crate::key_files::{
    KeyCandidate, KeyType, expand_key_path, home_dir, pub_path_for, resolve_identity_token,
};
use crate::ssh_config_file::crud::{DEFAULT_INDENT, create_host_from_server_indented};
use crate::ui::field_help::get_field_help;
use crate::ui::tui::theme::{self, ACCENT, DIM, ERR, WARN};
use crate::ui::validation::{FieldValidator, get_field_validators};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerFormMode {
    Add,
    Edit,
}

pub enum FormAction {
    None,
    Save(Box<Server>, Box<Option<Server>>),
    Cancel,
    /// Generate the key of the generate-key mini form. The passphrase is not shown.
    Generate {
        path: String,
        key_type: KeyType,
        comment: String,
        passphrase: String,
        overwrite: bool,
    },
    /// Copy the `.pub` of this private key (never the private key).
    CopyPubkey(String),
}

/// Action returned by [`KeyGen::handle_key`].
pub enum KeyGenAction {
    None,
    Cancel,
    Generate {
        path: String,
        key_type: KeyType,
        comment: String,
        passphrase: String,
        overwrite: bool,
    },
}

/// Mini form opened from `+ Generate new key` or `g` on the Keys screen.
#[derive(Debug, Clone)]
pub struct KeyGen {
    pub file: String,
    pub key_type: KeyType,
    pub comment: String,
    pub passphrase: String,
    /// 0 = File, 1 = Type, 2 = Comment, 3 = Passphrase.
    pub focus: usize,
    pub error: Option<String>,
    /// Waiting for `y` before replacing an existing file.
    pub confirm_overwrite: bool,
    cursor: usize,
}

impl KeyGen {
    fn new(alias: &str) -> Self {
        let stem: String = alias
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let stem = if stem.is_empty() {
            "id".to_string()
        } else {
            stem
        };
        let file = format!("~/.ssh/{stem}_ed25519");
        let cursor = file.chars().count();
        Self {
            file,
            key_type: KeyType::default(),
            comment: String::new(),
            passphrase: String::new(),
            focus: 0,
            error: None,
            confirm_overwrite: false,
            cursor,
        }
    }

    /// Suggests the first unused `~/.ssh/new_ed25519[_N]` path.
    pub fn suggest_free(home: Option<&std::path::Path>) -> Self {
        let taken = |f: &str| {
            let p = expand_key_path(f, home);
            p.exists() || pub_path_for(&p).exists()
        };
        let mut file = "~/.ssh/new_ed25519".to_string();
        let mut n = 2;
        while taken(&file) {
            file = format!("~/.ssh/new_ed25519_{n}");
            n += 1;
        }
        let cursor = file.chars().count();
        Self {
            file,
            key_type: KeyType::default(),
            comment: String::new(),
            passphrase: String::new(),
            focus: 0,
            error: None,
            confirm_overwrite: false,
            cursor,
        }
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    fn field_value(&self) -> &str {
        match self.focus {
            0 => &self.file,
            2 => &self.comment,
            3 => &self.passphrase,
            _ => "",
        }
    }

    fn field_value_mut(&mut self) -> &mut String {
        match self.focus {
            0 => &mut self.file,
            2 => &mut self.comment,
            _ => &mut self.passphrase,
        }
    }

    fn field_len(&self) -> usize {
        self.field_value().chars().count()
    }

    fn shift_focus(&mut self, delta: usize) {
        self.focus = (self.focus + delta) % 4;
        self.cursor = self.field_len();
        self.error = None;
    }

    fn set_key_type(&mut self, next: KeyType) {
        let old_suffix = self.key_type.suffix();
        let new_suffix = next.suffix();
        if old_suffix != new_suffix {
            if let Some(stem) = self.file.strip_suffix(&format!("_{old_suffix}")) {
                self.file = format!("{stem}_{new_suffix}");
            } else if let Some(pos) = self.file.rfind(&format!("_{old_suffix}_")) {
                let tail = &self.file[pos + 1 + old_suffix.len() + 1..];
                if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) {
                    let prefix = &self.file[..pos];
                    self.file = format!("{prefix}_{new_suffix}_{tail}");
                }
            }
        }
        self.key_type = next;
        self.error = None;
    }

    fn handle_overwrite_confirm(
        &mut self,
        key: KeyEvent,
        home: Option<&std::path::Path>,
    ) -> KeyGenAction {
        match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') => self.submit(true, home),
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                self.confirm_overwrite = false;
                self.error = None;
                KeyGenAction::None
            }
            _ => KeyGenAction::None,
        }
    }

    fn submit(&mut self, overwrite: bool, home: Option<&std::path::Path>) -> KeyGenAction {
        let file = self.file.trim().to_string();
        if file.is_empty() {
            self.error = Some("file name is required".to_string());
            self.focus = 0;
            self.confirm_overwrite = false;
            self.cursor = 0;
            return KeyGenAction::None;
        }
        let path = expand_key_path(&file, home);
        if !overwrite && (path.exists() || pub_path_for(&path).exists()) {
            self.confirm_overwrite = true;
            self.error = Some(format!("{file} exists · overwrite?"));
            return KeyGenAction::None;
        }
        KeyGenAction::Generate {
            path: file,
            key_type: self.key_type,
            comment: self.comment.clone(),
            passphrase: self.passphrase.clone(),
            overwrite,
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent, home: Option<&std::path::Path>) -> KeyGenAction {
        if self.confirm_overwrite {
            return self.handle_overwrite_confirm(key, home);
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            if key.code == KeyCode::Char('s') {
                return self.submit(false, home);
            }
            if key.code == KeyCode::Char('u') {
                if self.focus == 1 {
                    self.set_key_type(KeyType::default());
                } else {
                    self.field_value_mut().clear();
                    self.cursor = 0;
                    self.error = None;
                }
            }
            return KeyGenAction::None;
        }
        match key.code {
            KeyCode::Esc => return KeyGenAction::Cancel,
            // Enter walks File → Type → Comment → Pass; only the last field generates.
            KeyCode::Enter => {
                if self.focus < 3 {
                    self.shift_focus(1);
                } else {
                    return self.submit(false, home);
                }
            }
            KeyCode::Tab | KeyCode::Down => self.shift_focus(1),
            KeyCode::BackTab | KeyCode::Up => self.shift_focus(3),
            KeyCode::Left if self.focus == 1 => self.set_key_type(self.key_type.prev()),
            KeyCode::Right | KeyCode::Char(' ') if self.focus == 1 => {
                self.set_key_type(self.key_type.next())
            }
            _ if self.focus == 1 => {}
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(self.field_len()),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.field_len(),
            KeyCode::Backspace => {
                let at = self.cursor;
                let v = self.field_value_mut();
                if at > 0 {
                    let b = ServerForm::byte_at(v, at - 1);
                    v.remove(b);
                    self.cursor = at - 1;
                }
                self.error = None;
            }
            KeyCode::Delete => {
                let at = self.cursor;
                let v = self.field_value_mut();
                if at < v.chars().count() {
                    let b = ServerForm::byte_at(v, at);
                    v.remove(b);
                }
                self.error = None;
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::ALT) => {
                let at = self.cursor;
                let v = self.field_value_mut();
                let b = ServerForm::byte_at(v, at);
                v.insert(b, c);
                self.cursor = at + 1;
                self.error = None;
            }
            _ => {}
        }
        KeyGenAction::None
    }
}

/// Always-visible fields, in display order (Port on its own line).
pub const BASIC: [&str; 6] = ["Alias", "Host", "User", "Port", "Keys", "Tags"];

/// Sections of the folded Advanced block.
const SECTIONS: [&str; 4] = ["Proxy & connection", "Forward", "Auth", "Crypto & more"];

/// Most key suggestions on screen at once (the list scrolls with the highlight).
const MAX_SUGGESTIONS: usize = 8;

fn section_fields(section: usize) -> &'static [&'static str] {
    match section {
        0 => &[
            "ProxyJump",
            "ProxyCommand",
            "RemoteCommand",
            "ConnectTimeout",
            "ConnectionAttempts",
            "SessionType",
            "RequestTTY",
            "Compression",
            "BatchMode",
            "IPQoS",
            "BindAddress",
            "BindInterface",
            "AddressFamily",
            "CanonicalizeHostname",
            "CanonicalDomains",
            "CanonicalizeFallbackLocal",
            "CanonicalizeMaxDots",
            "CanonicalizePermittedCNAMEs",
        ],
        1 => &[
            "LocalForward",
            "RemoteForward",
            "DynamicForward",
            "ForwardAgent",
            "ForwardX11",
            "ForwardX11Trusted",
            "ClearAllForwardings",
            "ExitOnForwardFailure",
            "GatewayPorts",
        ],
        2 => &[
            "PubkeyAuthentication",
            "PasswordAuthentication",
            "PreferredAuthentications",
            "IdentitiesOnly",
            "AddKeysToAgent",
            "KbdInteractiveAuthentication",
            "NumberOfPasswordPrompts",
            "IdentityAgent",
            "PubkeyAcceptedAlgorithms",
            "HostbasedAcceptedAlgorithms",
        ],
        _ => &[
            "ControlMaster",
            "ControlPath",
            "ControlPersist",
            "ServerAliveInterval",
            "ServerAliveCountMax",
            "TCPKeepAlive",
            "StrictHostKeyChecking",
            "UserKnownHostsFile",
            "HostKeyAlgorithms",
            "Ciphers",
            "MACs",
            "CheckHostIP",
            "FingerprintHash",
            "VerifyHostKeyDNS",
            "UpdateHostKeys",
            "HashKnownHosts",
            "VisualHostKey",
            "KexAlgorithms",
            "LocalCommand",
            "PermitLocalCommand",
            "EscapeChar",
            "SendEnv",
            "SetEnv",
            "LogLevel",
        ],
    }
}

/// Field name shown in the form.
fn label(field: &str) -> &str {
    match field {
        "Keys" => "Key",
        f => f,
    }
}

fn all_advanced() -> impl Iterator<Item = &'static str> {
    (0..SECTIONS.len()).flat_map(|s| section_fields(s).iter().copied())
}

pub struct ServerForm {
    /// Indent of key lines in the preview, matching what will be written.
    pub indent: usize,
    pub mode: ServerFormMode,
    pub original: Option<Server>,
    pub values: HashMap<String, String>,
    /// Index into [`ServerForm::visible_fields`].
    pub focus: usize,
    pub advanced_open: bool,
    /// Fields edited since the form opened: their errors show while typing.
    touched: HashSet<&'static str>,
    /// `Ctrl+S` was tried: every error shows.
    submitted: bool,
    key_suggestions: Vec<KeyCandidate>,
    suggestion_idx: usize,
    /// Key suggestion list open (`→` / `Enter` / typing on Key).
    suggest_open: bool,
    /// The user typed in Key since the list opened: filter by that text.
    filtering: bool,
    /// Opened from `+ Generate new key`.
    key_gen: Option<KeyGen>,
    /// Text cursor in the focused field, in characters (0 = before the first one).
    cursor: usize,
    /// Error from the last save attempt (the form stays open, values kept).
    save_error: Option<String>,
    /// `$HOME` used to expand `~/` and `~/.ssh/<name>` (tests inject a temp dir).
    key_home: Option<std::path::PathBuf>,
    /// After a key was generated, `y` copies its `.pub`.
    copy_pubkey_pending: bool,
    /// Alias prefilled from a key name (Keys screen); dim hint while unchanged.
    alias_from_key: Option<String>,
    validators: HashMap<&'static str, FieldValidator>,
    /// Values when the form opened (after any prefill): `Esc` asks first when they changed.
    initial: HashMap<String, String>,
    confirm_discard: bool,
}

impl ServerForm {
    pub fn new(mode: ServerFormMode, original: Option<Server>) -> Self {
        let mut values = HashMap::new();
        if let Some(ref s) = original {
            values.insert("Alias".into(), s.alias.clone());
            values.insert("Host".into(), s.host.clone());
            values.insert(
                "Port".into(),
                if s.port > 0 {
                    s.port.to_string()
                } else {
                    String::new()
                },
            );
            values.insert("User".into(), s.user.clone());
            values.insert("Keys".into(), s.identity_files.join(", "));
            values.insert("Tags".into(), s.tags.join(", "));
            values.insert("ProxyJump".into(), s.proxy_jump.clone());
            values.insert("ProxyCommand".into(), s.proxy_command.clone());
            values.insert("RemoteCommand".into(), s.remote_command.clone());
            values.insert("ConnectTimeout".into(), s.connect_timeout.clone());
            values.insert("ConnectionAttempts".into(), s.connection_attempts.clone());
            values.insert("SessionType".into(), s.session_type.clone());
            values.insert("RequestTTY".into(), s.request_tty.clone());
            values.insert("Compression".into(), s.compression.clone());
            values.insert("BatchMode".into(), s.batch_mode.clone());
            values.insert("IPQoS".into(), s.ip_qos.clone());
            values.insert("BindAddress".into(), s.bind_address.clone());
            values.insert("BindInterface".into(), s.bind_interface.clone());
            values.insert("AddressFamily".into(), s.address_family.clone());
            values.insert(
                "CanonicalizeHostname".into(),
                s.canonicalize_hostname.clone(),
            );
            values.insert("CanonicalDomains".into(), s.canonical_domains.clone());
            values.insert(
                "CanonicalizeFallbackLocal".into(),
                s.canonicalize_fallback_local.clone(),
            );
            values.insert(
                "CanonicalizeMaxDots".into(),
                s.canonicalize_max_dots.clone(),
            );
            values.insert(
                "CanonicalizePermittedCNAMEs".into(),
                s.canonicalize_permitted_cnames.clone(),
            );
            values.insert("LocalForward".into(), s.local_forward.join(", "));
            values.insert("RemoteForward".into(), s.remote_forward.join(", "));
            values.insert("DynamicForward".into(), s.dynamic_forward.join(", "));
            values.insert("ForwardAgent".into(), s.forward_agent.clone());
            values.insert("ForwardX11".into(), s.forward_x11.clone());
            values.insert("ForwardX11Trusted".into(), s.forward_x11_trusted.clone());
            values.insert(
                "ClearAllForwardings".into(),
                s.clear_all_forwardings.clone(),
            );
            values.insert(
                "ExitOnForwardFailure".into(),
                s.exit_on_forward_failure.clone(),
            );
            values.insert("GatewayPorts".into(), s.gateway_ports.clone());
            values.insert(
                "PubkeyAuthentication".into(),
                s.pubkey_authentication.clone(),
            );
            values.insert(
                "PasswordAuthentication".into(),
                s.password_authentication.clone(),
            );
            values.insert(
                "PreferredAuthentications".into(),
                s.preferred_authentications.clone(),
            );
            values.insert("IdentitiesOnly".into(), s.identities_only.clone());
            values.insert("AddKeysToAgent".into(), s.add_keys_to_agent.clone());
            values.insert(
                "KbdInteractiveAuthentication".into(),
                s.kbd_interactive_authentication.clone(),
            );
            values.insert(
                "NumberOfPasswordPrompts".into(),
                s.number_of_password_prompts.clone(),
            );
            values.insert("IdentityAgent".into(), s.identity_agent.clone());
            values.insert(
                "PubkeyAcceptedAlgorithms".into(),
                s.pubkey_accepted_algorithms.clone(),
            );
            values.insert(
                "HostbasedAcceptedAlgorithms".into(),
                s.hostbased_accepted_algorithms.clone(),
            );
            values.insert("ControlMaster".into(), s.control_master.clone());
            values.insert("ControlPath".into(), s.control_path.clone());
            values.insert("ControlPersist".into(), s.control_persist.clone());
            values.insert(
                "ServerAliveInterval".into(),
                s.server_alive_interval.clone(),
            );
            values.insert(
                "ServerAliveCountMax".into(),
                s.server_alive_count_max.clone(),
            );
            values.insert("TCPKeepAlive".into(), s.tcp_keep_alive.clone());
            values.insert(
                "StrictHostKeyChecking".into(),
                s.strict_host_key_checking.clone(),
            );
            values.insert("UserKnownHostsFile".into(), s.user_known_hosts_file.clone());
            values.insert("HostKeyAlgorithms".into(), s.host_key_algorithms.clone());
            values.insert("Ciphers".into(), s.ciphers.clone());
            values.insert("MACs".into(), s.macs.clone());
            values.insert("CheckHostIP".into(), s.check_host_ip.clone());
            values.insert("FingerprintHash".into(), s.fingerprint_hash.clone());
            values.insert("VerifyHostKeyDNS".into(), s.verify_host_key_dns.clone());
            values.insert("UpdateHostKeys".into(), s.update_host_keys.clone());
            values.insert("HashKnownHosts".into(), s.hash_known_hosts.clone());
            values.insert("VisualHostKey".into(), s.visual_host_key.clone());
            values.insert("KexAlgorithms".into(), s.kex_algorithms.clone());
            values.insert("LocalCommand".into(), s.local_command.clone());
            values.insert("PermitLocalCommand".into(), s.permit_local_command.clone());
            values.insert("EscapeChar".into(), s.escape_char.clone());
            values.insert("SendEnv".into(), s.send_env.join(", "));
            values.insert("SetEnv".into(), s.set_env.join(", "));
            values.insert("LogLevel".into(), s.log_level.clone());
        }

        let mut form = Self {
            indent: DEFAULT_INDENT,
            mode,
            original,
            values,
            focus: 0,
            advanced_open: false,
            touched: HashSet::new(),
            submitted: false,
            key_suggestions: Vec::new(),
            suggestion_idx: 0,
            suggest_open: false,
            filtering: false,
            key_gen: None,
            cursor: 0,
            save_error: None,
            key_home: None,
            copy_pubkey_pending: false,
            alias_from_key: None,
            validators: get_field_validators(),
            initial: HashMap::new(),
            confirm_discard: false,
        };
        form.initial = form.values.clone();
        form.cursor = form.field_len("Alias");
        form
    }

    /// Paths offered under the Key field (stat only; a missing `.pub` is marked).
    pub fn with_key_suggestions(mut self, keys: Vec<KeyCandidate>) -> Self {
        self.key_suggestions = keys;
        self
    }

    pub fn set_key_suggestions(&mut self, keys: Vec<KeyCandidate>) {
        self.key_suggestions = keys;
    }

    pub fn with_indent(mut self, indent: usize) -> Self {
        self.indent = indent;
        self
    }

    pub fn with_home(mut self, home: impl Into<std::path::PathBuf>) -> Self {
        self.key_home = Some(home.into());
        self
    }

    pub fn set_home(&mut self, home: Option<std::path::PathBuf>) {
        self.key_home = home;
    }

    pub fn key_gen(&self) -> Option<&KeyGen> {
        self.key_gen.as_ref()
    }

    /// After the key was generated: fill Key with the new path, close the mini form.
    pub fn finish_generate(&mut self, path: &str) {
        self.key_gen = None;
        let mut parts = self.earlier_key_parts();
        parts.push(path.to_string());
        self.values.insert("Keys".into(), parts.join(", "));
        self.touched.insert("Keys");
        self.suggest_open = false;
        self.filtering = false;
        self.cursor = self.field_len("Keys");
        self.save_error = None;
        self.copy_pubkey_pending = true;
    }

    /// Keys screen `⏎`/`a`: new host with `IdentityFile` already set and,
    /// when given, Alias from the key name. Host and User stay empty.
    pub fn prefill_key(&mut self, path: &str, alias: Option<&str>) {
        self.values.insert("Keys".into(), path.to_string());
        if let Some(a) = alias.filter(|a| !a.is_empty()) {
            self.values.insert("Alias".into(), a.to_string());
            self.alias_from_key = Some(a.to_string());
            if self.focused_field() == "Alias" {
                self.cursor = self.field_len("Alias");
            }
        }
        self.initial = self.values.clone();
    }

    /// Any value differs from when the form opened (blank and missing are equal).
    pub fn is_dirty(&self) -> bool {
        let get = |m: &HashMap<String, String>, k: &str| {
            m.get(k).map(|v| v.trim().to_string()).unwrap_or_default()
        };
        self.values
            .keys()
            .chain(self.initial.keys())
            .any(|k| get(&self.values, k) != get(&self.initial, k))
    }

    pub fn confirming_discard(&self) -> bool {
        self.confirm_discard
    }

    pub fn set_generate_error(&mut self, msg: String) {
        if let Some(g) = &mut self.key_gen {
            g.error = Some(msg);
        }
    }

    /// Shown in the hint line; the form keeps what was typed.
    pub fn set_save_error(&mut self, msg: String) {
        self.save_error = Some(msg);
    }

    pub fn save_error(&self) -> Option<&str> {
        self.save_error.as_deref()
    }

    /// Basic fields, plus every advanced field when the block is open.
    pub fn visible_fields(&self) -> Vec<&'static str> {
        let mut v: Vec<&'static str> = BASIC.to_vec();
        if self.advanced_open {
            v.extend(all_advanced());
        }
        v
    }

    pub fn focused_field(&self) -> &'static str {
        self.visible_fields()
            .get(self.focus)
            .copied()
            .unwrap_or("Alias")
    }

    fn val(&self, key: &str) -> String {
        self.values
            .get(key)
            .cloned()
            .unwrap_or_default()
            .trim()
            .to_string()
    }

    fn split_csv(s: &str) -> Vec<String> {
        s.split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect()
    }

    /// Number of advanced options with a value (shown on the folded header).
    pub fn advanced_set(&self) -> usize {
        all_advanced().filter(|f| !self.val(f).is_empty()).count()
    }

    /// Validation error of one field, whether or not it is shown yet.
    pub fn field_error(&self, field: &str) -> Option<String> {
        // With an injected home (tests), check key paths against it, not $HOME.
        if field == "Keys" && self.key_home.is_some() {
            let home = self.key_home.as_deref();
            let missing: Vec<String> = self
                .val("Keys")
                .split(',')
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty() && !crate::key_files::key_path_is_file(t, home))
                .collect();
            return (!missing.is_empty())
                .then(|| format!("file(s) not found: {}", missing.join(", ")));
        }
        let v = self.validators.get(field)?;
        let value = self.val(field);
        if value.is_empty() {
            return v.required.then(|| v.message.to_string());
        }
        if let Some(re) = &v.pattern
            && !re.is_match(&value)
        {
            return Some(v.message.to_string());
        }
        if let Some(func) = v.validate
            && let Err(e) = func(&value)
        {
            return Some(e);
        }
        None
    }

    /// Error shown under a field: after it was edited, or after `Ctrl+S`.
    pub fn shown_error(&self, field: &'static str) -> Option<String> {
        if field == "Keys" {
            return if self.show_key_path_error() {
                self.key_path_error_text()
            } else {
                None
            };
        }
        if self.submitted || self.touched.contains(field) {
            self.field_error(field)
        } else {
            None
        }
    }

    /// Key path error, plus the closest listed key when the typed text looks like a name.
    pub fn key_path_error_text(&self) -> Option<String> {
        let incomplete = self.incomplete_key_tokens();
        if incomplete.is_empty() {
            return self.field_error("Keys");
        }
        let mut msg = format!("file(s) not found: {}", incomplete.join(", "));
        if let Some(first) = incomplete.first()
            && let Some(near) = self.closest_key(first)
        {
            msg.push_str(&format!(" · did you mean {near}?"));
        }
        Some(msg)
    }

    /// Every invalid field, basic then advanced.
    pub fn invalid_fields(&self) -> Vec<&'static str> {
        BASIC
            .iter()
            .copied()
            .chain(all_advanced())
            .filter(|f| {
                if *f == "Keys" {
                    self.key_path_error_text().is_some()
                } else {
                    self.field_error(f).is_some()
                }
            })
            .collect()
    }

    fn current_key_token(&self) -> String {
        let raw = self.values.get("Keys").cloned().unwrap_or_default();
        raw.rsplit(',').next().unwrap_or("").trim().to_string()
    }

    fn earlier_key_parts(&self) -> Vec<String> {
        let raw = self.values.get("Keys").cloned().unwrap_or_default();
        let mut parts: Vec<String> = raw.split(',').map(|p| p.trim().to_string()).collect();
        parts.pop();
        parts.retain(|p| !p.is_empty());
        parts
    }

    fn home(&self) -> Option<std::path::PathBuf> {
        self.key_home.clone().or_else(home_dir)
    }

    /// Replace each token that names a real key with the path that would be written.
    fn commit_resolved_keys(&mut self) {
        let raw = self.values.get("Keys").cloned().unwrap_or_default();
        let mut out = Vec::new();
        for tok in raw.split(',') {
            let t = tok.trim();
            if t.is_empty() {
                continue;
            }
            out.push(self.resolve_token(t).unwrap_or_else(|| t.to_string()));
        }
        self.values.insert("Keys".into(), out.join(", "));
        self.cursor = self.field_len("Keys");
    }

    /// A token is a real key path when it equals a listed key, names an existing
    /// file, or is a bare name whose `~/.ssh/<name>` exists.
    fn resolve_token(&self, token: &str) -> Option<String> {
        resolve_identity_token(token, &self.key_suggestions, self.home().as_deref())
    }

    fn committed_keys(&self) -> Vec<String> {
        let raw = self.values.get("Keys").cloned().unwrap_or_default();
        raw.split(',')
            .map(|p| p.trim().to_string())
            .filter_map(|p| self.resolve_token(&p))
            .collect()
    }

    /// Incomplete tokens (still being typed, or a path that does not exist).
    fn incomplete_key_tokens(&self) -> Vec<String> {
        let raw = self.values.get("Keys").cloned().unwrap_or_default();
        raw.split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty() && self.resolve_token(p).is_none())
            .collect()
    }

    fn has_pub(&self, path: &str) -> bool {
        self.key_suggestions
            .iter()
            .find(|k| k.path == path)
            .is_some_and(|k| k.has_pub)
    }

    /// Closest listed key for `needle` (basename prefix, then substring).
    pub fn closest_key(&self, needle: &str) -> Option<&str> {
        let n = needle.to_lowercase();
        if n.is_empty() {
            return None;
        }
        let basename = |p: &str| p.rsplit('/').next().unwrap_or(p).to_lowercase();
        self.key_suggestions
            .iter()
            .find(|k| basename(&k.path).starts_with(&n))
            .or_else(|| {
                self.key_suggestions
                    .iter()
                    .find(|k| k.path.to_lowercase().contains(&n) || basename(&k.path).contains(&n))
            })
            .map(|k| k.path.as_str())
    }

    /// File-not-found is shown after leaving Key, or after `Ctrl+S` — not while typing to filter.
    fn show_key_path_error(&self) -> bool {
        self.submitted || (self.focused_field() != "Keys" && self.touched.contains("Keys"))
    }

    /// Suggestions matching the key being typed (the text after the last comma).
    ///
    /// Every key (except ones already listed before a comma) when the list was
    /// just opened, when nothing is typed, or when the text is exactly a known
    /// key — so a wrong pick can be changed. Filtered only while the user types
    /// something that is not an exact key. Matches the basename as well as the path.
    pub fn key_matches(&self) -> Vec<&str> {
        let current = self.current_key_token();
        let parts = self.earlier_key_parts();
        let exact = self.key_suggestions.iter().any(|k| k.path == current);
        let needle = current.to_lowercase();
        let show_all = !self.filtering || current.is_empty() || exact;
        self.key_suggestions
            .iter()
            .filter(|k| !parts.iter().any(|p| p == &k.path))
            .filter(|k| {
                show_all || {
                    let base = k.path.rsplit('/').next().unwrap_or(&k.path);
                    k.path.to_lowercase().contains(&needle) || base.to_lowercase().contains(&needle)
                }
            })
            .map(|k| k.path.as_str())
            .collect()
    }

    /// Path matches plus the `+ Generate new key` row at the end.
    fn list_len(&self) -> usize {
        self.key_matches().len() + 1
    }

    fn on_generate_row(&self) -> bool {
        self.suggestion_idx >= self.key_matches().len()
    }

    /// Opens the list showing every key, highlighting the one in the field.
    fn open_list(&mut self) {
        self.filtering = false;
        self.suggest_open = true;
        let current = self.current_key_token();
        self.suggestion_idx = self
            .key_matches()
            .iter()
            .position(|k| *k == current)
            .unwrap_or(0);
    }

    fn open_key_gen(&mut self) {
        self.suggest_open = false;
        self.filtering = false;
        let mut g = KeyGen::new(&self.val("Alias"));
        let current = self.current_key_token();
        if !current.is_empty() && self.resolve_token(&current).is_none() {
            g.file = if current.contains('/') || current.starts_with('~') {
                current
            } else {
                format!("~/.ssh/{current}")
            };
            g.cursor = g.file.chars().count();
        }
        self.cursor = g.cursor;
        self.key_gen = Some(g);
    }

    /// Index of the highlighted suggestion (for tests and rendering).
    pub fn suggestion_index(&self) -> usize {
        self.suggestion_idx
    }

    /// The suggestion list is on screen. `+ Generate new key` is always a row,
    /// so the list can open even when `~/.ssh` has no keys yet.
    pub fn suggestions_visible(&self) -> bool {
        self.suggest_open && self.focused_field() == "Keys" && self.key_gen.is_none()
    }

    fn cycle_suggestion(&mut self, forward: bool) {
        let n = self.list_len();
        if n > 0 {
            self.suggestion_idx = if forward {
                (self.suggestion_idx + 1) % n
            } else {
                (self.suggestion_idx + n - 1) % n
            };
        }
    }

    /// Replaces the key being typed with the highlighted suggestion, or opens
    /// the generate mini form when that row is highlighted.
    fn accept_suggestion(&mut self) -> bool {
        if self.on_generate_row() {
            self.open_key_gen();
            return true;
        }
        let matches = self.key_matches();
        let Some(pick) = matches.get(self.suggestion_idx.min(matches.len().saturating_sub(1)))
        else {
            return false;
        };
        let pick = pick.to_string();
        let mut parts = self.earlier_key_parts();
        parts.push(pick);
        self.values.insert("Keys".into(), parts.join(", "));
        self.touched.insert("Keys");
        self.cursor = self.field_len("Keys");
        self.suggestion_idx = 0;
        self.suggest_open = false;
        self.filtering = false;
        true
    }

    /// The `Host` block that saving would write (no comment, no tags).
    pub fn preview(&self) -> String {
        create_host_from_server_indented(&self.build_server(), self.indent).to_string()
    }

    fn build_server(&self) -> Server {
        let mut s = self.original.clone().unwrap_or_default();
        s.alias = self.val("Alias");
        s.aliases = vec![s.alias.clone()];
        s.host = self.val("Host");
        let port_str = self.val("Port");
        // Empty = no `Port` line (ssh uses 22).
        s.port = if port_str.is_empty() {
            0
        } else {
            port_str.parse::<i32>().unwrap_or(0)
        };
        s.user = self.val("User");
        s.identity_files = self.committed_keys();
        s.tags = Self::split_csv(&self.val("Tags"));
        s.proxy_jump = self.val("ProxyJump");
        s.proxy_command = self.val("ProxyCommand");
        s.remote_command = self.val("RemoteCommand");
        s.connect_timeout = self.val("ConnectTimeout");
        s.connection_attempts = self.val("ConnectionAttempts");
        s.session_type = self.val("SessionType");
        s.request_tty = self.val("RequestTTY");
        s.compression = self.val("Compression");
        s.batch_mode = self.val("BatchMode");
        s.ip_qos = self.val("IPQoS");
        s.bind_address = self.val("BindAddress");
        s.bind_interface = self.val("BindInterface");
        s.address_family = self.val("AddressFamily");
        s.canonicalize_hostname = self.val("CanonicalizeHostname");
        s.canonical_domains = self.val("CanonicalDomains");
        s.canonicalize_fallback_local = self.val("CanonicalizeFallbackLocal");
        s.canonicalize_max_dots = self.val("CanonicalizeMaxDots");
        s.canonicalize_permitted_cnames = self.val("CanonicalizePermittedCNAMEs");
        s.local_forward = Self::split_csv(&self.val("LocalForward"));
        s.remote_forward = Self::split_csv(&self.val("RemoteForward"));
        s.dynamic_forward = Self::split_csv(&self.val("DynamicForward"));
        s.forward_agent = self.val("ForwardAgent");
        s.forward_x11 = self.val("ForwardX11");
        s.forward_x11_trusted = self.val("ForwardX11Trusted");
        s.clear_all_forwardings = self.val("ClearAllForwardings");
        s.exit_on_forward_failure = self.val("ExitOnForwardFailure");
        s.gateway_ports = self.val("GatewayPorts");
        s.pubkey_authentication = self.val("PubkeyAuthentication");
        s.password_authentication = self.val("PasswordAuthentication");
        s.preferred_authentications = self.val("PreferredAuthentications");
        s.identities_only = self.val("IdentitiesOnly");
        s.add_keys_to_agent = self.val("AddKeysToAgent");
        s.kbd_interactive_authentication = self.val("KbdInteractiveAuthentication");
        s.number_of_password_prompts = self.val("NumberOfPasswordPrompts");
        s.identity_agent = self.val("IdentityAgent");
        s.pubkey_accepted_algorithms = self.val("PubkeyAcceptedAlgorithms");
        s.hostbased_accepted_algorithms = self.val("HostbasedAcceptedAlgorithms");
        s.control_master = self.val("ControlMaster");
        s.control_path = self.val("ControlPath");
        s.control_persist = self.val("ControlPersist");
        s.server_alive_interval = self.val("ServerAliveInterval");
        s.server_alive_count_max = self.val("ServerAliveCountMax");
        s.tcp_keep_alive = self.val("TCPKeepAlive");
        s.strict_host_key_checking = self.val("StrictHostKeyChecking");
        s.user_known_hosts_file = self.val("UserKnownHostsFile");
        s.host_key_algorithms = self.val("HostKeyAlgorithms");
        s.ciphers = self.val("Ciphers");
        s.macs = self.val("MACs");
        s.check_host_ip = self.val("CheckHostIP");
        s.fingerprint_hash = self.val("FingerprintHash");
        s.verify_host_key_dns = self.val("VerifyHostKeyDNS");
        s.update_host_keys = self.val("UpdateHostKeys");
        s.hash_known_hosts = self.val("HashKnownHosts");
        s.visual_host_key = self.val("VisualHostKey");
        s.kex_algorithms = self.val("KexAlgorithms");
        s.local_command = self.val("LocalCommand");
        s.permit_local_command = self.val("PermitLocalCommand");
        s.escape_char = self.val("EscapeChar");
        s.send_env = Self::split_csv(&self.val("SendEnv"));
        s.set_env = Self::split_csv(&self.val("SetEnv"));
        s.log_level = self.val("LogLevel");
        s
    }

    fn move_focus(&mut self, forward: bool) {
        let n = self.visible_fields().len();
        self.focus = if forward {
            (self.focus + 1) % n
        } else {
            (self.focus + n - 1) % n
        };
        self.focus_changed();
    }

    /// New field: list closed (it never opens on focus), cursor at the end.
    fn focus_changed(&mut self) {
        self.suggestion_idx = 0;
        self.filtering = false;
        self.suggest_open = false;
        if self.focused_field() != "Keys" {
            self.commit_resolved_keys();
        }
        self.cursor = self.field_len(self.focused_field());
    }

    fn field_len(&self, field: &str) -> usize {
        self.values.get(field).map_or(0, |v| v.chars().count())
    }

    /// Text cursor position in the focused field (characters).
    pub fn cursor(&self) -> usize {
        self.cursor.min(self.field_len(self.focused_field()))
    }

    /// Byte offset of character `idx` in `s`.
    fn byte_at(s: &str, idx: usize) -> usize {
        s.char_indices().nth(idx).map_or(s.len(), |(b, _)| b)
    }

    /// The key list can be offered on the focused field.
    fn on_key_with_list(&self) -> bool {
        self.focused_field() == "Keys" && self.key_gen.is_none()
    }

    fn handle_key_gen(&mut self, key: KeyEvent) -> FormAction {
        let home = self.home();
        let Some(g) = self.key_gen.as_mut() else {
            return FormAction::None;
        };
        match g.handle_key(key, home.as_deref()) {
            KeyGenAction::None => FormAction::None,
            KeyGenAction::Cancel => {
                self.key_gen = None;
                self.suggest_open = true;
                self.filtering = false;
                self.suggestion_idx = self.key_matches().len();
                self.cursor = self.field_len("Keys");
                FormAction::None
            }
            KeyGenAction::Generate {
                path,
                key_type,
                comment,
                passphrase,
                overwrite,
            } => FormAction::Generate {
                path,
                key_type,
                comment,
                passphrase,
                overwrite,
            },
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> FormAction {
        if self.copy_pubkey_pending {
            let y = matches!(key.code, KeyCode::Char('y') | KeyCode::Char('Y'))
                && key.modifiers.is_empty();
            self.copy_pubkey_pending = false;
            if y {
                return FormAction::CopyPubkey(self.val("Keys"));
            }
        }
        if self.confirm_discard {
            match key.code {
                KeyCode::Char('y' | 'Y') => return FormAction::Cancel,
                KeyCode::Char('n' | 'N') | KeyCode::Esc => self.confirm_discard = false,
                _ => {}
            }
            return FormAction::None;
        }
        if self.key_gen.is_some() {
            return self.handle_key_gen(key);
        }
        let on_keys = self.focused_field() == "Keys";
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('s') => {
                    self.commit_resolved_keys();
                    let invalid = self.invalid_fields();
                    if let Some(first) = invalid.first() {
                        self.submitted = true;
                        if !BASIC.contains(first) {
                            self.advanced_open = true;
                        }
                        self.focus = self
                            .visible_fields()
                            .iter()
                            .position(|f| f == first)
                            .unwrap_or(0);
                        self.focus_changed();
                        return FormAction::None;
                    }
                    return FormAction::Save(
                        Box::new(self.build_server()),
                        Box::new(self.original.clone()),
                    );
                }
                KeyCode::Char('a') => {
                    self.advanced_open = !self.advanced_open;
                    if !self.advanced_open && self.focus >= BASIC.len() {
                        self.focus = BASIC.len() - 1;
                        self.focus_changed();
                    }
                }
                // Secondary keys for the list (also open it).
                KeyCode::Char('n') | KeyCode::Char('p') if on_keys => {
                    if self.suggestions_visible() {
                        self.cycle_suggestion(key.code == KeyCode::Char('n'));
                    } else {
                        self.open_list();
                    }
                }
                // Clear the focused field, whichever it is.
                KeyCode::Char('u') => {
                    let name = self.focused_field();
                    self.values.insert(name.into(), String::new());
                    self.touched.insert(name);
                    self.save_error = None;
                    self.cursor = 0;
                    if on_keys {
                        self.filtering = false;
                        self.suggestion_idx = 0;
                    }
                }
                _ => {}
            }
            return FormAction::None;
        }

        let list = self.suggestions_visible();
        match key.code {
            // Key list open: ↑/↓ choose, Enter takes the key, ←/Esc close it.
            KeyCode::Down if list => self.cycle_suggestion(true),
            KeyCode::Up if list => self.cycle_suggestion(false),
            KeyCode::Enter if list => {
                self.accept_suggestion();
            }
            KeyCode::Left | KeyCode::Esc if list => self.suggest_open = false,
            // On Key, → / Enter open the full list (current key highlighted).
            KeyCode::Right | KeyCode::Enter if self.on_key_with_list() => self.open_list(),
            KeyCode::Esc if self.is_dirty() => self.confirm_discard = true,
            KeyCode::Esc => return FormAction::Cancel,
            // List closed: ↑/↓ move between fields everywhere, Key included.
            KeyCode::Down | KeyCode::Tab | KeyCode::Enter => self.move_focus(true),
            KeyCode::Up | KeyCode::BackTab => self.move_focus(false),
            KeyCode::Left => self.cursor = self.cursor().saturating_sub(1),
            KeyCode::Right => {
                self.cursor = (self.cursor() + 1).min(self.field_len(self.focused_field()))
            }
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.field_len(self.focused_field()),
            KeyCode::Backspace => {
                let name = self.focused_field();
                let at = self.cursor();
                if at > 0
                    && let Some(v) = self.values.get_mut(name)
                {
                    let b = Self::byte_at(v, at - 1);
                    v.remove(b);
                    self.cursor = at - 1;
                }
                self.edited(name);
            }
            KeyCode::Delete => {
                let name = self.focused_field();
                let at = self.cursor();
                if let Some(v) = self.values.get_mut(name)
                    && at < v.chars().count()
                {
                    let b = Self::byte_at(v, at);
                    v.remove(b);
                }
                self.edited(name);
            }
            // `g` on Key opens Generate unless a filter is being typed, so `g`
            // still types into names like `git-*`. On the host tree `g` stays ping.
            KeyCode::Char('g') if on_keys && !self.filtering && key.modifiers.is_empty() => {
                self.open_key_gen();
            }
            KeyCode::Char(c) => {
                let name = self.focused_field();
                let at = self.cursor();
                let v = self.values.entry(name.to_string()).or_default();
                let b = Self::byte_at(v, at);
                v.insert(b, c);
                self.cursor = at + 1;
                self.edited(name);
            }
            _ => {}
        }
        FormAction::None
    }

    fn edited(&mut self, name: &'static str) {
        self.touched.insert(name);
        self.save_error = None;
        self.suggestion_idx = 0;
        if name == "Keys" {
            self.suggest_open = true;
            self.filtering = true;
        }
    }

    pub fn render(&self, f: &mut Frame, area: Rect) {
        let width = area.width;
        let preview = self.preview();
        let preview_lines = preview.lines().count() as u16;
        let preview_h = (preview_lines + 2).min(area.height.saturating_sub(12).max(4));
        let (lines, focus_line) = self.field_lines(width.saturating_sub(2) as usize);
        // Fields box fits its content (+ help line + borders), the preview sits right under it.
        let help_h = self.help_height(width.saturating_sub(2));
        let form_h = (lines.len() as u16 + 2 + help_h).min(area.height.saturating_sub(preview_h));
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(form_h), Constraint::Min(preview_h)])
            .split(area);

        self.render_fields(f, chunks[0], lines, focus_line, help_h);
        self.render_preview(f, chunks[1], &preview);
    }

    /// Lines of the fields box and the index of the focused field's line.
    fn field_lines(&self, inner_width: usize) -> (Vec<Line<'static>>, usize) {
        let focused = self.focused_field();
        let mut lines: Vec<Line<'static>> = Vec::new();
        let mut focus_line = 0usize;
        for field in BASIC {
            if field == focused {
                focus_line = lines.len();
            }
            let mut line = self.field_line(field, field == focused, 8, 0);
            // `›` at the end of the Key row: a list of keys (or `+ Generate new key`) opens with →.
            if field == "Keys" && self.key_gen.is_none() && !self.suggestions_visible() {
                let used = line.width();
                let pad = inner_width.saturating_sub(used + 2).max(1);
                line.spans.push(Span::raw(" ".repeat(pad)));
                line.spans
                    .push(Span::styled("›", Style::default().fg(ACCENT)));
            }
            lines.push(line);
            self.push_error(&mut lines, field, 10);
            if field == "Keys" && self.suggestions_visible() {
                let matches = self.key_matches();
                let n = matches.len() + 1;
                let start = (self.suggestion_idx + 1).saturating_sub(MAX_SUGGESTIONS);
                let end = n.min(start + MAX_SUGGESTIONS);
                let row_w = inner_width.saturating_sub(12);
                if start > 0 {
                    lines.push(Line::styled(
                        format!("            ↑ {start} more"),
                        Style::default().fg(DIM),
                    ));
                }
                for i in start..end {
                    let selected = i == self.suggestion_idx;
                    let (text, base) = if i < matches.len() {
                        (matches[i].to_string(), Style::default())
                    } else {
                        (
                            "+ Generate new key".to_string(),
                            Style::default().fg(ACCENT),
                        )
                    };
                    let note = if i < matches.len() && !self.has_pub(matches[i]) {
                        "  no .pub"
                    } else {
                        ""
                    };
                    let style = if selected {
                        base.add_modifier(Modifier::REVERSED)
                    } else {
                        base
                    };
                    let used = unicode_width::UnicodeWidthStr::width(text.as_str()) + note.len();
                    let pad = " ".repeat(row_w.saturating_sub(used));
                    lines.push(Line::from(vec![
                        Span::raw("        "),
                        Span::styled(
                            if selected { "▶ " } else { "  " },
                            Style::default().fg(ACCENT),
                        ),
                        Span::styled(text, style),
                        Span::styled(note, style.fg(DIM)),
                        Span::styled(pad, style),
                    ]));
                }
                if end < n {
                    lines.push(Line::styled(
                        format!("            ↓ {} more", n - end),
                        Style::default().fg(DIM),
                    ));
                }
            }
            if field == "Keys"
                && let Some(g) = &self.key_gen
            {
                lines.extend(self.key_gen_lines(g, inner_width));
            }
        }
        let arrow = if self.advanced_open { "▾" } else { "▸" };
        let mut adv = vec![
            Span::styled(
                format!("{arrow} Advanced"),
                Style::default().add_modifier(Modifier::BOLD),
            ),
            Span::styled(" Ctrl+A", Style::default().fg(ACCENT)),
        ];
        let set = self.advanced_set();
        if set > 0 {
            adv.push(Span::raw(format!(" · {set} set")));
        }
        adv.push(Span::styled(
            " · proxy, forwards, auth…",
            Style::default().fg(DIM),
        ));
        lines.push(Line::from(adv));

        if self.advanced_open {
            for (s, name) in SECTIONS.iter().enumerate() {
                lines.push(Line::from(Span::styled(
                    format!("  {name}"),
                    Style::default().fg(DIM).add_modifier(Modifier::BOLD),
                )));
                for field in section_fields(s) {
                    if *field == focused {
                        focus_line = lines.len();
                    }
                    lines.push(self.field_line(field, *field == focused, 28, 2));
                    self.push_error(&mut lines, field, 34);
                }
            }
        }
        (lines, focus_line)
    }

    fn render_fields(
        &self,
        f: &mut Frame,
        area: Rect,
        lines: Vec<Line<'static>>,
        focus_line: usize,
        help_h: u16,
    ) {
        let title = match (self.mode, &self.original) {
            (ServerFormMode::Edit, Some(o)) => format!(" Edit server · {} ", o.alias),
            (ServerFormMode::Edit, None) => " Edit server ".to_string(),
            (ServerFormMode::Add, _) => " Add server ".to_string(),
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(theme::BORDER_TYPE)
            .title(Span::styled(
                title,
                Style::default().add_modifier(Modifier::BOLD),
            ))
            .border_style(Style::default().fg(ACCENT));
        let inner = block.inner(area);
        f.render_widget(block, area);
        let parts = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(1), Constraint::Length(help_h)])
            .split(inner);

        // Keep the focused field (and its error / suggestions) on screen.
        let h = parts[0].height as usize;
        let below = if self.suggestions_visible() {
            self.key_matches().len().min(MAX_SUGGESTIONS) + 4
        } else {
            3
        };
        let scroll = (focus_line + below).saturating_sub(h);
        f.render_widget(Paragraph::new(lines).scroll((scroll as u16, 0)), parts[0]);

        let help = self.help_text();
        f.render_widget(
            Paragraph::new(Span::styled(help, Style::default().fg(DIM)))
                .wrap(ratatui::widgets::Wrap { trim: true }),
            parts[1],
        );
    }

    /// Dim description under the fields: what the focused field does.
    fn help_text(&self) -> String {
        let focused = self.focused_field();
        if self.key_gen.is_some() {
            "←→ change type · empty Pass = no passphrase".to_string()
        } else if self.suggestions_visible() {
            "Keys in ~/.ssh (names only, private keys are not opened) · Ctrl+U clear".to_string()
        } else if focused == "Keys" {
            "→ choose key · g generate new key · type to filter · Ctrl+U clear".to_string()
        } else if focused == "Tags" {
            "Comma-separated. Saved in sshhelm metadata, not in ~/.ssh/config".to_string()
        } else if focused == "Port" {
            "Empty = 22 (no Port line is written)".to_string()
        } else {
            get_field_help(focused)
                .map(|h| h.description.to_string())
                .unwrap_or_default()
        }
    }

    /// Rows the help text needs at `inner_w` columns (1 to 3).
    fn help_height(&self, inner_w: u16) -> u16 {
        let w = unicode_width::UnicodeWidthStr::width(self.help_text().as_str());
        // Word wrap leaves part of each row empty: count with some slack.
        let usable = (inner_w as usize).saturating_sub(8).max(1);
        (w.max(1).div_ceil(usable) as u16).clamp(1, 3)
    }

    fn key_gen_lines(&self, g: &KeyGen, _inner_width: usize) -> Vec<Line<'static>> {
        let mut lines = Vec::new();
        lines.push(Line::from(Span::styled(
            "          Generate key",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )));
        let type_text = format!("‹ {} ›", g.key_type.label());
        let fields = [
            (0usize, "File", g.file.as_str(), false, false),
            (1, "Type", type_text.as_str(), false, true),
            (2, "Comment", g.comment.as_str(), false, false),
            (3, "Pass", g.passphrase.as_str(), true, false),
        ];
        for (i, label, raw, secret, is_selector) in fields {
            let focused = g.focus == i && !g.confirm_overwrite;
            let marker = if focused { "▶ " } else { "  " };
            let shown = if secret {
                "•".repeat(raw.chars().count())
            } else {
                raw.to_string()
            };
            let mut spans = vec![Span::styled(
                format!("{marker}        {label:<8}"),
                if focused {
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                },
            )];
            if is_selector {
                spans.push(Span::styled(
                    shown,
                    if focused {
                        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default()
                    },
                ));
            } else if focused {
                let at = g.cursor.min(shown.chars().count());
                let b = ServerForm::byte_at(&shown, at);
                let (before, rest) = shown.split_at(b);
                if !before.is_empty() {
                    spans.push(Span::raw(before.to_string()));
                }
                let mut chars = rest.chars();
                match chars.next() {
                    Some(c) => {
                        spans.push(Span::styled(
                            c.to_string(),
                            Style::default().add_modifier(Modifier::REVERSED),
                        ));
                        let tail: String = chars.collect();
                        if !tail.is_empty() {
                            spans.push(Span::raw(tail));
                        }
                    }
                    None => spans.push(Span::styled(theme::CURSOR, theme::cursor())),
                }
            } else if !shown.is_empty() {
                spans.push(Span::raw(shown));
            } else if i == 3 {
                spans.push(Span::styled(
                    "empty = no passphrase".to_string(),
                    Style::default().fg(DIM),
                ));
            }
            lines.push(Line::from(spans));
        }
        if let Some(e) = &g.error {
            let style = if g.confirm_overwrite {
                Style::default().fg(WARN)
            } else {
                Style::default().fg(ERR)
            };
            lines.push(Line::from(Span::styled(format!("          ⚠ {e}"), style)));
        }
        lines
    }

    fn field_line(
        &self,
        field: &'static str,
        focused: bool,
        width: usize,
        indent: usize,
    ) -> Line<'static> {
        let value = self.values.get(field).cloned().unwrap_or_default();
        let marker = if focused { "▶ " } else { "  " };
        let label_style = if focused {
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
        } else if self.shown_error(field).is_some() {
            Style::default().fg(ERR)
        } else {
            Style::default()
        };
        let mut spans = vec![Span::styled(
            format!("{marker}{}{:<width$}", " ".repeat(indent), label(field)),
            label_style,
        )];
        if focused {
            // Text cursor: `_` at the end, otherwise the character under it reversed.
            let at = self.cursor();
            let b = Self::byte_at(&value, at);
            let (before, rest) = value.split_at(b);
            if !before.is_empty() {
                spans.push(Span::raw(before.to_string()));
            }
            let mut chars = rest.chars();
            match chars.next() {
                Some(c) => {
                    spans.push(Span::styled(
                        c.to_string(),
                        Style::default().add_modifier(Modifier::REVERSED),
                    ));
                    let tail: String = chars.collect();
                    if !tail.is_empty() {
                        spans.push(Span::raw(tail));
                    }
                }
                None => spans.push(Span::styled("_", Style::default().fg(ACCENT))),
            }
        } else if !value.is_empty() {
            spans.push(Span::raw(value));
        }
        if field == "Alias"
            && self
                .alias_from_key
                .as_deref()
                .is_some_and(|a| a == self.val("Alias"))
        {
            spans.push(Span::styled("  from key name", Style::default().fg(DIM)));
        }
        if self.val(field).is_empty() {
            let placeholder = if field == "Port" {
                "22 (default)".to_string()
            } else if field == "Keys" {
                if self.key_suggestions.is_empty() {
                    "no keys in ~/.ssh · g to generate".to_string()
                } else {
                    "agent / default keys".to_string()
                }
            } else {
                crate::ui::port::get_field_placeholder(field.to_string()).unwrap_or_default()
            };
            if !placeholder.is_empty() {
                let gap = if focused { " " } else { "" };
                spans.push(Span::styled(
                    format!("{gap}{placeholder}"),
                    Style::default().fg(DIM),
                ));
            }
        }
        Line::from(spans)
    }

    fn push_error(&self, lines: &mut Vec<Line<'static>>, field: &'static str, indent: usize) {
        if let Some(e) = self.shown_error(field) {
            let e = if field == "Keys" {
                self.key_path_error_text().unwrap_or(e)
            } else {
                e
            };
            lines.push(Line::from(Span::styled(
                format!("{}⚠ {e}", " ".repeat(indent)),
                Style::default().fg(ERR),
            )));
        }
    }

    fn render_preview(&self, f: &mut Frame, area: Rect, preview: &str) {
        let title = match self.mode {
            ServerFormMode::Add => " Preview · added to ~/.ssh/config ",
            ServerFormMode::Edit => " Preview · approx., comments kept ",
        };
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(theme::BORDER_TYPE)
            .title(title)
            .border_style(Style::default().fg(DIM));
        let lines: Vec<Line> = preview
            .lines()
            .enumerate()
            .map(|(i, l)| {
                if i == 0 && self.val("Alias").is_empty() {
                    Line::from(vec![
                        Span::raw("Host "),
                        Span::styled("<alias>", Style::default().fg(DIM)),
                    ])
                } else if i == 0 {
                    Line::from(Span::styled(
                        l.to_string(),
                        Style::default().add_modifier(Modifier::BOLD),
                    ))
                } else {
                    Line::from(l.to_string())
                }
            })
            .collect();
        f.render_widget(Paragraph::new(lines).block(block), area);
    }

    /// Key hints for the status bar while the form is open.
    pub fn hint_line(&self) -> Line<'static> {
        if self.confirm_discard {
            let bold = Style::default().add_modifier(Modifier::BOLD);
            let dim = Style::default().fg(DIM);
            return Line::from(vec![
                Span::styled(
                    " Discard changes?  ",
                    Style::default().fg(WARN).add_modifier(Modifier::BOLD),
                ),
                Span::styled("y", bold),
                Span::styled(" discard · ", dim),
                Span::styled("n/Esc", bold),
                Span::styled(" keep editing", dim),
            ]);
        }
        if let Some(e) = &self.save_error {
            Line::from(Span::styled(format!(" {e}"), Style::default().fg(ERR)))
        } else {
            let mut spans = vec![Span::raw(" ")];
            let bold = Style::default().add_modifier(Modifier::BOLD);
            let dim = Style::default().fg(DIM);
            // Key field: list keys first.
            if self.key_gen.as_ref().is_some_and(|g| g.confirm_overwrite) {
                spans.push(Span::styled("y", bold));
                spans.push(Span::styled(" overwrite · ", dim));
                spans.push(Span::styled("Esc/n", bold));
                spans.push(Span::styled(" cancel", dim));
            } else if let Some(g) = &self.key_gen {
                let enter = if g.focus < 3 { "next" } else { "generate" };
                let pairs: Vec<(&str, &str)> = if g.focus == 1 {
                    vec![
                        ("←→", "type"),
                        ("Enter", enter),
                        ("Tab", "field"),
                        ("Esc", "back"),
                    ]
                } else {
                    vec![
                        ("Enter", enter),
                        ("Tab", "field"),
                        ("Ctrl+U", "clear"),
                        ("Esc", "back"),
                    ]
                };
                for (i, (k, l)) in pairs.into_iter().enumerate() {
                    if i > 0 {
                        spans.push(Span::styled(" · ", dim));
                    }
                    spans.push(Span::styled(k, bold));
                    spans.push(Span::styled(format!(" {l}"), dim));
                }
            } else if self.suggestions_visible() {
                for (k, l) in [("↑↓", "choose"), ("Enter", "use"), ("←/Esc", "close")] {
                    spans.push(Span::styled(k, bold));
                    spans.push(Span::styled(format!(" {l} · "), dim));
                }
            } else if self.on_key_with_list() {
                spans.push(Span::styled("→", bold));
                spans.push(Span::styled(" choose key · ", dim));
                spans.push(Span::styled("g", bold));
                spans.push(Span::styled(" new key · ", dim));
            }
            if self.key_gen.is_none() {
                let invalid = self.invalid_fields().len();
                if self.submitted && invalid > 0 {
                    let s = if invalid == 1 { "" } else { "s" };
                    spans.push(Span::styled(
                        format!("Fix {invalid} field{s} before saving   "),
                        Style::default().fg(ERR),
                    ));
                }
                let base: &[(&str, &str)] = if self.suggestions_visible() {
                    &[("Ctrl+S", "save")]
                } else {
                    // Most important first: a narrow pane cuts only the tail.
                    &[
                        ("Ctrl+S", "save"),
                        ("Esc", "cancel"),
                        ("Ctrl+A", "advanced"),
                    ]
                };
                for (i, &(k, l)) in base.iter().enumerate() {
                    if i > 0 {
                        spans.push(Span::styled(" · ", Style::default().fg(DIM)));
                    }
                    spans.push(Span::styled(
                        k,
                        Style::default().add_modifier(Modifier::BOLD),
                    ));
                    spans.push(Span::styled(format!(" {l}"), Style::default().fg(DIM)));
                }
            }
            Line::from(spans)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn ch(c: char) -> KeyEvent {
        key(KeyCode::Char(c))
    }
    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }
    fn typed(form: &mut ServerForm, s: &str) {
        for c in s.chars() {
            form.handle_key(key(KeyCode::Char(c)));
        }
    }

    fn filled() -> ServerForm {
        let mut f = ServerForm::new(ServerFormMode::Add, None);
        typed(&mut f, "web-3");
        f.handle_key(key(KeyCode::Tab));
        typed(&mut f, "10.0.0.3");
        f
    }

    #[test]
    fn basic_fields_in_order_with_advanced_folded() {
        let mut f = ServerForm::new(ServerFormMode::Add, None);
        assert_eq!(f.visible_fields(), BASIC.to_vec());
        assert_eq!(BASIC[3], "Port", "Port has its own line after User");
        f.handle_key(ctrl('a'));
        assert!(f.advanced_open);
        assert!(f.visible_fields().contains(&"ProxyJump"));
        assert!(f.visible_fields().contains(&"Ciphers"));
        // Closing while inside the block brings focus back to the basic fields.
        f.focus = f.visible_fields().len() - 1;
        f.handle_key(ctrl('a'));
        assert_eq!(f.focused_field(), "Tags");
    }

    #[test]
    fn preview_is_the_host_block_only() {
        let mut f = filled();
        for _ in 0..3 {
            f.handle_key(key(KeyCode::Tab));
        }
        f.set_key_suggestions(vec![cand("~/.ssh/id_ed25519", true)]);
        typed(&mut f, "~/.ssh/id_ed25519");
        f.handle_key(key(KeyCode::Tab));
        typed(&mut f, "prod, api");
        assert_eq!(
            f.preview(),
            "Host web-3\n  HostName 10.0.0.3\n  IdentityFile ~/.ssh/id_ed25519\n"
        );
        // An explicit port is written.
        f.values.insert("Port".into(), "2222".into());
        assert!(f.preview().contains("Port 2222"));
    }

    #[test]
    fn errors_show_after_typing_or_save_and_save_jumps_to_them() {
        let mut f = ServerForm::new(ServerFormMode::Add, None);
        assert!(
            f.shown_error("Alias").is_none(),
            "nothing red on an untouched form"
        );
        typed(&mut f, "bad alias");
        assert!(f.shown_error("Alias").is_some());
        f.values.insert("Alias".into(), "ok".into());
        f.focus = 3;
        typed(&mut f, "99999");
        assert!(f.shown_error("Port").is_some());
        f.values.insert("Port".into(), String::new());
        // Host is required: Ctrl+S refuses and focuses it.
        assert!(matches!(f.handle_key(ctrl('s')), FormAction::None));
        assert_eq!(f.focused_field(), "Host");
        assert!(f.shown_error("Host").is_some());
        // An invalid advanced field opens the block and gets the focus.
        f.values.insert("Host".into(), "h".into());
        f.values.insert("ConnectionAttempts".into(), "x".into());
        assert!(matches!(f.handle_key(ctrl('s')), FormAction::None));
        assert!(f.advanced_open);
        assert_eq!(f.focused_field(), "ConnectionAttempts");
        f.values.insert("ConnectionAttempts".into(), "2".into());
        match f.handle_key(ctrl('s')) {
            FormAction::Save(s, orig) => {
                assert_eq!(s.alias, "ok");
                assert_eq!(s.connection_attempts, "2");
                assert!(orig.is_none());
            }
            _ => panic!("expected save"),
        }
    }

    #[test]
    fn key_suggestions_filter_cycle_and_accept() {
        let mut f = ServerForm::new(ServerFormMode::Add, None).with_key_suggestions(vec![
            cand("~/.ssh/id_ed25519", true),
            cand("~/.ssh/id_rsa", true),
            cand("~/.ssh/work", true),
        ]);
        f.focus = 4;
        f.focus_changed();
        assert_eq!(f.key_matches().len(), 3);
        typed(&mut f, "id");
        assert_eq!(f.key_matches(), vec!["~/.ssh/id_ed25519", "~/.ssh/id_rsa"]);
        f.handle_key(key(KeyCode::Down));
        f.handle_key(key(KeyCode::Enter));
        assert_eq!(f.values["Keys"], "~/.ssh/id_rsa");
        // A second key after a comma; already chosen keys are not offered again.
        typed(&mut f, ", ");
        assert!(!f.key_matches().contains(&"~/.ssh/id_rsa"));
        f.handle_key(key(KeyCode::Enter));
        assert_eq!(f.values["Keys"], "~/.ssh/id_rsa, ~/.ssh/id_ed25519");
        assert_eq!(
            f.focused_field(),
            "Keys",
            "Enter used the suggestion, focus stays"
        );
    }

    #[test]
    fn esc_cancels_and_edit_is_prefilled() {
        let mut f = filled();
        // Edited form: Esc asks first, `n` keeps editing, `y` discards.
        assert!(matches!(f.handle_key(key(KeyCode::Esc)), FormAction::None));
        assert!(f.confirming_discard());
        assert!(matches!(f.handle_key(ch('x')), FormAction::None));
        assert!(matches!(f.handle_key(ch('n')), FormAction::None));
        assert!(!f.confirming_discard());
        assert_eq!(
            f.values["Alias"],
            filled().values["Alias"],
            "keys ignored while asking"
        );
        f.handle_key(key(KeyCode::Esc));
        assert!(matches!(f.handle_key(ch('y')), FormAction::Cancel));
        // Untouched form: Esc cancels at once.
        let mut clean = ServerForm::new(ServerFormMode::Add, None);
        assert!(matches!(
            clean.handle_key(key(KeyCode::Esc)),
            FormAction::Cancel
        ));
        // Typed then removed again: not dirty.
        clean.handle_key(ch('a'));
        clean.handle_key(key(KeyCode::Backspace));
        assert!(matches!(
            clean.handle_key(key(KeyCode::Esc)),
            FormAction::Cancel
        ));
        let orig = Server {
            alias: "db".into(),
            host: "10.0.0.2".into(),
            port: 5432,
            tags: vec!["prod".into()],
            ..Default::default()
        };
        let f = ServerForm::new(ServerFormMode::Edit, Some(orig));
        assert_eq!(f.values["Port"], "5432");
        assert_eq!(f.values["Tags"], "prod");
        assert!(f.preview().contains("Port 5432"));
    }

    fn cand(path: &str, has_pub: bool) -> KeyCandidate {
        KeyCandidate::new(path, has_pub)
    }

    fn with_keys() -> ServerForm {
        ServerForm::new(ServerFormMode::Add, None).with_key_suggestions(vec![
            cand("~/.ssh/a_key", true),
            cand("~/.ssh/b_key", true),
            cand("~/.ssh/c_key", true),
        ])
    }

    fn draw(f: &ServerForm) -> String {
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
        // Form in the pane, its hints on the last row as the status bar shows them.
        term.draw(|fr| {
            let a = fr.area();
            f.render(
                fr,
                Rect {
                    height: a.height - 1,
                    ..a
                },
            );
            fr.render_widget(
                Paragraph::new(f.hint_line()),
                Rect {
                    y: a.height - 1,
                    height: 1,
                    ..a
                },
            );
        })
        .unwrap();
        let buf = term.backend().buffer().clone();
        buf.content
            .chunks(buf.area.width as usize)
            .map(|r| r.iter().map(|c| c.symbol()).collect::<String>() + "\n")
            .collect()
    }

    fn on_key(f: &mut ServerForm) {
        f.focus = 4;
        f.focus_changed();
        assert_eq!(f.focused_field(), "Keys");
    }

    #[test]
    fn up_down_move_through_every_field_including_key() {
        let mut f = with_keys();
        f.values.insert("Keys".into(), "~/.ssh/a_key".into());
        let mut seen = vec![f.focused_field()];
        for _ in 0..BASIC.len() {
            f.handle_key(key(KeyCode::Down));
            seen.push(f.focused_field());
        }
        assert_eq!(
            seen,
            ["Alias", "Host", "User", "Port", "Keys", "Tags", "Alias"]
        );
        assert!(!f.suggestions_visible());
        for _ in 0..2 {
            f.handle_key(key(KeyCode::Up));
        }
        assert_eq!(
            f.focused_field(),
            "Keys",
            "↑ wraps and stops on Key like any field"
        );
        assert!(!f.suggestions_visible(), "list never opens on focus");
        f.handle_key(key(KeyCode::Up));
        assert_eq!(f.focused_field(), "Port", "↑ leaves Key");
    }

    #[test]
    fn right_opens_full_list_enter_replaces_left_and_esc_close() {
        let mut f = with_keys();
        f.values.insert("Keys".into(), "~/.ssh/b_key".into());
        on_key(&mut f);
        assert!(!f.suggestions_visible(), "not on focus");
        f.handle_key(key(KeyCode::Right));
        assert!(f.suggestions_visible());
        assert_eq!(f.key_matches().len(), 3, "full list");
        assert_eq!(f.suggestion_index(), 1, "current key highlighted");
        // ↑/↓ choose (wrapping), focus stays on Key.
        f.handle_key(key(KeyCode::Down));
        f.handle_key(key(KeyCode::Down));
        f.handle_key(key(KeyCode::Up));
        assert_eq!(f.focused_field(), "Keys");
        assert_eq!(f.suggestion_index(), 2);
        // Enter takes it, replacing the value, and closes the list.
        f.handle_key(key(KeyCode::Enter));
        assert_eq!(f.values["Keys"], "~/.ssh/c_key");
        assert!(!f.suggestions_visible());
        // Enter on Key (list closed) opens it again; ← closes it.
        f.handle_key(key(KeyCode::Enter));
        assert!(f.suggestions_visible());
        f.handle_key(key(KeyCode::Left));
        assert!(!f.suggestions_visible());
        assert_eq!(f.values["Keys"], "~/.ssh/c_key", "← only closes");
        // Esc closes the open list; Esc with the list closed cancels the form.
        f.handle_key(ctrl('n'));
        assert!(f.suggestions_visible(), "Ctrl+N opens too");
        assert!(matches!(f.handle_key(key(KeyCode::Esc)), FormAction::None));
        assert!(!f.suggestions_visible());
        assert!(matches!(f.handle_key(key(KeyCode::Esc)), FormAction::None));
        assert!(f.confirming_discard(), "Key was changed: Esc asks first");
        assert!(matches!(f.handle_key(ch('y')), FormAction::Cancel));
    }

    #[test]
    fn typing_in_key_opens_the_filtered_list() {
        let mut f = with_keys();
        on_key(&mut f);
        typed(&mut f, "b");
        assert!(f.suggestions_visible());
        assert_eq!(f.key_matches(), vec!["~/.ssh/b_key"]);
        f.handle_key(key(KeyCode::Enter));
        assert_eq!(
            f.values["Keys"], "~/.ssh/b_key",
            "typed text replaced by the key"
        );
        // No keys yet: the list still opens, with only `+ Generate new key`.
        let mut plain = ServerForm::new(ServerFormMode::Add, None);
        on_key(&mut plain);
        plain.handle_key(key(KeyCode::Right));
        assert!(plain.suggestions_visible());
        assert!(plain.key_matches().is_empty());
        assert!(plain.on_generate_row());
        plain.handle_key(key(KeyCode::Enter));
        assert!(plain.key_gen().is_some());
        assert!(draw(&plain).contains("Generate key"));
        assert!(draw(&plain).contains("Comment"));
    }

    #[test]
    fn arrows_move_the_text_cursor_in_text_fields() {
        let mut f = ServerForm::new(ServerFormMode::Add, None);
        typed(&mut f, "web1");
        assert_eq!(f.cursor(), 4);
        f.handle_key(key(KeyCode::Left));
        f.handle_key(key(KeyCode::Left));
        typed(&mut f, "-");
        assert_eq!(f.values["Alias"], "we-b1");
        f.handle_key(key(KeyCode::Right));
        f.handle_key(key(KeyCode::Right));
        f.handle_key(key(KeyCode::Right)); // clamped at the end
        assert_eq!(f.cursor(), 5);
        f.handle_key(key(KeyCode::Home));
        f.handle_key(key(KeyCode::Delete));
        f.handle_key(key(KeyCode::End));
        f.handle_key(key(KeyCode::Backspace));
        assert_eq!(f.values["Alias"], "e-b");
        // Cursor drawn on the character under it, `_` at the end.
        f.handle_key(key(KeyCode::Home));
        assert!(draw(&f).contains("▶ Alias   e-b"));
        assert_eq!(f.focused_field(), "Alias", "←/→ never leave a text field");
        // Moving to a field puts the cursor at its end.
        f.handle_key(key(KeyCode::Down));
        typed(&mut f, "h");
        f.handle_key(key(KeyCode::Up));
        assert_eq!(f.cursor(), 3);
    }

    #[test]
    fn ctrl_u_clears_the_key_field() {
        let mut f = with_keys();
        f.values.insert("Keys".into(), "~/.ssh/b_key".into());
        on_key(&mut f);
        f.handle_key(ctrl('u'));
        assert_eq!(f.values["Keys"], "");
        assert_eq!(f.cursor(), 0);
    }

    #[test]
    fn ctrl_u_clears_every_text_field_in_edit() {
        let orig = Server {
            alias: "db".into(),
            host: "10.0.0.2".into(),
            user: "bob".into(),
            port: 2200,
            ..Default::default()
        };
        let mut f = ServerForm::new(ServerFormMode::Edit, Some(orig));
        let user = f
            .visible_fields()
            .iter()
            .position(|n| *n == "User")
            .unwrap();
        f.focus = user;
        f.focus_changed();
        f.handle_key(ctrl('u'));
        typed(&mut f, "bob2");
        assert_eq!(f.values["User"], "bob2", "Ctrl+U clears, no 'bobbob2'");
        assert_eq!(f.build_server().user, "bob2");
        for name in ["Alias", "Host", "Port"] {
            let i = f.visible_fields().iter().position(|n| *n == name).unwrap();
            f.focus = i;
            f.focus_changed();
            f.handle_key(ctrl('u'));
            assert_eq!(f.values[name], "", "{name}");
            assert_eq!(f.cursor(), 0, "{name}");
        }
    }

    #[test]
    fn key_row_shows_marker_while_list_closed_and_hints_follow() {
        let mut f = with_keys();
        on_key(&mut f);
        let s = draw(&f);
        let row = s.lines().find(|l| l.contains("▶ Key")).unwrap();
        assert!(
            row.trim_end()
                .trim_end_matches('│')
                .trim_end()
                .ends_with('›'),
            "{row}"
        );
        assert!(s.contains("→ choose key"), "{s}");
        assert!(!s.contains("change key"));
        f.handle_key(key(KeyCode::Right));
        let s = draw(&f);
        let row = s.lines().find(|l| l.contains("▶ Key")).unwrap();
        assert!(!row.contains('›'), "no marker while open: {row}");
        assert!(s.contains("↑↓ choose · Enter use · ←/Esc close"), "{s}");
        assert!(s.contains("~/.ssh/b_key"));
        // Other fields: normal hints, the Key row keeps its marker.
        f.handle_key(key(KeyCode::Esc));
        f.handle_key(key(KeyCode::Up));
        let s = draw(&f);
        assert!(
            s.contains("Ctrl+S save · Esc cancel · Ctrl+A advanced") && !s.contains("→ choose key"),
            "{s}"
        );
        assert!(s.lines().any(|l| l.contains("  Key") && l.contains('›')));
        // No keys found: `›` is still shown because `+ Generate new key` is always available.
        assert!(draw(&ServerForm::new(ServerFormMode::Add, None)).contains('›'));
    }

    #[test]
    fn open_key_gen_prefills_typed_unknown_key_and_finish_appends_to_existing_keys() {
        let mut f = with_keys();
        on_key(&mut f);
        typed(&mut f, "~/.ssh/b_key, custom_prod");
        f.handle_key(key(KeyCode::Down));
        assert!(f.on_generate_row());
        f.handle_key(key(KeyCode::Enter));
        let g = f.key_gen().expect("key gen open");
        assert_eq!(g.file, "~/.ssh/custom_prod");

        f.finish_generate("~/.ssh/custom_prod");
        assert_eq!(f.values["Keys"], "~/.ssh/b_key, ~/.ssh/custom_prod");
    }

    #[test]
    fn tab_and_shift_tab_move_even_with_the_list_open() {
        let mut f = with_keys();
        on_key(&mut f);
        f.handle_key(key(KeyCode::Right));
        assert!(f.suggestions_visible());
        f.handle_key(key(KeyCode::Tab));
        assert_eq!(f.focused_field(), "Tags");
        f.handle_key(key(KeyCode::BackTab));
        assert_eq!(f.focused_field(), "Keys");
        assert!(!f.suggestions_visible(), "coming back does not reopen it");
    }

    #[test]
    fn port_placeholder_and_edit_preview_title() {
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
        let text = |term: &mut ratatui::Terminal<ratatui::backend::TestBackend>, f: &ServerForm| {
            term.draw(|fr| f.render(fr, fr.area())).unwrap();
            let buf = term.backend().buffer().clone();
            buf.content
                .chunks(buf.area.width as usize)
                .map(|r| r.iter().map(|c| c.symbol()).collect::<String>() + "\n")
                .collect::<String>()
        };
        let add = ServerForm::new(ServerFormMode::Add, None);
        let s = text(&mut term, &add);
        assert!(s.contains("Port    22 (default)"), "{s}");
        assert!(s.contains("Preview · added to ~/.ssh/config"), "{s}");
        let edit = ServerForm::new(
            ServerFormMode::Edit,
            Some(Server {
                alias: "x".into(),
                host: "h".into(),
                ..Default::default()
            }),
        );
        let s = text(&mut term, &edit);
        assert!(s.contains("Preview · approx., comments kept"), "{s}");
    }
    fn temp_home() -> std::path::PathBuf {
        let h = crate::test_support::unique_temp_dir("form-home");
        std::fs::create_dir_all(h.join(".ssh")).unwrap();
        h
    }

    #[test]
    fn typing_a_filter_does_not_error_or_write_identityfile() {
        let home = temp_home();
        std::fs::write(home.join(".ssh/legacy_key"), "x").unwrap();
        let mut f = ServerForm::new(ServerFormMode::Add, None)
            .with_home(home.clone())
            .with_key_suggestions(vec![
                cand("~/.ssh/staging", true),
                cand("~/.ssh/legacy_key", false),
            ]);
        typed(&mut f, "web");
        f.handle_key(key(KeyCode::Tab));
        typed(&mut f, "192.168.1.200");
        on_key(&mut f);
        typed(&mut f, "leg");
        assert!(f.suggestions_visible());
        assert_eq!(f.key_matches(), vec!["~/.ssh/legacy_key"]);
        assert!(f.shown_error("Keys").is_none(), "no error while typing");
        assert!(
            !f.preview().contains("IdentityFile"),
            "preview has no half-typed path: {}",
            f.preview()
        );
        let s = draw(&f);
        assert!(s.contains("no .pub"), "{s}");
        assert!(s.contains("+ Generate new key"), "{s}");
        f.handle_key(key(KeyCode::Tab));
        let err = f.shown_error("Keys").unwrap();
        assert!(err.contains("file(s) not found: leg"), "{err}");
        assert!(err.contains("~/.ssh/legacy_key"), "{err}");
        assert!(!f.preview().contains("IdentityFile"));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn bare_name_is_tilde_ssh_when_that_file_exists() {
        let home = temp_home();
        std::fs::write(home.join(".ssh/legacy_key"), "x").unwrap();
        let mut f = ServerForm::new(ServerFormMode::Add, None)
            .with_home(home.clone())
            .with_key_suggestions(vec![cand("~/.ssh/legacy_key", false)]);
        typed(&mut f, "web");
        f.handle_key(key(KeyCode::Tab));
        typed(&mut f, "h");
        on_key(&mut f);
        typed(&mut f, "legacy_key");
        assert!(
            f.preview().contains("IdentityFile ~/.ssh/legacy_key"),
            "{}",
            f.preview()
        );
        f.handle_key(key(KeyCode::Tab));
        assert_eq!(f.values["Keys"], "~/.ssh/legacy_key");
        assert!(
            f.shown_error("Keys").is_none(),
            "{:?}",
            f.shown_error("Keys")
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn generate_row_and_g_open_the_mini_form_with_comment_and_hidden_pass() {
        let mut f = with_keys();
        typed(&mut f, "op-web");
        on_key(&mut f);
        f.handle_key(key(KeyCode::Char('g')));
        let g = f.key_gen().unwrap();
        assert_eq!(g.file, "~/.ssh/op-web_ed25519");
        assert_eq!(g.comment, "");
        assert_eq!(g.passphrase, "");
        let s = draw(&f);
        assert!(
            s.contains("Pass") && s.contains("empty = no passphrase"),
            "{s}"
        );
        f.handle_key(key(KeyCode::Esc));
        assert!(f.key_gen().is_none());
        f.handle_key(key(KeyCode::Right));
        f.handle_key(key(KeyCode::Char('g')));
        assert!(
            f.key_gen().is_some(),
            "g opens generate while the list is open"
        );
        f.handle_key(key(KeyCode::Esc));
        typed(&mut f, "a");
        f.handle_key(key(KeyCode::Char('g')));
        assert!(f.key_gen().is_none(), "g still types while filtering");
        assert_eq!(f.values["Keys"], "ag");
        let mut f = with_keys();
        on_key(&mut f);
        f.handle_key(key(KeyCode::Right));
        for _ in 0..3 {
            f.handle_key(key(KeyCode::Down));
        }
        assert!(f.on_generate_row());
        f.handle_key(key(KeyCode::Enter));
        let g = f.key_gen().unwrap();
        assert_eq!(g.file, "~/.ssh/id_ed25519");
    }

    #[test]
    fn generate_asks_before_overwrite_and_only_y_confirms() {
        let home = temp_home();
        std::fs::write(home.join(".ssh/id_ed25519"), "x").unwrap();
        let mut f = ServerForm::new(ServerFormMode::Add, None).with_home(home.clone());
        on_key(&mut f);
        f.handle_key(key(KeyCode::Char('g')));
        // Enter on File, Type, and Comment only moves on; Enter on Pass generates.
        f.handle_key(key(KeyCode::Enter));
        f.handle_key(key(KeyCode::Enter));
        f.handle_key(key(KeyCode::Enter));
        assert!(!f.key_gen().unwrap().confirm_overwrite);
        assert!(matches!(
            f.handle_key(key(KeyCode::Enter)),
            FormAction::None
        ));
        let g = f.key_gen().unwrap();
        assert!(g.confirm_overwrite);
        assert!(g.error.as_deref().unwrap().contains("exists"));
        assert!(matches!(
            f.handle_key(key(KeyCode::Enter)),
            FormAction::None
        ));
        assert!(f.key_gen().unwrap().confirm_overwrite);
        assert!(matches!(
            f.handle_key(key(KeyCode::Char('n'))),
            FormAction::None
        ));
        assert!(!f.key_gen().unwrap().confirm_overwrite);
        f.handle_key(key(KeyCode::Enter));
        assert!(matches!(
            f.handle_key(key(KeyCode::Char('y'))),
            FormAction::Generate {
                overwrite: true,
                ..
            }
        ));
        let mut f = ServerForm::new(ServerFormMode::Add, None).with_home(home.clone());
        on_key(&mut f);
        f.handle_key(key(KeyCode::Char('g')));
        f.handle_key(key(KeyCode::Tab));
        f.handle_key(key(KeyCode::Tab));
        typed(&mut f, "hi@example");
        f.handle_key(key(KeyCode::Tab));
        typed(&mut f, "secret");
        let s = draw(&f);
        assert!(!s.contains("secret"), "{s}");
        assert!(s.contains("••••••"), "{s}");
        assert!(matches!(
            f.handle_key(key(KeyCode::Enter)),
            FormAction::None
        ));
        match f.handle_key(key(KeyCode::Char('y'))) {
            FormAction::Generate {
                path,
                key_type,
                comment,
                passphrase,
                overwrite,
            } => {
                assert_eq!(path, "~/.ssh/id_ed25519");
                assert_eq!(key_type, KeyType::Ed25519);
                assert_eq!(comment, "hi@example");
                assert_eq!(passphrase, "secret");
                assert!(overwrite);
            }
            _other => panic!("expected Generate"),
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn key_type_selector_cycles_and_syncs_default_suffix() {
        let mut f = with_keys();
        typed(&mut f, "prod");
        on_key(&mut f);
        f.handle_key(key(KeyCode::Char('g')));
        assert_eq!(f.key_gen().unwrap().file, "~/.ssh/prod_ed25519");
        assert_eq!(f.key_gen().unwrap().key_type, KeyType::Ed25519);

        // Move to Type (focus 1) and cycle right -> rsa 4096 -> ecdsa p256 -> ed25519.
        f.handle_key(key(KeyCode::Tab));
        assert_eq!(f.key_gen().unwrap().focus, 1);
        f.handle_key(key(KeyCode::Right));
        assert_eq!(f.key_gen().unwrap().key_type, KeyType::Rsa4096);
        assert_eq!(f.key_gen().unwrap().file, "~/.ssh/prod_rsa");
        f.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(f.key_gen().unwrap().key_type, KeyType::EcdsaP256);
        assert_eq!(f.key_gen().unwrap().file, "~/.ssh/prod_ecdsa");
        f.handle_key(key(KeyCode::Left));
        assert_eq!(f.key_gen().unwrap().key_type, KeyType::Rsa4096);
        assert_eq!(f.key_gen().unwrap().file, "~/.ssh/prod_rsa");

        // Custom file name without default suffix stays untouched.
        f.handle_key(key(KeyCode::BackTab));
        f.handle_key(ctrl('u'));
        typed(&mut f, "~/.ssh/my_custom_key");
        f.handle_key(key(KeyCode::Tab));
        f.handle_key(key(KeyCode::Right));
        assert_eq!(f.key_gen().unwrap().key_type, KeyType::EcdsaP256);
        assert_eq!(f.key_gen().unwrap().file, "~/.ssh/my_custom_key");
    }
}
