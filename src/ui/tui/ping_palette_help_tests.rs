//! Background ping, command palette `:` and help `?`, and the
//! "Can't connect" popup after ssh exits with 255. In-memory service only:
//! fixed ping answers, `ssh` panics if it ever runs.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::KeyCode;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::Color;

use super::input::{self, Effect, SuspendTask};
use super::ping::PingStatus;
use super::render;
use super::snapshot_tests::{FakeService, ch, key};
use super::state::{AppState, ProdAction, ScreenMode};
use crate::ports::SshExit;
use crate::ui::tree::Row;

fn app() -> (AppState, Arc<FakeService>) {
    let svc = Arc::new(FakeService::new());
    let mut app = AppState::new(svc.clone(), "v".into(), "c".into());
    app.home = Some(PathBuf::from("/home/test"));
    app.refresh_servers();
    (app, svc)
}

fn screen(app: &mut AppState) -> (String, Buffer) {
    let mut term = Terminal::new(TestBackend::new(120, 32)).unwrap();
    term.draw(|f| render::render(f, app)).unwrap();
    let buf = term.backend().buffer().clone();
    let text = buf
        .content
        .chunks(buf.area.width as usize)
        .map(|r| r.iter().map(|c| c.symbol()).collect::<String>() + "\n")
        .collect();
    (text, buf)
}

fn type_str(app: &mut AppState, s: &str) {
    for c in s.chars() {
        input::handle_key(app, ch(c));
    }
}

/// Drains background messages until `done` holds (5 s max).
fn wait_for(app: &mut AppState, done: impl Fn(&AppState) -> bool) {
    let start = Instant::now();
    while !done(app) {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "background work timed out"
        );
        std::thread::sleep(Duration::from_millis(5));
        app.drain_background();
    }
}

/// Foreground colour of the first `symbol` cell on the row containing `needle`.
fn colour_on_row(text: &str, buf: &Buffer, needle: &str, symbol: &str) -> Color {
    let w = buf.area.width as usize;
    let row = text.lines().position(|l| l.contains(needle)).expect(needle);
    buf.content
        .iter()
        .skip(row * w)
        .take(w)
        .find(|c| c.symbol() == symbol)
        .expect(symbol)
        .fg
}

#[test]
fn sweep_pings_direct_hosts_and_shows_dots_and_latency() {
    let (mut app, _) = app();
    let (before, _) = screen(&mut app);
    assert!(before.contains("… bastion"), "no result yet: …\n{before}");
    assert!(before.contains("◦ web-01"), "jump host marked\n{before}");

    app.start_ping_sweep();
    wait_for(&mut app, |a| !a.pings.sweeping());

    assert_eq!(
        app.pings.get("bastion"),
        Some(&PingStatus::Up(Duration::from_millis(18)))
    );
    assert!(matches!(
        app.pings.get("dev-box"),
        Some(PingStatus::Down(_))
    ));
    assert_eq!(app.pings.get("web-01"), None, "jump host left to g");

    let (text, buf) = screen(&mut app);
    assert!(text.contains("● bastion"), "{text}");
    assert!(text.contains("18ms") && text.contains("150ms"), "{text}");
    assert!(
        text.contains("○ dev-box") && text.contains("down"),
        "{text}"
    );
    assert!(
        text.contains("◦ web-01") && text.contains("via jump"),
        "{text}"
    );
    assert_eq!(colour_on_row(&text, &buf, "● bastion", "●"), Color::Green);
    assert_eq!(
        colour_on_row(&text, &buf, "● db-01", "●"),
        Color::Yellow,
        "≥100ms"
    );
    assert_eq!(colour_on_row(&text, &buf, "○ dev-box", "○"), Color::Red);
}

#[test]
fn group_details_count_online_and_down() {
    let (mut app, _) = app();
    app.start_ping_sweep();
    wait_for(&mut app, |a| !a.pings.sweeping());
    // Untagged group: bastion (up). dev group: dev-box (down).
    let dev = app
        .tree
        .rows
        .iter()
        .position(|r| matches!(r, Row::Group(g) if app.tree.groups[*g].label == "dev"))
        .unwrap();
    app.list_state.select(Some(dev));
    let (text, _) = screen(&mut app);
    assert!(
        text.contains("● 0 online") && text.contains("○ 1 down"),
        "{text}"
    );
}

#[test]
fn g_repings_the_selected_host_in_place() {
    let (mut app, _) = app();
    assert!(app.select_alias("web-01"));
    input::handle_key(&mut app, ch('g'));
    assert_eq!(app.pings.get("web-01"), Some(&PingStatus::Pending));
    wait_for(&mut app, |a| {
        a.pings.get("web-01") != Some(&PingStatus::Pending)
    });
    let (text, _) = screen(&mut app);
    assert!(text.contains("○ web-01"), "{text}");
    assert!(text.contains("Ping web-01: down (timeout)"), "{text}");
    assert_eq!(app.selected_server().unwrap().alias, "web-01");
}

#[test]
fn background_ping_can_be_turned_off_from_the_palette() {
    let (mut app, _) = app();
    input::handle_key(&mut app, ch(':'));
    type_str(&mut app, "background");
    input::handle_key(&mut app, key(KeyCode::Enter));
    assert!(matches!(app.mode, ScreenMode::Main));
    assert!(!app.pings.auto);
    app.tick_ping();
    assert!(!app.pings.sweeping(), "no sweep while off");
}

#[test]
fn palette_filters_and_runs_through_the_shortcut_handler() {
    let (mut app, _) = app();
    assert!(app.select_alias("bastion"));
    input::handle_key(&mut app, ch(':'));
    let (text, _) = screen(&mut app);
    assert!(text.contains("Commands"), "{text}");
    assert!(text.contains("Add server"), "{text}");

    type_str(&mut app, "ping all");
    let ScreenMode::Palette(p) = &app.mode else {
        panic!("palette open")
    };
    assert_eq!(p.items().len(), 1);
    input::handle_key(&mut app, key(KeyCode::Enter));
    assert!(matches!(app.mode, ScreenMode::Main));
    wait_for(&mut app, |a| !a.pings.sweeping());
    assert!(app.pings.get("bastion").is_some());

    // Esc closes without running anything; selection unchanged.
    input::handle_key(&mut app, ch(':'));
    type_str(&mut app, "quit");
    assert!(matches!(
        input::handle_key(&mut app, key(KeyCode::Esc)),
        Effect::None
    ));
    assert!(matches!(app.mode, ScreenMode::Main));
    assert_eq!(app.selected_server().unwrap().alias, "bastion");

    // Enter runs the shortcut: `Add server` opens the form like `a`.
    input::handle_key(&mut app, ch(':'));
    type_str(&mut app, "add");
    input::handle_key(&mut app, key(KeyCode::Enter));
    assert!(matches!(app.mode, ScreenMode::ServerForm(_)));
}

#[test]
fn palette_does_not_edit_a_read_only_host() {
    let (mut app, svc) = app();
    {
        let mut servers = svc.servers.lock().unwrap();
        let dev = servers.iter_mut().find(|s| s.alias == "dev-box").unwrap();
        dev.source.file = PathBuf::from("/home/test/.ssh/conf.d/lab");
        dev.source.line = 3;
        dev.source.read_only = true;
    }
    app.refresh_servers();
    assert!(app.select_alias("dev-box"));
    input::handle_key(&mut app, ch(':'));
    type_str(&mut app, "edit server");
    let (text, _) = screen(&mut app);
    assert!(text.contains("Edit server · read-only"), "{text}");
    input::handle_key(&mut app, key(KeyCode::Enter));
    assert!(matches!(app.mode, ScreenMode::Main), "no edit form");
    let (text, _) = screen(&mut app);
    assert!(text.contains("Cannot edit dev-box"), "{text}");

    // `o` stays available from the palette.
    input::handle_key(&mut app, ch(':'));
    type_str(&mut app, "open source");
    assert!(matches!(
        input::handle_key(&mut app, key(KeyCode::Enter)),
        Effect::Suspend(SuspendTask::OpenEditor { .. })
    ));
}

#[test]
fn help_lists_keys_and_esc_returns_to_the_same_place() {
    let (mut app, _) = app();
    assert!(app.select_alias("db-01"));
    let (text, _) = screen(&mut app);
    assert!(text.contains("? help"), "header\n{text}");
    input::handle_key(&mut app, ch('?'));
    let (text, _) = screen(&mut app);
    for want in [
        "Help",
        "open source file",
        "view by tag / by file",
        "command palette",
    ] {
        assert!(text.contains(want), "{want}\n{text}");
    }
    // `q` closes help, it does not quit.
    assert!(matches!(input::handle_key(&mut app, ch('q')), Effect::None));
    assert!(matches!(app.mode, ScreenMode::Main));
    input::handle_key(&mut app, ch('?'));
    input::handle_key(&mut app, key(KeyCode::Esc));
    assert!(matches!(app.mode, ScreenMode::Main));
    assert_eq!(app.selected_server().unwrap().alias, "db-01");
}

const UNREACHABLE: &str = "ssh: connect to host 192.168.1.200 port 22: Network is unreachable";

fn failed(lines: usize) -> Result<SshExit, String> {
    Ok(SshExit {
        code: Some(255),
        stderr_tail: vec![UNREACHABLE.to_string(); lines],
    })
}

#[test]
fn ssh_255_opens_the_popup_and_r_retries() {
    let (mut app, _) = app();
    assert!(app.select_alias("dev-box"));
    app.after_ssh("dev-box", None, failed(3));
    let (text, buf) = screen(&mut app);
    assert!(text.contains("Can't connect to dev-box"), "{text}");
    assert!(text.contains("Network is unreachable ×3"), "{text}");
    assert!(text.contains("r retry · c copy · ⏎/Esc close"), "{text}");
    assert_eq!(colour_on_row(&text, &buf, "Can't connect", "C"), Color::Red);

    match input::handle_key(&mut app, ch('r')) {
        Effect::Suspend(SuspendTask::Ssh { alias }) => assert_eq!(alias, "dev-box"),
        _ => panic!("r must run ssh again"),
    }
    assert!(matches!(app.mode, ScreenMode::Main));

    app.after_ssh("dev-box", None, failed(1));
    input::handle_key(&mut app, key(KeyCode::Enter));
    assert!(matches!(app.mode, ScreenMode::Main));
    app.after_ssh("dev-box", None, failed(1));
    input::handle_key(&mut app, key(KeyCode::Esc));
    assert!(matches!(app.mode, ScreenMode::Main));
}

#[test]
fn retry_on_prod_asks_y_and_keeps_forward_args() {
    let (mut app, _) = app();
    app.after_ssh("db-01", None, failed(1));
    assert!(matches!(input::handle_key(&mut app, ch('r')), Effect::None));
    assert!(matches!(
        &app.mode,
        ScreenMode::ConfirmProd { server, action: ProdAction::Ssh } if server.alias == "db-01"
    ));

    let args = vec!["-L".to_string(), "8080:localhost:80".to_string()];
    app.mode = ScreenMode::Main;
    app.after_ssh("dev-box", Some(args.clone()), failed(1));
    match input::handle_key(&mut app, ch('r')) {
        Effect::Suspend(SuspendTask::SshWithArgs { alias, args: a }) => {
            assert_eq!(alias, "dev-box");
            assert_eq!(a, args);
        }
        _ => panic!("retry keeps the forward args"),
    }
}

#[test]
fn other_exit_codes_only_write_the_status_line() {
    let (mut app, _) = app();
    app.after_ssh(
        "dev-box",
        None,
        Ok(SshExit {
            code: Some(1),
            stderr_tail: vec!["bash: foo: command not found".into()],
        }),
    );
    assert!(matches!(app.mode, ScreenMode::Main));
    let (text, _) = screen(&mut app);
    assert!(
        text.contains("ssh dev-box: session ended with exit code 1"),
        "{text}"
    );

    app.after_ssh("dev-box", None, Ok(SshExit::default()));
    assert!(matches!(app.mode, ScreenMode::Main), "exit 0: nothing");
}
