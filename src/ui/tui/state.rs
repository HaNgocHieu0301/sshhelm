//! Application state shared by input handlers and renderers.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

use ratatui::style::Color;
use ratatui::widgets::ListState;

use crate::domain::{ConfigFileInfo, Server};
use crate::key_files::KeyFingerprint;
use crate::ports::{AppResult, ServerService};
use crate::ui::server_form::{ServerForm, ServerFormMode};
use crate::ui::sort::{SortMode, sort_servers_for_ui};
use crate::ui::tree::{Group, GroupKey, Row, Tree};
use crate::ui::ui_state::UiState;

use super::background::BgMsg;
use super::help::HelpState;
use super::keys::{KeyInfo, KeysState};
use super::palette::Palette;
use super::ping::{self, PingBook, PingStatus};
use super::ssh_error::{self, SshErrorInfo, SshVerdict};
use super::theme::{ERR, OK};

/// How long a temporary status-line message stays visible.
const STATUS_TTL: Duration = Duration::from_secs(2);
/// How long a queued notice (startup migration, config warnings) stays visible.
pub const NOTICE_TTL: Duration = Duration::from_secs(5);

/// Which screen or modal currently receives keys.
pub enum ScreenMode {
    Main,
    Search,
    DeleteConfirm(Server),
    EditTags {
        server: Server,
        input: String,
    },
    PortForward(PortForwardForm),
    ServerForm(Box<ServerForm>),
    ErrorModal(String),
    /// "This is a PROD host" dialog shown before `action` runs on `server`.
    ConfirmProd {
        server: Server,
        action: ProdAction,
    },
    /// Command palette (`:`).
    Palette(Palette),
    /// Key help (`?`).
    Help(HelpState),
    /// Ssh exited with 255 (could not connect).
    SshError(SshErrorInfo),
    /// Keys screen (`K`).
    Keys(KeysState),
}

/// What waits for the PROD confirmation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProdAction {
    /// `ssh <alias>`.
    Ssh,
    /// Port forward + interactive ssh (`ssh <args> <alias>`).
    SshWithArgs(Vec<String>),
    /// Background port forward (`ssh -N <args> <alias>`).
    StartForward(Vec<String>),
    /// Open the edit form.
    Edit,
}

impl ProdAction {
    /// Verb shown in the dialog.
    pub fn verb(&self) -> &'static str {
        match self {
            ProdAction::Ssh | ProdAction::SshWithArgs(_) => "Connect to",
            ProdAction::StartForward(_) => "Start port forwarding to",
            ProdAction::Edit => "Edit",
        }
    }
}

/// State of the port-forwarding modal (`f`).
pub struct PortForwardForm {
    pub server: Server,
    /// 0 = Local, 1 = Remote, 2 = Dynamic.
    pub ft_idx: usize,
    /// 0 = Only forward, 1 = Forward + SSH.
    pub mode_idx: usize,
    /// Focused row: 0 type, 1 port, 2 host, 3 host port, 4 bind address, 5 mode.
    pub field_idx: usize,
    pub port: String,
    pub host: String,
    pub host_port: String,
    pub bind_addr: String,
}

impl PortForwardForm {
    pub fn new(server: Server) -> Self {
        Self {
            server,
            ft_idx: 0,
            mode_idx: 0,
            field_idx: 0,
            port: String::new(),
            host: "localhost".to_string(),
            host_port: String::new(),
            bind_addr: String::new(),
        }
    }
}

pub struct AppState {
    pub service: Arc<dyn ServerService>,
    pub version: String,
    /// Every host of the last load from disk, unfiltered.
    pub all_servers: Vec<Server>,
    /// Hosts matching the current search, in sort order.
    pub servers: Vec<Server>,
    /// Hosts in the config without the search filter (header count).
    pub total_hosts: usize,
    /// Files of the last load, main config first.
    pub config_files: Vec<ConfigFileInfo>,
    /// Left-pane tree; `list_state` selects a row of `tree.rows`.
    pub tree: Tree,
    pub list_state: ListState,
    pub search_query: String,
    pub sort_mode: SortMode,
    pub mode: ScreenMode,
    pub status_override: Option<(String, Color, Instant)>,
    /// Notices shown one after another once the current status expires.
    pub notices: VecDeque<(String, Color)>,
    /// Home directory, used to print paths as `~/...`.
    pub home: Option<PathBuf>,
    /// Set when the add form was opened from the Keys screen: closing the form
    /// goes back there, on this key (empty: on the key the form ends with).
    pub keys_return: Option<String>,
    /// Tree row selected when Keys was opened; restored when Keys closes.
    pub keys_anchor: Option<(Option<SelectionKey>, Option<usize>)>,
    /// Where the tree view mode is remembered; `None` = do not persist.
    pub ui_state_path: Option<PathBuf>,
    /// Last ping result per host and the background sweep schedule.
    pub pings: PingBook,
    /// Fingerprints by key path, with the `.pub` modification time they were read at.
    pub key_cache: HashMap<String, (Option<SystemTime>, Option<KeyFingerprint>)>,
    /// Keys screen info still being read in the background.
    pub keys_pending: Option<mpsc::Receiver<KeyInfo>>,
    pub bg_tx: mpsc::Sender<BgMsg>,
    bg_rx: mpsc::Receiver<BgMsg>,
}

/// What is selected, independent of row positions (survives rebuilds).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionKey {
    Group(GroupKey),
    Host {
        group: Option<GroupKey>,
        alias: String,
    },
}

impl AppState {
    pub fn new(service: Arc<dyn ServerService>, version: String, _commit: String) -> Self {
        let (bg_tx, bg_rx) = mpsc::channel();
        Self {
            service,
            version,
            all_servers: Vec::new(),
            servers: Vec::new(),
            total_hosts: 0,
            config_files: Vec::new(),
            tree: Tree::default(),
            list_state: ListState::default(),
            search_query: String::new(),
            sort_mode: SortMode::ByAliasAsc,
            mode: ScreenMode::Main,
            status_override: None,
            notices: VecDeque::new(),
            keys_return: None,
            keys_anchor: None,
            home: std::env::var_os("HOME")
                .filter(|h| !h.is_empty())
                .map(PathBuf::from),
            ui_state_path: None,
            pings: PingBook::default(),
            key_cache: HashMap::new(),
            keys_pending: None,
            bg_tx,
            bg_rx,
        }
    }

    /// Applies every message the background threads sent since the last frame;
    /// `true` when something was applied (the screen needs a redraw).
    pub fn drain_background(&mut self) -> bool {
        let mut changed = false;
        if let Some(rx) = &self.keys_pending {
            match rx.try_recv() {
                Ok(info) => {
                    changed = true;
                    self.keys_pending = None;
                    let mut keys = match &mut self.mode {
                        ScreenMode::Keys(k) => Some(std::mem::take(k)),
                        ScreenMode::Help(h) => h.keys.take(),
                        _ => None,
                    };
                    if let Some(k) = keys.as_mut() {
                        self.apply_key_info(k, info);
                    } else {
                        self.cache_key_info(&info);
                    }
                    match (&mut self.mode, keys) {
                        (ScreenMode::Keys(k), Some(new)) => *k = new,
                        (ScreenMode::Help(h), Some(new)) => h.keys = Some(new),
                        _ => {}
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => self.keys_pending = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        while let Ok(msg) = self.bg_rx.try_recv() {
            changed = true;
            match msg {
                BgMsg::Status(text, color) => {
                    self.set_status_temp(text, color);
                }
                BgMsg::Refreshed(servers, prev_idx) => {
                    let count = servers.len();
                    let keep = self.selection_key();
                    self.all_servers = servers;
                    self.config_files = self.service.config_files();
                    self.apply_filter();
                    if !self.restore_selection(keep.as_ref()) {
                        self.select_row_clamped(prev_idx);
                    }
                    self.set_status_temp(format!("Refreshed {count} servers"), OK);
                }
                BgMsg::Ping {
                    alias,
                    status,
                    announce,
                } => {
                    if announce {
                        let (text, color) = match &status {
                            PingStatus::Up(d) => {
                                (format!("Ping {alias}: up {}", ping::format_latency(*d)), OK)
                            }
                            PingStatus::Down(e) if e.is_empty() => {
                                (format!("Ping {alias}: down"), super::theme::ERR)
                            }
                            PingStatus::Down(e) => {
                                (format!("Ping {alias}: down ({e})"), super::theme::ERR)
                            }
                            PingStatus::Pending => (String::new(), OK),
                        };
                        if !text.is_empty() {
                            self.set_status_temp(text, color);
                        }
                    }
                    self.pings.set(&alias, status);
                }
                BgMsg::SweepDone => self.pings.sweep_finished(Instant::now()),
            }
        }
        changed
    }

    /// Clears the temporary status message once it has expired, then shows the
    /// next queued notice, if any; `true` when the status line changed.
    pub fn expire_status(&mut self) -> bool {
        let mut changed = false;
        if let Some((_, _, expires_at)) = self.status_override
            && Instant::now() >= expires_at
        {
            self.status_override = None;
            changed = true;
        }
        if self.status_override.is_none()
            && let Some((msg, color)) = self.notices.pop_front()
        {
            self.status_override = Some((msg, color, Instant::now() + NOTICE_TTL));
            changed = true;
        }
        changed
    }

    /// Shows how an interactive ssh ended: popup on 255, status line on other
    /// non-zero codes, nothing on 0.
    pub fn after_ssh(
        &mut self,
        alias: &str,
        args: Option<Vec<String>>,
        result: Result<crate::ports::SshExit, String>,
    ) {
        match result {
            Err(e) => self.set_status_temp(format!("ssh {alias}: {e}"), super::theme::ERR),
            Ok(exit) => match ssh_error::classify(alias, args, &exit) {
                SshVerdict::Ok => {}
                SshVerdict::ConnectError(info) => self.mode = ScreenMode::SshError(info),
                SshVerdict::Status(msg) => self.set_status_temp(msg, super::theme::WARN),
            },
        }
    }

    /// Starts a background sweep when one is due (called every frame).
    /// Starts a sweep when one is due; `true` when it did.
    pub fn tick_ping(&mut self) -> bool {
        let due = self.pings.sweep_due(Instant::now());
        if due {
            self.start_ping_sweep();
        }
        due
    }

    /// Pings every host that is not behind a jump host, in the background.
    /// Hosts keep their last result on screen until the new one arrives.
    pub fn start_ping_sweep(&mut self) {
        if self.pings.sweeping() {
            return;
        }
        let targets = self.sweep_order();
        for s in &targets {
            if self.pings.get(&s.alias).is_none() {
                self.pings.mark_pending(&s.alias);
            }
        }
        self.pings.sweep_started();
        ping::spawn_sweep(Arc::clone(&self.service), self.bg_tx.clone(), targets);
    }

    /// Pings one host now (`g`), showing `…` until the answer comes back.
    pub fn ping_now(&mut self, srv: Server) {
        self.pings.mark_pending(&srv.alias);
        self.set_status_temp(format!("Pinging {}…", srv.alias), OK);
        ping::spawn_ping(Arc::clone(&self.service), self.bg_tx.clone(), srv);
    }

    /// Queues a longer-lived status-line notice.
    pub fn push_notice(&mut self, msg: String, color: Color) {
        self.notices.push_back((msg, color));
    }

    /// Queues the non-fatal problems of the last config load.
    pub fn push_config_warnings(&mut self) {
        for w in self.service.config_warnings() {
            self.push_notice(format!("⚠ {w}"), super::theme::ERR);
        }
    }

    /// Reloads and keeps `alias` selected when it still exists.
    pub fn refresh_and_select(&mut self, alias: &str) {
        let group = self.selected_group_key();
        self.refresh_servers();
        let key = SelectionKey::Host {
            group,
            alias: alias.to_string(),
        };
        self.restore_selection(Some(&key));
    }

    pub fn set_status_temp(&mut self, msg: String, color: Color) {
        self.status_override = Some((msg, color, Instant::now() + STATUS_TTL));
    }

    /// Reloads the hosts from disk, then applies search and sort, keeping the
    /// selection on the same host / group when it is still visible.
    pub fn refresh_servers(&mut self) {
        let keep = self.selection_key();
        if let Ok(all) = self.service.list_servers("") {
            self.all_servers = all;
            self.config_files = self.service.config_files();
            self.apply_filter();
            if !self.restore_selection(keep.as_ref()) {
                self.select_first_host();
            }
        }
    }

    /// Search and sort over the hosts already loaded (no disk access), keeping
    /// the selection when it is still visible.
    pub fn refilter(&mut self) {
        let keep = self.selection_key();
        self.apply_filter();
        if !self.restore_selection(keep.as_ref()) {
            self.select_first_host();
        }
    }

    fn apply_filter(&mut self) {
        let mut servers = if self.search_query.trim().is_empty() {
            self.all_servers.clone()
        } else {
            crate::ssh_config_file::crud::filter_servers(&self.all_servers, &self.search_query)
        };
        sort_servers_for_ui(&mut servers, self.sort_mode);
        self.servers = servers;
        self.total_hosts = self.all_servers.len();
        self.rebuild_tree();
    }

    /// Hosts for a background sweep: the rows on screen first, then the rest of
    /// the tree, then hosts in folded groups or hidden by the search.
    fn sweep_order(&self) -> Vec<Server> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        let rows = &self.tree.rows;
        let start = self.list_state.offset().min(rows.len());
        let tree_hosts = rows[start..]
            .iter()
            .chain(&rows[..start])
            .filter_map(|r| match *r {
                Row::Host { server, .. } => self.servers.get(server),
                Row::Group(_) => None,
            });
        for s in tree_hosts.chain(self.all_servers.iter()) {
            if !ping::skipped_by_sweep(s) && seen.insert(s.alias.clone()) {
                out.push(s.clone());
            }
        }
        out
    }

    /// Rebuilds the tree rows from `servers` (no reload).
    pub fn rebuild_tree(&mut self) {
        let searching = !self.search_query.trim().is_empty();
        self.tree.rebuild(
            &self.servers,
            &self.config_files,
            self.home.as_deref(),
            searching,
        );
    }

    /// Switches tag / file view, remembers it, keeps the selected host.
    pub fn toggle_view(&mut self) {
        let keep = self.selection_key();
        self.tree.mode = self.tree.mode.toggle();
        self.rebuild_tree();
        // Group keys differ between views: keep the host, else the first host.
        let host_only = match keep {
            Some(SelectionKey::Host { alias, .. }) => {
                Some(SelectionKey::Host { group: None, alias })
            }
            _ => None,
        };
        if !self.restore_selection(host_only.as_ref()) {
            self.select_first_host();
        }
        if let Some(path) = &self.ui_state_path {
            let state = UiState {
                view: self.tree.mode,
            };
            if let Err(e) = state.save(path) {
                tracing::warn!("cannot save ui state: {e}");
            }
        }
    }

    /// Add / edit form, with `IdentityFile` suggestions from `~/.ssh` (stat only).
    pub fn server_form(&mut self, mode: ServerFormMode, original: Option<Server>) -> ScreenMode {
        self.status_override = None;
        let mut form = ServerForm::new(mode, original)
            .with_key_suggestions(self.service.key_candidates())
            .with_indent(self.service.config_indent());
        form.set_home(self.home.clone());
        ScreenMode::ServerForm(Box::new(form))
    }

    /// After `ssh-add <key>`: back to the Keys screen on that key, agent column
    /// refreshed, result on the status bar.
    pub fn after_ssh_add(&mut self, key: &str, result: AppResult<i32>) {
        let name = key.rsplit('/').next().unwrap_or(key).to_string();
        match result {
            Ok(0) => self.set_status_temp(format!("{name} added to agent"), OK),
            Ok(code) => self.set_status_temp(format!("ssh-add {name}: exit code {code}"), ERR),
            Err(e) => self.set_status_temp(e, ERR),
        }
        self.mode = ScreenMode::Keys(KeysState::load(self, Some(key)));
    }

    pub fn apply_key_info(&mut self, keys: &mut KeysState, info: KeyInfo) {
        self.cache_key_info(&info);
        keys.apply(&info);
    }

    fn cache_key_info(&mut self, info: &KeyInfo) {
        for (path, stamp, f) in &info.fingerprints {
            self.key_cache.insert(path.clone(), (*stamp, f.clone()));
        }
    }

    /// The Keys screen shown (also under the help opened from it).
    pub fn keys_view(&self) -> Option<&KeysState> {
        match &self.mode {
            ScreenMode::Keys(k) => Some(k),
            ScreenMode::Help(h) => h.keys.as_ref(),
            _ => None,
        }
    }

    pub fn selected_row(&self) -> Option<Row> {
        self.list_state
            .selected()
            .and_then(|i| self.tree.rows.get(i))
            .copied()
    }

    pub fn selected_server(&self) -> Option<Server> {
        match self.selected_row()? {
            Row::Host { server, .. } => self.servers.get(server).cloned(),
            Row::Group(_) => None,
        }
    }

    /// Group of the selected row (the group header itself or the host's group).
    pub fn selected_group(&self) -> Option<&Group> {
        self.selected_row()
            .and_then(|r| self.tree.groups.get(r.group()))
    }

    fn selected_group_key(&self) -> Option<GroupKey> {
        self.selected_group().map(|g| g.key.clone())
    }

    pub fn selection_key(&self) -> Option<SelectionKey> {
        match self.selected_row()? {
            Row::Group(g) => Some(SelectionKey::Group(self.tree.groups[g].key.clone())),
            Row::Host { group, server } => Some(SelectionKey::Host {
                group: Some(self.tree.groups[group].key.clone()),
                alias: self.servers.get(server)?.alias.clone(),
            }),
        }
    }

    /// Selects the row matching `key`; returns false when it is not visible.
    pub fn restore_selection(&mut self, key: Option<&SelectionKey>) -> bool {
        let row = match key {
            Some(SelectionKey::Group(k)) => self.tree.find_group_row(k),
            Some(SelectionKey::Host { group, alias }) => self
                .servers
                .iter()
                .position(|s| &s.alias == alias)
                .and_then(|idx| self.tree.find_host_row(group.as_ref(), idx)),
            None => None,
        };
        if row.is_some() {
            self.list_state.select(row);
        }
        row.is_some()
    }

    /// First host row, else the first row, else nothing.
    pub fn select_first_host(&mut self) {
        let row = self
            .tree
            .first_host_row()
            .or_else(|| (!self.tree.rows.is_empty()).then_some(0));
        self.list_state.select(row);
    }

    pub fn select_row_clamped(&mut self, idx: usize) {
        if self.tree.rows.is_empty() {
            self.list_state.select(None);
        } else {
            self.list_state
                .select(Some(idx.min(self.tree.rows.len() - 1)));
        }
    }

    /// Opens or closes the group of the selected row; the selection moves to
    /// the group header when it closes.
    pub fn set_group_expanded(&mut self, expanded: bool) {
        let Some(row) = self.selected_row() else {
            return;
        };
        let g = row.group();
        let key = self.tree.groups[g].key.clone();
        self.tree.set_expanded(g, expanded);
        self.rebuild_tree();
        let sel = if expanded {
            self.selection_key_for(row)
        } else {
            Some(SelectionKey::Group(key))
        };
        self.restore_selection(sel.as_ref());
    }

    fn selection_key_for(&self, row: Row) -> Option<SelectionKey> {
        match row {
            Row::Group(g) => Some(SelectionKey::Group(self.tree.groups.get(g)?.key.clone())),
            Row::Host { group, server } => Some(SelectionKey::Host {
                group: Some(self.tree.groups.get(group)?.key.clone()),
                alias: self.servers.get(server)?.alias.clone(),
            }),
        }
    }

    /// Remembers the tree row before opening Keys.
    pub fn open_keys(&mut self) -> ScreenMode {
        self.keys_anchor = Some((self.selection_key(), self.list_state.selected()));
        ScreenMode::Keys(KeysState::load(self, None))
    }

    /// Back from Keys to the tree, on the row selected before `K`
    /// (even when a host was created from a key meanwhile).
    pub fn close_keys(&mut self) -> ScreenMode {
        if let Some((key, idx)) = self.keys_anchor.take()
            && !self.restore_selection(key.as_ref())
            && let Some(i) = idx
        {
            self.select_row_clamped(i);
        }
        ScreenMode::Main
    }

    /// Selects `alias` (first row showing it). Returns false if not visible.
    #[cfg(test)]
    pub fn select_alias(&mut self, alias: &str) -> bool {
        let key = SelectionKey::Host {
            group: None,
            alias: alias.to_string(),
        };
        self.restore_selection(Some(&key))
    }
}
