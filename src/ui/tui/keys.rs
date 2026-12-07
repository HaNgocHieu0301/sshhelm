//! Keys screen (`K`): every private key in `~/.ssh` (same rules as the
//! form's Key list), its type, fingerprint and comment from the `.pub` only
//! (`ssh-keygen -l`), whether the agent holds it (`ssh-add -l`, compared by
//! fingerprint), and the hosts whose `IdentityFile` points at it.

use std::path::Path;
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, SystemTime};

use crate::domain::Server;
use crate::key_files::{KeyFingerprint, expand_key_path};

use super::state::AppState;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyRow {
    /// `~/.ssh/<name>` as written to `IdentityFile`.
    pub path: String,
    pub has_pub: bool,
    /// From `ssh-keygen -l` on the `.pub`; `None` without one (or unreadable).
    pub fingerprint: Option<KeyFingerprint>,
    /// Aliases using this key, sorted.
    pub hosts: Vec<String>,
    /// Fingerprint still being read in the background.
    pub loading: bool,
}

impl KeyRow {
    /// File name shown in the list.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    pub fn is_weak(&self) -> bool {
        self.fingerprint.as_ref().is_some_and(|f| f.is_weak())
    }
}

/// Agent state of one key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Agent {
    Loaded,
    NotLoaded,
    /// No fingerprint to compare (`no .pub`).
    Unknown,
    /// `ssh-add -l` found no agent.
    NoneRunning,
    /// Fingerprint or `ssh-add -l` still running.
    Checking,
}

#[derive(Debug, Default, Clone)]
pub struct KeysState {
    pub rows: Vec<KeyRow>,
    /// Index into [`KeysState::visible`].
    pub idx: usize,
    /// `/` filter on the key name.
    pub filter: String,
    /// Typing into the filter.
    pub filtering: bool,
    /// `ssh-add -l` fingerprints; `None` when no agent is running.
    pub agent: Option<Vec<String>>,
    /// `ssh-add -l` has answered (until then the agent column shows `…`).
    pub agent_checked: bool,
    /// Standalone generate-key modal opened from `g` on the Keys screen.
    pub key_gen: Option<crate::ui::server_form::KeyGen>,
}

/// How long opening Keys waits for fingerprints before drawing without them.
pub const KEY_INFO_WAIT: Duration = Duration::from_millis(150);

/// Result of the background `ssh-keygen -l` / `ssh-add -l` run for Keys.
#[derive(Debug)]
pub struct KeyInfo {
    /// Key path, `.pub` modification time, fingerprint.
    pub fingerprints: Vec<(String, Option<SystemTime>, Option<KeyFingerprint>)>,
    pub agent: Option<Vec<String>>,
}

impl KeysState {
    /// Lists keys now (stat only) and selects `select` when it is listed.
    /// Fingerprints missing from the cache and the agent state come from a
    /// background thread; this waits [`KEY_INFO_WAIT`] for them, then lets
    /// the event loop apply them when they arrive.
    pub fn load(app: &mut AppState, select: Option<&str>) -> Self {
        let home = app.home.clone();
        let mut misses = Vec::new();
        let rows: Vec<KeyRow> = app
            .service
            .key_candidates()
            .into_iter()
            .map(|k| {
                let mut loading = false;
                let fingerprint = if k.has_pub {
                    let stamp = app.service.key_stamp(&k.path);
                    match app.key_cache.get(&k.path) {
                        Some((s, f)) if *s == stamp => f.clone(),
                        _ => {
                            misses.push((k.path.clone(), stamp));
                            loading = true;
                            None
                        }
                    }
                } else {
                    None
                };
                KeyRow {
                    fingerprint,
                    loading,
                    hosts: hosts_using(&k.path, &app.all_servers, home.as_deref()),
                    path: k.path,
                    has_pub: k.has_pub,
                }
            })
            .collect();
        let idx = select
            .and_then(|p| rows.iter().position(|r| r.path == p))
            .unwrap_or(0);
        let mut state = Self {
            rows,
            idx,
            ..Default::default()
        };

        let (tx, rx) = mpsc::channel();
        let svc = Arc::clone(&app.service);
        thread::spawn(move || {
            let fingerprints = misses
                .into_iter()
                .map(|(path, stamp)| {
                    let f = svc.key_fingerprint(&path);
                    (path, stamp, f)
                })
                .collect();
            let agent = svc.agent_fingerprints();
            let _ = tx.send(KeyInfo {
                fingerprints,
                agent,
            });
        });
        match rx.recv_timeout(KEY_INFO_WAIT) {
            Ok(info) => app.apply_key_info(&mut state, info),
            Err(_) => app.keys_pending = Some(rx),
        }
        state
    }

    /// Fills fingerprints and the agent state from a finished [`KeyInfo`].
    pub fn apply(&mut self, info: &KeyInfo) {
        for (path, _, f) in &info.fingerprints {
            if let Some(r) = self.rows.iter_mut().find(|r| &r.path == path) {
                r.fingerprint = f.clone();
                r.loading = false;
            }
        }
        self.agent = info.agent.clone();
        self.agent_checked = true;
    }

    /// Rows matching the filter (case-insensitive substring of the name).
    pub fn visible(&self) -> Vec<&KeyRow> {
        let f = self.filter.to_lowercase();
        self.rows
            .iter()
            .filter(|r| f.is_empty() || r.name().to_lowercase().contains(&f))
            .collect()
    }

    pub fn selected(&self) -> Option<&KeyRow> {
        self.visible().get(self.idx).copied()
    }

    pub fn move_by(&mut self, delta: isize) {
        let n = self.visible().len();
        if n == 0 {
            self.idx = 0;
            return;
        }
        self.idx = (self.idx as isize + delta).clamp(0, n as isize - 1) as usize;
    }

    pub fn select_last(&mut self) {
        self.idx = self.visible().len().saturating_sub(1);
    }

    pub fn agent_state(&self, row: &KeyRow) -> Agent {
        if !self.agent_checked || row.loading {
            return Agent::Checking;
        }
        let Some(agent) = &self.agent else {
            return Agent::NoneRunning;
        };
        match &row.fingerprint {
            Some(f) if agent.contains(&f.hash) => Agent::Loaded,
            Some(_) => Agent::NotLoaded,
            None => Agent::Unknown,
        }
    }
}

/// Aliases whose `IdentityFile` is `key` (`~/` expanded on both sides).
pub fn hosts_using(key: &str, servers: &[Server], home: Option<&Path>) -> Vec<String> {
    let want = expand_key_path(key, home);
    let mut out: Vec<String> = servers
        .iter()
        .filter(|s| {
            s.identity_files
                .iter()
                .any(|f| expand_key_path(f, home) == want)
        })
        .map(|s| s.alias.clone())
        .collect();
    out.sort();
    out.dedup();
    out
}

/// Alias suggested from a key file name: drop `id_` and `_ed25519` / `_rsa` /
/// `_ecdsa` / `_dsa` / `.pem`. Default names (`id_ed25519`, `id_rsa`, …) and
/// aliases already in use give `None`.
pub fn alias_from_key_name(name: &str, servers: &[Server]) -> Option<String> {
    let mut a = name.strip_prefix("id_").unwrap_or(name);
    for suffix in ["_ed25519", "_rsa", "_ecdsa", "_dsa", ".pem"] {
        if let Some(rest) = a.strip_suffix(suffix) {
            a = rest;
            break;
        }
    }
    let is_default = name.starts_with("id_")
        && ["ed25519", "rsa", "ecdsa", "dsa", "ed25519_sk", "ecdsa_sk"].contains(&a);
    if a.is_empty() || is_default || servers.iter().any(|s| s.alias == a) {
        return None;
    }
    Some(a.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(alias: &str, keys: &[&str]) -> Server {
        Server {
            alias: alias.into(),
            identity_files: keys.iter().map(|k| k.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn hosts_match_by_expanded_path() {
        let servers = [
            mk("b", &["~/.ssh/id_ed25519"]),
            mk("a", &["/home/u/.ssh/id_ed25519", "~/.ssh/other"]),
            mk("c", &["~/.ssh/other"]),
            mk("d", &[]),
        ];
        let home = Some(Path::new("/home/u"));
        assert_eq!(hosts_using("~/.ssh/id_ed25519", &servers, home), ["a", "b"]);
        assert!(hosts_using("~/.ssh/none", &servers, home).is_empty());
    }

    #[test]
    fn alias_from_key_name_strips_prefix_and_type() {
        let servers = [mk("taken", &[])];
        let a = |n: &str| alias_from_key_name(n, &servers);
        assert_eq!(a("web-01_ed25519").as_deref(), Some("web-01"));
        assert_eq!(a("id_gitlab_rsa").as_deref(), Some("gitlab"));
        assert_eq!(a("staging.pem").as_deref(), Some("staging"));
        assert_eq!(a("buildbox").as_deref(), Some("buildbox"));
        assert_eq!(a("id_ed25519"), None);
        assert_eq!(a("id_rsa"), None);
        assert_eq!(a("taken_ed25519"), None);
    }
}
