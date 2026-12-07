//! Editing details: Ctrl+U in the tag box and the generate-key box, Enter walking the
//! generate-key fields, its default file name from Keys, the hint bar under
//! Help, and the tree cursor after a trip through Keys.

use std::path::PathBuf;
use std::sync::Arc;

use crossterm::event::KeyCode;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::input;
use super::render;
use super::snapshot_tests::{FakeService, ch, ctrl, key};
use super::state::{AppState, ScreenMode};

fn app() -> (AppState, Arc<FakeService>) {
    let svc = Arc::new(FakeService::new());
    let mut app = AppState::new(svc.clone(), "v".into(), "c".into());
    app.home = Some(PathBuf::from("/home/test"));
    app.refresh_servers();
    (app, svc)
}

fn screen(app: &mut AppState) -> String {
    let mut term = Terminal::new(TestBackend::new(120, 30)).unwrap();
    term.draw(|f| render::render(f, app)).unwrap();
    let buf = term.backend().buffer().clone();
    buf.content
        .chunks(buf.area.width as usize)
        .map(|r| r.iter().map(|c| c.symbol()).collect::<String>() + "\n")
        .collect()
}

fn type_str(app: &mut AppState, s: &str) {
    for c in s.chars() {
        input::handle_key(app, ch(c));
    }
}

#[test]
fn ctrl_u_clears_the_tag_box() {
    let (mut app, svc) = app();
    app.select_first_host();
    let alias = app.selected_server().unwrap().alias;
    input::handle_key(&mut app, ch('t'));
    type_str(&mut app, "x");
    input::handle_key(&mut app, ctrl('u'));
    match &app.mode {
        ScreenMode::EditTags { input, .. } => assert_eq!(input, "", "Ctrl+U clears, no 'u'"),
        _ => panic!("tag box"),
    }
    type_str(&mut app, "prod, web");
    input::handle_key(&mut app, key(KeyCode::Enter));
    let saved = svc.servers.lock().unwrap();
    let s = saved.iter().find(|s| s.alias == alias).unwrap();
    assert_eq!(s.tags, vec!["prod".to_string(), "web".to_string()]);
}

#[test]
fn generate_from_keys_suggests_a_free_new_name_and_enter_walks_fields() {
    let (mut app, _) = app();
    let home = crate::test_support::unique_temp_dir("keygen");
    std::fs::create_dir_all(home.join(".ssh")).unwrap();
    std::fs::write(home.join(".ssh/new_ed25519"), "x").unwrap();
    std::fs::write(home.join(".ssh/new_ed25519_2.pub"), "x").unwrap();
    app.home = Some(home.clone());
    input::handle_key(&mut app, ch('K'));
    input::handle_key(&mut app, ch('g'));
    let gen_state = |app: &AppState| match &app.mode {
        ScreenMode::Keys(k) => k.key_gen.as_ref().map(|g| (g.file.clone(), g.focus)),
        _ => panic!("keys screen"),
    };
    assert_eq!(
        gen_state(&app),
        Some(("~/.ssh/new_ed25519_3".to_string(), 0))
    );

    // Ctrl+U clears File; Enter only moves on until Pass.
    input::handle_key(&mut app, ctrl('u'));
    assert_eq!(gen_state(&app), Some((String::new(), 0)));
    type_str(&mut app, "~/.ssh/newkey");
    input::handle_key(&mut app, key(KeyCode::Enter));
    assert_eq!(gen_state(&app), Some(("~/.ssh/newkey".to_string(), 1)));
    input::handle_key(&mut app, key(KeyCode::Enter));
    assert_eq!(gen_state(&app), Some(("~/.ssh/newkey".to_string(), 2)));
    input::handle_key(&mut app, key(KeyCode::Enter));
    assert_eq!(gen_state(&app), Some(("~/.ssh/newkey".to_string(), 3)));
    assert!(!home.join(".ssh/newkey").exists(), "nothing generated yet");

    // Modal title and concise hints render cleanly.
    let text = screen(&mut app);
    assert!(text.contains("Generate SSH key"), "{text}");
    assert!(
        text.contains("⏎ generate · Tab field · Ctrl+U clear · Esc cancel"),
        "{text}"
    );
}

#[test]
fn help_on_keys_shows_only_esc_close_in_the_bar() {
    let (mut app, _) = app();
    input::handle_key(&mut app, ch('K'));
    input::handle_key(&mut app, ch('?'));
    let text = screen(&mut app);
    let bar = text.lines().last().unwrap();
    assert!(bar.contains("Esc close"), "{bar}");
    assert!(!bar.contains("ssh") && !bar.contains("quit"), "{bar}");
}

#[test]
fn tree_cursor_stays_put_after_creating_a_host_from_a_key() {
    let (mut app, _) = app();
    let home = crate::test_support::unique_temp_dir("keys-cursor");
    std::fs::create_dir_all(home.join(".ssh")).unwrap();
    std::fs::write(home.join(".ssh/work_rsa"), "x").unwrap();
    app.home = Some(home);
    app.select_first_host();
    input::handle_key(&mut app, ch('j'));
    let before = app.selected_server().map(|s| s.alias);
    let row = app.list_state.selected();
    input::handle_key(&mut app, ch('K'));
    input::handle_key(&mut app, ch('j'));
    input::handle_key(&mut app, key(KeyCode::Enter));
    input::handle_key(&mut app, key(KeyCode::Tab));
    type_str(&mut app, "10.0.0.9");
    input::handle_key(&mut app, ctrl('s'));
    assert!(matches!(app.mode, ScreenMode::Keys(_)));
    input::handle_key(&mut app, key(KeyCode::Esc));
    assert!(matches!(app.mode, ScreenMode::Main));
    assert_eq!(app.selected_server().map(|s| s.alias), before);
    assert_eq!(app.list_state.selected().is_some(), row.is_some());
}

#[test]
fn form_hint_bar_fits_at_140_columns() {
    let (mut app, _) = app();
    input::handle_key(&mut app, ch('a'));
    assert!(matches!(app.mode, ScreenMode::ServerForm(_)));
    // Walk every basic field (Key included): the whole hint stays visible.
    for _ in 0..8 {
        let mut term = Terminal::new(TestBackend::new(140, 40)).unwrap();
        term.draw(|f| render::render(f, &mut app)).unwrap();
        let buf = term.backend().buffer().clone();
        let s: String = buf
            .content
            .chunks(buf.area.width as usize)
            .map(|r| r.iter().map(|c| c.symbol()).collect::<String>() + "\n")
            .collect();
        assert!(
            s.contains("Ctrl+S save · Esc cancel · Ctrl+A advanced"),
            "{s}"
        );
        assert!(!s.contains("Tab next field"));
        input::handle_key(&mut app, key(KeyCode::Down));
    }
}
