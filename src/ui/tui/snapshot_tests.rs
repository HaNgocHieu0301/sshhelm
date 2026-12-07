//! Snapshot test of the main TUI flow with an in-memory service.
//!
//! Expected output: `tests/fixtures/tui/main_flow*.snap`. After an intended UI
//! change, run `UPDATE_SNAPSHOTS=1 cargo test --lib snapshot` and review the diff.

use ratatui::backend::CrosstermBackend;
use ratatui::layout::Rect;
use ratatui::{Terminal, TerminalOptions, Viewport};

use super::input::{self, Effect};
use super::render;
use super::state::AppState;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;

use crate::domain::Server;
use crate::ports::{AppResult, ServerService};

/// In-memory service: no files, no network, no ssh.
pub(super) struct FakeService {
    pub(super) servers: Mutex<Vec<Server>>,
    pub(super) keys: Mutex<Vec<crate::key_files::KeyCandidate>>,
    /// `ssh-keygen -l` runs so far, and how long each one takes.
    pub(super) fingerprint_calls: std::sync::atomic::AtomicUsize,
    pub(super) fingerprint_delay: Mutex<Duration>,
}

impl FakeService {
    pub(super) fn new() -> Self {
        let mk = |alias: &str, host: &str, user: &str, port: i32, tags: &[&str]| Server {
            alias: alias.into(),
            aliases: vec![alias.into()],
            host: host.into(),
            user: user.into(),
            port,
            tags: tags.iter().map(|t| t.to_string()).collect(),
            identity_files: vec!["~/.ssh/id_ed25519".into()],
            ..Default::default()
        };
        let mut web = mk("web-01", "10.0.0.1", "deploy", 22, &["prod", "web", "eu"]);
        web.proxy_jump = "bastion".into();
        web.local_forward = vec!["8080:localhost:80".into()];
        Self {
            servers: Mutex::new(vec![
                mk("bastion", "1.2.3.4", "ops", 22, &[]),
                web,
                mk("db-01", "10.0.0.2", "postgres", 5432, &["prod", "db"]),
                mk("dev-box", "192.168.1.5", "me", 0, &["dev"]),
            ]),
            keys: Mutex::new(vec![
                crate::key_files::KeyCandidate::new("~/.ssh/id_ed25519", true),
                crate::key_files::KeyCandidate::new("~/.ssh/work_rsa", true),
            ]),
            fingerprint_calls: Default::default(),
            fingerprint_delay: Mutex::new(Duration::ZERO),
        }
    }
}

impl ServerService for FakeService {
    fn list_servers(&self, query: &str) -> AppResult<Vec<Server>> {
        let all = self.servers.lock().unwrap().clone();
        Ok(if query.is_empty() {
            all
        } else {
            crate::ssh_config_file::crud::filter_servers(&all, query)
        })
    }
    fn update_server(&self, server: &Server, new_server: &Server) -> AppResult<()> {
        let mut v = self.servers.lock().unwrap();
        if let Some(s) = v.iter_mut().find(|s| s.alias == server.alias) {
            *s = new_server.clone();
        }
        Ok(())
    }
    fn add_server(&self, server: &Server) -> AppResult<()> {
        let mut v = self.servers.lock().unwrap();
        if v.iter().any(|s| s.alias == server.alias) {
            return Err(format!(
                "server with alias '{}' already exists",
                server.alias
            ));
        }
        v.push(server.clone());
        Ok(())
    }
    fn delete_server(&self, server: &Server) -> AppResult<()> {
        self.servers
            .lock()
            .unwrap()
            .retain(|s| s.alias != server.alias);
        Ok(())
    }
    fn set_pinned(&self, _alias: &str, _pinned: bool) -> AppResult<()> {
        Ok(())
    }
    fn ssh(&self, _alias: &str) -> AppResult<crate::ports::SshExit> {
        unreachable!("test must not ssh")
    }
    fn ssh_with_args(
        &self,
        _alias: &str,
        _extra_args: &[String],
    ) -> AppResult<crate::ports::SshExit> {
        unreachable!("test must not ssh")
    }
    fn start_forward(&self, _alias: &str, _extra_args: &[String]) -> AppResult<u32> {
        // Reached from a background thread by the script ("start forward"); the
        // test never drains background messages, so the result does not show.
        Ok(4242)
    }
    fn stop_forwarding(&self, _alias: &str) -> AppResult<()> {
        Ok(())
    }
    fn key_candidates(&self) -> Vec<crate::key_files::KeyCandidate> {
        self.keys.lock().unwrap().clone()
    }

    fn agent_fingerprints(&self) -> Option<Vec<String>> {
        Some(vec![
            "SHA256:fakeEd25519fingerprint0000000000000000000".into(),
        ])
    }

    fn key_fingerprint(&self, key_path: &str) -> Option<crate::key_files::KeyFingerprint> {
        self.fingerprint_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        std::thread::sleep(*self.fingerprint_delay.lock().unwrap());
        let (kind, bits, hash) = match key_path {
            "~/.ssh/id_ed25519" => (
                "ED25519",
                256,
                "SHA256:fakeEd25519fingerprint0000000000000000000",
            ),
            "~/.ssh/work_rsa" => (
                "RSA",
                3072,
                "SHA256:fakeRsaFingerprint11111111111111111111111",
            ),
            "~/.ssh/old_rsa" => (
                "RSA",
                1024,
                "SHA256:fakeOldRsa2222222222222222222222222222222",
            ),
            _ => return None,
        };
        Some(crate::key_files::KeyFingerprint {
            kind: kind.into(),
            bits,
            hash: hash.into(),
            comment: "test@sshhelm".into(),
        })
    }

    fn generate_key(
        &self,
        path: &std::path::Path,
        _key_type: crate::key_files::KeyType,
        comment: &str,
        _passphrase: &str,
        overwrite: bool,
    ) -> AppResult<()> {
        // Dummy pair only, never `ssh-keygen`, and never inside the real `~/.ssh`.
        if let Some(home) = crate::key_files::home_dir() {
            let ssh = home.join(".ssh");
            if path.starts_with(&ssh) {
                return Err("test service refuses to write into ~/.ssh".into());
            }
        }
        let pub_path = crate::key_files::pub_path_for(path);
        if (path.exists() || pub_path.exists()) && !overwrite {
            return Err("already exists".into());
        }
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
            && !parent.is_dir()
        {
            return Err(format!("{} does not exist", parent.display()));
        }
        std::fs::write(
            path,
            "test-placeholder-not-a-key
",
        )
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        std::fs::write(
            &pub_path,
            format!(
                "ssh-ed25519 AAAA test {comment}
"
            ),
        )
        .map_err(|e| format!("cannot write {}: {e}", pub_path.display()))?;
        Ok(())
    }
    fn is_forwarding(&self, alias: &str) -> bool {
        alias == "db-01"
    }
    /// Fixed answers, no network: bastion 18ms, db-01 150ms (slow),
    /// dev-box refused, web-01 (behind a jump host) timeout.
    fn ping(&self, server: &Server, _timeout: Duration) -> (bool, Duration, Option<String>) {
        match server.alias.as_str() {
            "bastion" => (true, Duration::from_millis(18), None),
            "db-01" => (true, Duration::from_millis(150), None),
            "dev-box" => (false, Duration::ZERO, Some("connection refused".into())),
            _ => (false, Duration::ZERO, Some("timeout".into())),
        }
    }
}

fn fake_service() -> Arc<dyn ServerService> {
    Arc::new(FakeService::new())
}

pub(super) fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

pub(super) fn ctrl(c: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
}

pub(super) fn ch(c: char) -> KeyEvent {
    key(KeyCode::Char(c))
}

/// Key script covering navigation, sort, search, tags, port-forward validation,
/// delete (cancel then confirm), and the add form. Never triggers ssh / ping / clipboard.
fn script() -> Vec<(&'static str, KeyEvent)> {
    vec![
        ("down", ch('j')),
        ("down", key(KeyCode::Down)),
        ("up", ch('k')),
        ("up wrap", key(KeyCode::Up)),
        ("up wrap", key(KeyCode::Up)),
        ("sort field", ch('s')),
        ("sort reverse", ch('S')),
        ("search", ch('/')),
        ("type d", ch('d')),
        ("type e", ch('e')),
        ("backspace", key(KeyCode::Backspace)),
        ("leave search", key(KeyCode::Esc)),
        ("tags", ch('t')),
        ("type ,", ch(',')),
        ("type x", ch('x')),
        ("save tags", key(KeyCode::Enter)),
        ("forward", ch('f')),
        ("type right", key(KeyCode::Right)),
        ("type left", key(KeyCode::Left)),
        ("field port", key(KeyCode::Tab)),
        ("type 8", ch('8')),
        ("type a", ch('a')),
        ("bad port", key(KeyCode::Enter)),
        ("backspace", key(KeyCode::Backspace)),
        ("field host", key(KeyCode::Tab)),
        ("type !", ch('!')),
        // "localhost!" is refused; the modal stays open with the error.
        ("bad host", key(KeyCode::Enter)),
        ("backspace", key(KeyCode::Backspace)),
        // An empty host port is refused too.
        ("no host port", key(KeyCode::Enter)),
        ("field host port", key(KeyCode::Tab)),
        ("type 2", ch('2')),
        ("type 2", ch('2')),
        // Starts a (fake) background forward once db-01 (prod) is confirmed.
        ("start forward", key(KeyCode::Enter)),
        // db-01 is tagged prod: the forward waits for the PROD dialog.
        ("confirm prod", ch('y')),
        ("field mode", key(KeyCode::BackTab)),
        ("field mode", key(KeyCode::Up)),
        ("mode toggle", key(KeyCode::Right)),
        ("cancel forward", key(KeyCode::Esc)),
        ("delete", ch('d')),
        ("cancel delete", ch('c')),
        ("delete", ch('d')),
        ("enter ignored", key(KeyCode::Enter)),
        ("confirm delete", ch('d')),
        ("add form", ch('a')),
        ("form esc", key(KeyCode::Esc)),
        ("form esc", key(KeyCode::Esc)),
        ("edit form", ch('e')),
        ("form esc", key(KeyCode::Esc)),
        ("form esc", key(KeyCode::Esc)),
        ("noop", ch('z')),
        ("view by file", ch('v')),
        ("view by tag", ch('v')),
        ("to group", key(KeyCode::Left)),
        ("fold group", key(KeyCode::Enter)),
        ("unfold group", key(KeyCode::Right)),
        ("first child", key(KeyCode::Right)),
        ("search", ch('/')),
        ("no match", ch('z')),
        ("clear search", key(KeyCode::Esc)),
        // Quick Add: basic fields, live preview, advanced block, save.
        ("quick add", ch('a')),
        ("type n", ch('n')),
        ("type e", ch('e')),
        ("type w", ch('w')),
        ("next field", key(KeyCode::Tab)),
        ("type 1", ch('1')),
        ("type 0", ch('0')),
        ("bad host", ch('/')),
        ("fix host", key(KeyCode::Backspace)),
        ("next field", key(KeyCode::Tab)),
        ("type u", ch('u')),
        ("open advanced", ctrl('a')),
        ("close advanced", ctrl('a')),
        ("save", ctrl('s')),
        // Keys screen: table over both panes, then back.
        ("keys", ch('K')),
        ("keys down", ch('j')),
        ("keys back", key(KeyCode::Esc)),
    ]
}

/// Buffer as text (one line per row, trailing spaces trimmed).
fn dump(buf: &Buffer) -> String {
    let w = buf.area.width as usize;
    let mut out = String::new();
    for row in buf.content.chunks(w) {
        let line: String = row.iter().map(|c| c.symbol()).collect();
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

const SNAPSHOT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/tui/main_flow.snap"
);
const SNAPSHOT_80X24: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/tui/main_flow_80x24.snap"
);

fn terminal(w: u16, h: u16) -> Terminal<CrosstermBackend<Vec<u8>>> {
    Terminal::with_options(
        CrosstermBackend::new(Vec::<u8>::new()),
        TerminalOptions {
            viewport: Viewport::Fixed(Rect::new(0, 0, w, h)),
        },
    )
    .unwrap()
}

fn check_flow(w: u16, h: u16, path: &str) {
    let mut app = AppState::new(fake_service(), "v1.2.3".into(), "abcdef1234".into());
    let mut term = terminal(w, h);
    app.refresh_servers();
    let mut out = String::from("## start\n");
    out += &dump(term.draw(|f| render::render(f, &mut app)).unwrap().buffer);
    for (name, k) in script() {
        let effect = input::handle_key(&mut app, k);
        assert!(
            matches!(effect, Effect::None),
            "unexpected effect at {name}"
        );
        out += &format!("## {name}\n");
        out += &dump(term.draw(|f| render::render(f, &mut app)).unwrap().buffer);
    }
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(path, &out).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(path).unwrap();
    if out != expected {
        let first = out
            .lines()
            .zip(expected.lines())
            .position(|(a, b)| a != b)
            .unwrap_or(0);
        panic!(
            "TUI snapshot differs from {path} at line {}:\n got: {:?}\nwant: {:?}",
            first + 1,
            out.lines().nth(first),
            expected.lines().nth(first)
        );
    }
}

#[test]
fn main_flow_snapshot() {
    check_flow(120, 40, SNAPSHOT);
}

/// The common default terminal size: popups and the ping column must still fit.
#[test]
fn main_flow_snapshot_80x24() {
    check_flow(80, 24, SNAPSHOT_80X24);
}

/// Every dialog keeps its key hints on screen, down to a short terminal.
#[test]
fn dialog_hints_stay_visible_on_small_terminals() {
    for (w, h) in [(80, 24), (100, 28), (60, 16)] {
        let mut app = AppState::new(fake_service(), "v".into(), "c".into());
        app.refresh_servers();
        assert!(app.select_alias("db-01"));
        let mut term = terminal(w, h);
        let mut screen =
            |app: &mut AppState| dump(term.draw(|f| render::render(f, app)).unwrap().buffer);
        input::handle_key(&mut app, ch('d'));
        assert!(
            screen(&mut app).contains("d delete · Esc cancel"),
            "{w}x{h} delete"
        );
        input::handle_key(&mut app, key(KeyCode::Enter));
        assert!(
            matches!(app.mode, super::state::ScreenMode::DeleteConfirm(_)),
            "Enter must not delete"
        );
        input::handle_key(&mut app, key(KeyCode::Esc));
        input::handle_key(&mut app, key(KeyCode::Enter));
        assert!(
            screen(&mut app).contains("y continue · Esc cancel"),
            "{w}x{h} prod"
        );
        input::handle_key(&mut app, key(KeyCode::Esc));
        input::handle_key(&mut app, ch('t'));
        assert!(screen(&mut app).contains("Esc cancel"), "{w}x{h} tags");
        input::handle_key(&mut app, key(KeyCode::Esc));
        input::handle_key(&mut app, ch('f'));
        assert!(screen(&mut app).contains("Esc cancel"), "{w}x{h} forward");
        input::handle_key(&mut app, key(KeyCode::Esc));
        input::handle_key(&mut app, ch('?'));
        let s = screen(&mut app);
        assert!(
            s.contains("Esc close") && s.contains("more ↓"),
            "{w}x{h} help: {s}"
        );
    }
}

/// Ping status stays visible next to a long alias and on an 80-column terminal.
#[test]
fn ping_status_survives_long_aliases_and_narrow_panes() {
    use super::render::server_list_columns_for_test as cols;
    let long = Server {
        alias: "prod-api-02-very-long-alias-name".into(),
        host: "ec2-54-123-45-67.ap-southeast-1.compute.amazonaws.com".into(),
        ..Default::default()
    };
    let short = Server {
        alias: "web".into(),
        host: "10.0.0.1".into(),
        ..Default::default()
    };
    for inner in [38usize, 48, 58, 100] {
        let (alias, host) = cols(inner, &[&long, &short]);
        let used = 5 + alias + if host > 0 { 2 + host } else { 0 } + 1 + 8 + 2;
        assert!(used <= inner, "inner {inner}: alias {alias} host {host}");
        assert!(alias >= 10, "inner {inner}: alias {alias}");
    }
    assert_eq!(cols(100, &[&short]), (3, 8), "wide pane: natural widths");
}

/// Hosts from an `Include` file: Source line, 🔒 hint, `e`/`d` refused, `o` opens the editor.
#[test]
fn read_only_host_from_include() {
    use crate::domain::ServerSource;
    use std::path::PathBuf;

    let svc = FakeService::new();
    {
        let mut servers = svc.servers.lock().unwrap();
        for (i, s) in servers.iter_mut().enumerate() {
            s.source = ServerSource {
                file: PathBuf::from("/home/test/.ssh/config"),
                line: i * 4 + 1,
                read_only: false,
            };
        }
        let dev = servers.iter_mut().find(|s| s.alias == "dev-box").unwrap();
        dev.source = ServerSource {
            file: PathBuf::from("/home/test/.orbstack/ssh/config"),
            line: 7,
            read_only: true,
        };
    }
    let mut app = AppState::new(Arc::new(svc), "v".into(), "c".into());
    app.home = Some(PathBuf::from("/home/test"));
    app.refresh_servers();
    let mut term = Terminal::with_options(
        CrosstermBackend::new(Vec::<u8>::new()),
        TerminalOptions {
            viewport: Viewport::Fixed(Rect::new(0, 0, 120, 40)),
        },
    )
    .unwrap();
    let mut frame =
        |app: &mut AppState| dump(term.draw(|f| render::render(f, app)).unwrap().buffer);

    // Writable host: Source label, normal hint bar.
    assert!(app.select_alias("bastion"));
    let first = frame(&mut app);
    assert!(first.contains("Source    ~/.ssh/config:1"), "{first}");
    assert!(first.contains("e edit") && first.contains(": commands") && first.contains("? help"));
    assert!(!first.contains("Read-only file"));

    // dev-box comes from the Include file.
    assert!(app.select_alias("dev-box"));
    let ro = frame(&mut app);
    assert!(ro.contains("Source    ~/.orbstack/ssh/config:7"), "{ro}");
    assert!(ro.contains("[RO]") && ro.contains("Read-only file · o: open in editor"));
    assert!(
        ro.contains("o open source") && !ro.contains("e edit") && !ro.contains("d delete"),
        "{ro}"
    );

    // By file: the Include file is its own group with [RO].
    input::handle_key(&mut app, ch('v'));
    let by_file = frame(&mut app);
    assert!(by_file.contains("Servers · by file"), "{by_file}");
    assert!(by_file.contains("▾ ~/.ssh/config (3)"), "{by_file}");
    assert!(
        by_file.contains("▾ ~/.orbstack/ssh/config [RO]"),
        "{by_file}"
    );
    assert!(!by_file.contains("~/.ssh/config [RO]"), "{by_file}");
    assert_eq!(app.selected_server().unwrap().alias, "dev-box");
    input::handle_key(&mut app, ch('v'));

    // `e` and `d` are refused with a status message; the mode stays Main.
    for k in ['e', 'd'] {
        assert!(matches!(input::handle_key(&mut app, ch(k)), Effect::None));
        assert!(matches!(app.mode, super::state::ScreenMode::Main));
        let (msg, _, _) = app.status_override.clone().unwrap();
        assert!(msg.contains("is read-only · o: open in editor"), "{msg}");
    }

    // `o` asks the loop to open the editor at the Host line.
    match input::handle_key(&mut app, ch('o')) {
        Effect::Suspend(input::SuspendTask::OpenEditor { alias, file, line }) => {
            assert_eq!(alias, "dev-box");
            assert_eq!(file, PathBuf::from("/home/test/.orbstack/ssh/config"));
            assert_eq!(line, 7);
        }
        _ => panic!("expected OpenEditor"),
    }

    // Tags stay editable (metadata only): `t` opens the tag editor.
    input::handle_key(&mut app, ch('t'));
    assert!(matches!(
        app.mode,
        super::state::ScreenMode::EditTags { .. }
    ));
}

#[test]
fn details_show_ping_and_dialogs_drop_old_messages() {
    use super::ping::PingStatus;
    use super::theme::OK;
    let mut app = AppState::new(fake_service(), "v".into(), "c".into());
    app.refresh_servers();
    assert!(app.select_alias("dev-box"));
    let mut term = terminal(100, 30);
    let mut screen =
        |app: &mut AppState| dump(term.draw(|f| render::render(f, app)).unwrap().buffer);
    assert!(screen(&mut app).contains("… not checked · g ping"));
    app.pings
        .set("dev-box", PingStatus::Down("connection refused".into()));
    assert!(screen(&mut app).contains("○ down · connection refused"));
    app.pings
        .set("dev-box", PingStatus::Up(Duration::from_millis(18)));
    assert!(screen(&mut app).contains("● up · 18ms"));

    app.set_status_temp("Cancelled: dev-box".into(), OK);
    input::handle_key(&mut app, ch('t'));
    assert!(
        app.status_override.is_none(),
        "old message cleared by the dialog"
    );
}

#[test]
fn search_matches_letters_in_order_and_shows_on_the_tree() {
    let mut app = AppState::new(fake_service(), "v".into(), "c".into());
    app.refresh_servers();
    let mut term = terminal(100, 30);
    input::handle_key(&mut app, ch('/'));
    for c in "dvb".chars() {
        input::handle_key(&mut app, ch(c));
    }
    let s = dump(term.draw(|f| render::render(f, &mut app)).unwrap().buffer);
    assert!(s.contains("dev-box") && !s.contains("db-01"), "{s}");
    assert!(s.contains("╰ / dvb▏"), "prompt on the tree border: {s}");
}

/// Keys: fingerprints are cached, and a slow `ssh-keygen` does not hold the UI.
#[test]
fn keys_screen_caches_fingerprints_and_loads_slow_ones_in_background() {
    use std::sync::atomic::Ordering;
    let fake = Arc::new(FakeService::new());
    let svc: Arc<dyn ServerService> = fake.clone();
    let mut app = AppState::new(svc, "v".into(), "c".into());
    app.refresh_servers();

    input::handle_key(&mut app, ch('K'));
    assert_eq!(fake.fingerprint_calls.load(Ordering::SeqCst), 2);
    input::handle_key(&mut app, key(KeyCode::Esc));
    input::handle_key(&mut app, ch('K'));
    assert_eq!(
        fake.fingerprint_calls.load(Ordering::SeqCst),
        2,
        "second visit uses the cache"
    );
    input::handle_key(&mut app, key(KeyCode::Esc));

    app.key_cache.clear();
    *fake.fingerprint_delay.lock().unwrap() = Duration::from_millis(400);
    let t = std::time::Instant::now();
    input::handle_key(&mut app, ch('K'));
    assert!(
        t.elapsed() < Duration::from_millis(350),
        "K returned before ssh-keygen"
    );
    let mut term = terminal(100, 20);
    let mut screen =
        |app: &mut AppState| dump(term.draw(|f| render::render(f, app)).unwrap().buffer);
    let s = screen(&mut app);
    assert!(
        s.lines()
            .any(|l| l.contains("id_ed25519") && l.contains('…')),
        "{s}"
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while app.keys_pending.is_some() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
        app.drain_background();
    }
    assert!(screen(&mut app).contains("ED25519"), "{}", screen(&mut app));
}
