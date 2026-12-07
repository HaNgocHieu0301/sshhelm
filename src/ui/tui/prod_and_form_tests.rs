//! PROD confirmation and the Quick Add form inside the TUI,
//! with the in-memory service (its `ssh` panics, so a test fails if ssh runs).

use std::path::PathBuf;
use std::sync::Arc;

use crossterm::event::KeyCode;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::style::Color;

use super::input::{self, Effect, SuspendTask};
use super::render;
use super::snapshot_tests::{FakeService, ch, ctrl, key};
use super::state::{AppState, ProdAction, ScreenMode};

fn app() -> (AppState, Arc<FakeService>) {
    let svc = Arc::new(FakeService::new());
    let mut app = AppState::new(svc.clone(), "v".into(), "c".into());
    app.home = Some(PathBuf::from("/home/test"));
    app.refresh_servers();
    (app, svc)
}

fn screen(app: &mut AppState) -> (String, ratatui::buffer::Buffer) {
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

#[test]
fn enter_on_prod_host_asks_first_and_cancel_never_connects() {
    let (mut app, _) = app();
    assert!(app.select_alias("db-01"));
    assert!(matches!(
        input::handle_key(&mut app, key(KeyCode::Enter)),
        Effect::None
    ));
    assert!(matches!(
        &app.mode,
        ScreenMode::ConfirmProd { server, action: ProdAction::Ssh } if server.alias == "db-01"
    ));
    let (s, _) = screen(&mut app);
    assert!(s.contains("PRODUCTION HOST"), "{s}");
    assert!(s.contains("y continue · Esc cancel"), "{s}");
    assert!(s.contains("Connect to db-01?"), "{s}");
    assert!(s.contains("postgres@10.0.0.2:5432"), "{s}");

    // A stray Enter does not connect; the dialog stays.
    assert!(matches!(
        input::handle_key(&mut app, key(KeyCode::Enter)),
        Effect::None
    ));
    assert!(matches!(app.mode, ScreenMode::ConfirmProd { .. }));
    // `n` cancels back to the tree, same host selected.
    assert!(matches!(input::handle_key(&mut app, ch('n')), Effect::None));
    assert!(matches!(app.mode, ScreenMode::Main));
    assert_eq!(app.selected_server().unwrap().alias, "db-01");
    // Esc cancels too.
    input::handle_key(&mut app, key(KeyCode::Enter));
    input::handle_key(&mut app, key(KeyCode::Esc));
    assert!(matches!(app.mode, ScreenMode::Main));
}

#[test]
fn y_connects_to_prod_and_non_prod_connects_without_asking() {
    let (mut app, _) = app();
    assert!(app.select_alias("db-01"));
    input::handle_key(&mut app, key(KeyCode::Enter));
    match input::handle_key(&mut app, ch('y')) {
        Effect::Suspend(SuspendTask::Ssh { alias }) => assert_eq!(alias, "db-01"),
        _ => panic!("expected ssh after y"),
    }
    assert!(matches!(app.mode, ScreenMode::Main));

    assert!(app.select_alias("dev-box"));
    match input::handle_key(&mut app, key(KeyCode::Enter)) {
        Effect::Suspend(SuspendTask::Ssh { alias }) => assert_eq!(alias, "dev-box"),
        _ => panic!("non-prod host connects at once"),
    }
}

#[test]
fn edit_and_forward_on_prod_are_confirmed() {
    let (mut app, _) = app();
    assert!(app.select_alias("web-01"));
    input::handle_key(&mut app, ch('e'));
    assert!(matches!(
        app.mode,
        ScreenMode::ConfirmProd {
            action: ProdAction::Edit,
            ..
        }
    ));
    input::handle_key(&mut app, ch('y'));
    assert!(matches!(app.mode, ScreenMode::ServerForm(_)));
    input::handle_key(&mut app, key(KeyCode::Esc));

    // Forward + SSH: valid form, then the dialog, then ssh with the -L args.
    input::handle_key(&mut app, ch('f'));
    input::handle_key(&mut app, key(KeyCode::Tab));
    type_str(&mut app, "8080");
    input::handle_key(&mut app, key(KeyCode::Tab));
    input::handle_key(&mut app, key(KeyCode::Tab));
    type_str(&mut app, "80");
    for _ in 0..2 {
        input::handle_key(&mut app, key(KeyCode::Tab));
    }
    input::handle_key(&mut app, key(KeyCode::Right)); // mode: Forward + SSH
    assert!(matches!(
        input::handle_key(&mut app, key(KeyCode::Enter)),
        Effect::None
    ));
    assert!(matches!(
        &app.mode,
        ScreenMode::ConfirmProd { action: ProdAction::SshWithArgs(a), .. } if a[0] == "-L"
    ));
    match input::handle_key(&mut app, ch('y')) {
        Effect::Suspend(SuspendTask::SshWithArgs { alias, args }) => {
            assert_eq!(alias, "web-01");
            assert_eq!(args, vec!["-L", "8080:localhost:80"]);
        }
        _ => panic!("expected ssh with forward args"),
    }
}

#[test]
fn prod_hosts_are_red_in_both_views_and_delete_warns() {
    let (mut app, _) = app();
    for _ in 0..2 {
        let (text, buf) = screen(&mut app);
        let w = buf.area.width as usize;
        let row = text.lines().position(|l| l.contains("… db-01 ")).unwrap();
        let col = text.lines().nth(row).unwrap().find("db-01").unwrap();
        // Column in cells == byte offset here (ASCII before it apart from the border).
        let cell = buf
            .content
            .iter()
            .skip(row * w)
            .take(w)
            .find(|c| c.symbol() == "d")
            .unwrap();
        assert_eq!(
            cell.fg,
            Color::Red,
            "db-01 red in {:?} view (col {col})",
            app.tree.mode
        );
        input::handle_key(&mut app, ch('v'));
    }
    assert!(app.select_alias("db-01"));
    input::handle_key(&mut app, ch('d'));
    let (s, _) = screen(&mut app);
    assert!(
        s.contains("PRODUCTION HOST")
            && s.contains("Delete db-01?")
            && s.contains("d delete · Esc cancel"),
        "{s}"
    );
}

#[test]
fn quick_add_saves_selects_the_new_host_and_esc_writes_nothing() {
    let (mut app, svc) = app();
    input::handle_key(&mut app, ch('a'));
    input::handle_key(&mut app, key(KeyCode::Esc));
    assert!(matches!(app.mode, ScreenMode::Main));
    assert_eq!(svc.servers.lock().unwrap().len(), 4, "Esc writes nothing");

    input::handle_key(&mut app, ch('a'));
    type_str(&mut app, "api-2");
    input::handle_key(&mut app, key(KeyCode::Tab));
    type_str(&mut app, "10.0.0.9");
    for _ in 0..3 {
        input::handle_key(&mut app, key(KeyCode::Tab)); // User, Port, Key
    }
    // Key suggestions come from the service; Enter takes the highlighted one.
    type_str(&mut app, "work");
    input::handle_key(&mut app, key(KeyCode::Enter));
    input::handle_key(&mut app, key(KeyCode::Tab));
    type_str(&mut app, "api, eu");
    let (s, _) = screen(&mut app);
    assert!(s.contains("Host api-2"), "{s}");
    assert!(s.contains("IdentityFile ~/.ssh/work_rsa"), "{s}");
    assert!(!s.contains("Port 22"), "{s}");

    // The Key field is validated against the disk (stat only); the fake
    // suggestion does not exist, so saving is refused and focus goes there.
    input::handle_key(&mut app, ctrl('s'));
    let key_file = crate::test_support::unique_temp_dir("form-key").join("key");
    std::fs::write(&key_file, "dummy").unwrap();
    match &mut app.mode {
        ScreenMode::ServerForm(form) => {
            assert_eq!(form.focused_field(), "Keys");
            form.values
                .insert("Keys".into(), key_file.display().to_string());
        }
        _ => panic!("missing key file must block the save"),
    }

    input::handle_key(&mut app, ctrl('s'));
    assert!(matches!(app.mode, ScreenMode::Main));
    let added = svc
        .servers
        .lock()
        .unwrap()
        .iter()
        .find(|s| s.alias == "api-2")
        .cloned()
        .unwrap();
    assert_eq!(added.host, "10.0.0.9");
    assert_eq!(added.port, 0);
    assert_eq!(added.identity_files, vec![key_file.display().to_string()]);
    let _ = std::fs::remove_file(&key_file);
    assert_eq!(added.tags, vec!["api", "eu"]);
    assert_eq!(app.selected_server().unwrap().alias, "api-2");
}

#[test]
fn failed_save_keeps_the_form_and_its_values() {
    let (mut app, _) = app();
    input::handle_key(&mut app, ch('a'));
    type_str(&mut app, "bastion"); // already exists
    input::handle_key(&mut app, key(KeyCode::Tab));
    type_str(&mut app, "1.2.3.5");
    input::handle_key(&mut app, ctrl('s'));
    match &app.mode {
        ScreenMode::ServerForm(form) => {
            assert!(form.save_error().unwrap().contains("already exists"));
            assert_eq!(form.values["Alias"], "bastion");
        }
        _ => panic!("form must stay open"),
    }
    let (s, _) = screen(&mut app);
    assert!(
        s.contains("Save failed: server with alias 'bastion' already exists"),
        "{s}"
    );
}

#[test]
fn add_form_stays_in_the_right_pane_with_new_row() {
    let (mut app, _) = app();
    input::handle_key(&mut app, ch('a'));
    let (s, _) = screen(&mut app);
    assert!(s.contains("Servers ·"), "{s}");
    assert!(s.contains("(new host)"), "{s}");
    assert!(s.contains("Add server"), "{s}");
    assert!(s.contains("›"), "{s}");
    input::handle_key(&mut app, key(KeyCode::Esc));
    assert!(matches!(app.mode, ScreenMode::Main));
}

#[test]
fn generate_key_writes_under_app_home_not_real_ssh() {
    let (mut app, _) = app();
    let home = crate::test_support::unique_temp_dir("generate_key_writes_under_app_home");
    std::fs::create_dir_all(home.join(".ssh")).unwrap();
    app.home = Some(home.clone());
    input::handle_key(&mut app, ch('a'));
    match &mut app.mode {
        ScreenMode::ServerForm(form) => form.set_home(Some(home.clone())),
        _ => panic!("form"),
    }
    // Alias empty → default file ~/.ssh/id_ed25519 under app.home.
    for _ in 0..4 {
        input::handle_key(&mut app, key(KeyCode::Tab));
    }
    input::handle_key(&mut app, ch('g'));
    let (s, _) = screen(&mut app);
    assert!(s.contains("Generate key"), "{s}");
    assert!(s.contains("Comment"), "{s}");
    // File → Type → Comment → Pass, then Enter generates.
    for _ in 0..4 {
        input::handle_key(&mut app, key(KeyCode::Enter));
    }
    let priv_path = home.join(".ssh/id_ed25519");
    assert!(priv_path.is_file(), "dummy key at {:?}", priv_path);
    assert!(home.join(".ssh/id_ed25519.pub").is_file());
    match &app.mode {
        ScreenMode::ServerForm(form) => {
            assert_eq!(form.values["Keys"], "~/.ssh/id_ed25519");
            assert!(form.key_gen().is_none());
        }
        _ => panic!("form stays open"),
    }
    let (s, _) = screen(&mut app);
    assert!(s.contains("key created"), "{s}");
    assert!(
        !s.contains("IdentityFile") || s.contains("IdentityFile ~/.ssh/id_ed25519"),
        "{s}"
    );
    let _ = std::fs::remove_dir_all(&home);
}
