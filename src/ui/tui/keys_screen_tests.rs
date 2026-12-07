//! Keys screen (`K`) and a new host from a key.
//! In-memory service: fixed key list, fingerprints and agent; no `ssh-keygen`,
//! no `ssh-add`.

use std::path::PathBuf;
use std::sync::Arc;

use crossterm::event::KeyCode;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::input::{self, Effect, SuspendTask};
use super::render;
use super::snapshot_tests::{FakeService, ch, ctrl, key};
use super::state::{AppState, ScreenMode};
use crate::key_files::KeyCandidate;

fn app() -> (AppState, Arc<FakeService>) {
    let svc = Arc::new(FakeService::new());
    {
        let mut keys = svc.keys.lock().unwrap();
        keys.insert(2, KeyCandidate::new("~/.ssh/old_rsa", true));
        keys.push(KeyCandidate::new("~/.ssh/legacy.pem", false));
    }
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

fn line_with<'a>(text: &'a str, needle: &str) -> &'a str {
    text.lines()
        .find(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("no line with {needle:?} in\n{text}"))
}

/// Left pane of a two-pane row.
fn left(line: &str) -> String {
    line.chars().take(60).collect()
}

fn type_str(app: &mut AppState, s: &str) {
    for c in s.chars() {
        input::handle_key(app, ch(c));
    }
}

fn selected_key(app: &AppState) -> String {
    match &app.mode {
        ScreenMode::Keys(k) => k.selected().map(|r| r.path.clone()).unwrap_or_default(),
        _ => panic!("expected the Keys screen"),
    }
}

/// Esc until the form is closed (the first Esc may only close the key box).
fn close_form(app: &mut AppState) {
    for _ in 0..3 {
        if !matches!(app.mode, ScreenMode::ServerForm(_)) {
            return;
        }
        input::handle_key(app, key(KeyCode::Esc));
    }
}

#[test]
fn keys_screen_lists_type_agent_hosts_and_details() {
    let (mut app, _) = app();
    input::handle_key(&mut app, ch('K'));
    let text = screen(&mut app);
    assert!(text.contains("[2] Keys"), "{text}");
    assert!(text.contains("~/.ssh · 4 keys"), "{text}");
    assert!(text.contains("/ filter"), "{text}");
    let ed = left(line_with(&text, "▶ id_ed25519"));
    assert!(ed.contains("ED25519") && ed.contains("● 4"), "{ed}");
    let rsa = left(line_with(&text, "work_rsa"));
    assert!(
        rsa.contains("RSA 3072") && rsa.contains("◌") && !rsa.contains('●'),
        "{rsa}"
    );
    let old = left(line_with(&text, "old_rsa"));
    assert!(old.contains("RSA 1024 ⚠"), "{old}");
    let pem = left(line_with(&text, "legacy.pem"));
    assert!(pem.contains("no .pub") && pem.contains("◌"), "{pem}");
    // Right pane: the selected key.
    assert!(text.contains(" id_ed25519 "), "{text}");
    assert!(line_with(&text, "Type").contains("ED25519 256"), "{text}");
    assert!(
        line_with(&text, "SHA256 ").contains("fakeEd25519fingerprint"),
        "{text}"
    );
    assert!(
        line_with(&text, "Comment").contains("test@sshhelm"),
        "{text}"
    );
    assert!(line_with(&text, "Agent").contains("● loaded"), "{text}");
    assert!(
        line_with(&text, "Used by").contains("bastion, db-01, dev-box, +1"),
        "{text}"
    );
    assert!(text.contains("new host with this key"), "{text}");
    assert!(line_with(&text, "⏎/a").contains("ssh-add"), "{text}");

    input::handle_key(&mut app, ch('j'));
    input::handle_key(&mut app, ch('j'));
    let text = screen(&mut app);
    assert!(
        line_with(&text, "Type").contains("RSA 1024  ⚠ weak"),
        "{text}"
    );
    assert!(line_with(&text, "Agent").contains("not loaded"), "{text}");
    input::handle_key(&mut app, key(KeyCode::End));
    let text = screen(&mut app);
    assert!(line_with(&text, "Type").contains('—'), "{text}");
    assert!(line_with(&text, "Agent").contains('—'), "{text}");
    assert!(!text.contains("SHA256:"), "{text}");

    input::handle_key(&mut app, key(KeyCode::Esc));
    assert!(matches!(app.mode, ScreenMode::Main));
}

#[test]
fn enter_adds_a_host_with_alias_and_key_then_returns_to_keys() {
    let (mut app, svc) = app();
    // Save checks that the key file exists under home.
    let home = crate::test_support::unique_temp_dir("enter_adds_a_host_from_key");
    std::fs::create_dir_all(home.join(".ssh")).unwrap();
    std::fs::write(home.join(".ssh/work_rsa"), "x").unwrap();
    app.home = Some(home.clone());
    input::handle_key(&mut app, ch('K'));
    input::handle_key(&mut app, ch('j'));
    input::handle_key(&mut app, key(KeyCode::Enter));
    match &app.mode {
        ScreenMode::ServerForm(form) => {
            assert_eq!(
                form.values.get("Keys").map(String::as_str),
                Some("~/.ssh/work_rsa")
            );
            assert_eq!(form.values.get("Alias").map(String::as_str), Some("work"));
            assert!(form.values.get("Host").is_none_or(|h| h.is_empty()));
            assert!(form.values.get("User").is_none_or(|u| u.is_empty()));
        }
        _ => panic!("expected the add form"),
    }
    let text = screen(&mut app);
    let alias = line_with(&text, "Alias");
    assert!(
        alias.contains("work") && alias.contains("from key name"),
        "{alias}"
    );
    assert!(text.contains("IdentityFile ~/.ssh/work_rsa"), "{text}");
    input::handle_key(&mut app, key(KeyCode::Tab));
    type_str(&mut app, "10.0.0.9");
    input::handle_key(&mut app, ctrl('s'));
    let text = screen(&mut app);
    assert!(matches!(app.mode, ScreenMode::Keys(_)), "{text}");
    assert_eq!(selected_key(&app), "~/.ssh/work_rsa", "{text}");
    assert!(line_with(&text, "Used by").contains("work"), "{text}");
    let saved = svc
        .servers
        .lock()
        .unwrap()
        .iter()
        .find(|s| s.alias == "work")
        .cloned()
        .expect("host saved");
    assert_eq!(saved.identity_files, ["~/.ssh/work_rsa"]);
    assert_eq!(saved.host, "10.0.0.9");
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn cancel_returns_to_the_same_key_and_g_opens_key_generation() {
    let (mut app, _) = app();
    input::handle_key(&mut app, ch('K'));
    input::handle_key(&mut app, key(KeyCode::End));
    input::handle_key(&mut app, ch('a'));
    match &app.mode {
        ScreenMode::ServerForm(form) => {
            assert_eq!(
                form.values.get("Keys").map(String::as_str),
                Some("~/.ssh/legacy.pem")
            );
            assert_eq!(form.values.get("Alias").map(String::as_str), Some("legacy"));
        }
        _ => panic!("expected the add form"),
    }
    close_form(&mut app);
    assert_eq!(selected_key(&app), "~/.ssh/legacy.pem");

    // id_ed25519 is a default name: no alias guess.
    input::handle_key(&mut app, key(KeyCode::Home));
    input::handle_key(&mut app, ch('a'));
    match &app.mode {
        ScreenMode::ServerForm(form) => {
            assert!(form.values.get("Alias").is_none_or(|a| a.is_empty()))
        }
        _ => panic!("expected the add form"),
    }
    close_form(&mut app);

    input::handle_key(&mut app, ch('g'));
    match &app.mode {
        ScreenMode::Keys(k) => {
            assert!(k.key_gen.is_some());
        }
        _ => panic!("expected the Keys screen with the generate modal"),
    }
    input::handle_key(&mut app, key(KeyCode::Esc));
    match &app.mode {
        ScreenMode::Keys(k) => assert!(k.key_gen.is_none()),
        _ => panic!("expected Keys screen after cancelling modal"),
    }
}

#[test]
fn filter_by_name_and_esc_clears_before_leaving() {
    let (mut app, _) = app();
    input::handle_key(&mut app, ch('K'));
    input::handle_key(&mut app, ch('/'));
    type_str(&mut app, "rsa");
    let text = screen(&mut app);
    assert!(text.contains("/ rsa▏"), "{text}");
    assert!(
        !text.contains("id_ed25519") && text.contains("old_rsa"),
        "{text}"
    );
    assert_eq!(selected_key(&app), "~/.ssh/work_rsa");
    input::handle_key(&mut app, key(KeyCode::Enter));
    input::handle_key(&mut app, ch('j'));
    assert_eq!(selected_key(&app), "~/.ssh/old_rsa");
    input::handle_key(&mut app, key(KeyCode::Esc));
    assert!(screen(&mut app).contains("id_ed25519"));
    input::handle_key(&mut app, key(KeyCode::Esc));
    assert!(matches!(app.mode, ScreenMode::Main));
}

#[test]
fn y_without_pub_and_s_runs_ssh_add_then_comes_back() {
    let (mut app, _) = app();
    input::handle_key(&mut app, ch('K'));
    input::handle_key(&mut app, key(KeyCode::End));
    input::handle_key(&mut app, ch('y'));
    assert!(screen(&mut app).contains("no public key for legacy.pem"));

    input::handle_key(&mut app, ch('k'));
    input::handle_key(&mut app, ch('k'));
    let key_path = match input::handle_key(&mut app, ch('s')) {
        Effect::Suspend(SuspendTask::SshAdd { key }) => key,
        _ => panic!("expected ssh-add"),
    };
    assert_eq!(key_path, "~/.ssh/work_rsa");
    app.after_ssh_add(&key_path, Ok(0));
    assert_eq!(selected_key(&app), "~/.ssh/work_rsa");
    assert!(screen(&mut app).contains("work_rsa added to agent"));
    app.after_ssh_add(&key_path, Ok(2));
    assert!(screen(&mut app).contains("ssh-add work_rsa: exit code 2"));
}

#[test]
fn keys_is_in_the_palette_and_help_returns_to_keys() {
    let (mut app, _) = app();
    input::handle_key(&mut app, ch(':'));
    type_str(&mut app, "keys");
    let text = screen(&mut app);
    let row = line_with(&text, "▶ Keys");
    assert!(row.contains(" K │"), "{row}");
    input::handle_key(&mut app, key(KeyCode::Enter));
    assert!(matches!(app.mode, ScreenMode::Keys(_)));

    input::handle_key(&mut app, ch('j'));
    input::handle_key(&mut app, ch('?'));
    let mut text = String::new();
    for _ in 0..8 {
        text.push_str(&screen(&mut app));
        input::handle_key(&mut app, key(KeyCode::PageDown));
    }
    assert!(text.contains("keys in ~/.ssh"), "{text}");
    assert!(text.contains("new host with this key"), "{text}");
    assert!(text.contains("ssh-add"), "{text}");
    input::handle_key(&mut app, key(KeyCode::Esc));
    assert_eq!(selected_key(&app), "~/.ssh/work_rsa");
    input::handle_key(&mut app, ch('q'));
    assert!(matches!(app.mode, ScreenMode::Main));
}

#[test]
fn empty_ssh_dir_says_how_to_create_a_key() {
    let (mut app, svc) = app();
    svc.keys.lock().unwrap().clear();
    input::handle_key(&mut app, ch('K'));
    let text = screen(&mut app);
    assert!(
        text.contains("No keys in ~/.ssh · g to generate one"),
        "{text}"
    );
    input::handle_key(&mut app, key(KeyCode::Enter));
    assert!(matches!(app.mode, ScreenMode::Keys(_)));
    input::handle_key(&mut app, ch('g'));
    match &app.mode {
        ScreenMode::Keys(k) => assert!(k.key_gen.is_some()),
        _ => panic!("expected generate modal on Keys screen"),
    }
}

#[test]
fn generate_key_from_keys_stays_on_keys_and_selects_new_key() {
    let (mut app, _svc) = app();
    let home = crate::test_support::unique_temp_dir("keys_gen_standalone");
    std::fs::create_dir_all(home.join(".ssh")).unwrap();
    app.home = Some(home.clone());

    input::handle_key(&mut app, ch('K'));
    input::handle_key(&mut app, ch('g'));
    input::handle_key(&mut app, ctrl('u'));
    type_str(&mut app, "~/.ssh/deploy_ed25519");
    input::handle_key(&mut app, ctrl('s'));

    match &app.mode {
        ScreenMode::Keys(k) => assert!(k.key_gen.is_none(), "modal closed after generate"),
        _ => panic!("expected to remain on Keys screen"),
    }
    assert!(home.join(".ssh/deploy_ed25519").is_file());
    assert!(home.join(".ssh/deploy_ed25519.pub").is_file());
    assert!(
        app.status_override
            .as_ref()
            .is_some_and(|(m, _, _)| m == "key created · y copy pubkey")
    );
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn tab_and_number_keys_switch_between_hosts_and_keys() {
    let (mut app, _) = app();
    assert!(matches!(app.mode, ScreenMode::Main));

    // Tab and `2` open Keys from Main.
    input::handle_key(&mut app, key(KeyCode::Tab));
    assert!(matches!(app.mode, ScreenMode::Keys(_)));
    let text = screen(&mut app);
    assert!(
        text.contains("1 Hosts") && text.contains("[2] Keys"),
        "{text}"
    );

    // `1` closes Keys back to Main.
    input::handle_key(&mut app, ch('1'));
    assert!(matches!(app.mode, ScreenMode::Main));
    let text = screen(&mut app);
    assert!(
        text.contains("[1] Hosts") && text.contains("2 Keys"),
        "{text}"
    );

    // `2` opens Keys, and while filtering `1` types into the filter instead of switching tabs.
    input::handle_key(&mut app, ch('2'));
    assert!(matches!(app.mode, ScreenMode::Keys(_)));
    input::handle_key(&mut app, ch('/'));
    input::handle_key(&mut app, ch('1'));
    match &app.mode {
        ScreenMode::Keys(k) => {
            assert!(k.filtering);
            assert_eq!(k.filter, "1");
        }
        _ => panic!("expected Keys screen while filtering"),
    }
    input::handle_key(&mut app, key(KeyCode::Esc));
    // First Esc clears filter; Tab returns to Main.
    input::handle_key(&mut app, key(KeyCode::Tab));
    assert!(matches!(app.mode, ScreenMode::Main));
}
