//! Behaviour of the two-pane tree: grouping, folding, view toggle,
//! search, selection keeping. Uses the in-memory service of the snapshot tests.

use std::path::PathBuf;
use std::sync::Arc;

use chrono::{FixedOffset, TimeZone};
use crossterm::event::KeyCode;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::input::{self, Effect};
use super::render;
use super::snapshot_tests::{FakeService, ch, key};
use super::state::{AppState, ScreenMode, SelectionKey};
use crate::ui::tree::{GroupKey, Row, ViewMode};
use crate::ui::ui_state::UiState;

fn app_with(f: impl FnOnce(&mut Vec<crate::domain::Server>)) -> AppState {
    let svc = FakeService::new();
    f(&mut svc.servers.lock().unwrap());
    let mut app = AppState::new(Arc::new(svc), "v".into(), "c".into());
    app.home = Some(PathBuf::from("/home/test"));
    app.refresh_servers();
    app
}

fn app() -> AppState {
    app_with(|_| {})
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

fn group_row(app: &AppState, k: &GroupKey) -> usize {
    app.tree.find_group_row(k).expect("group visible")
}

fn select_in(app: &mut AppState, group: GroupKey, alias: &str) {
    let key = SelectionKey::Host {
        group: Some(group),
        alias: alias.into(),
    };
    assert!(app.restore_selection(Some(&key)));
}

fn tag(t: &str) -> GroupKey {
    GroupKey::Tag(t.into())
}

#[test]
fn pinned_first_untagged_last_and_starts_on_a_host() {
    let mut app = app_with(|v| {
        let b = v.iter_mut().find(|s| s.alias == "bastion").unwrap();
        b.pinned_at = Some(
            FixedOffset::east_opt(0)
                .unwrap()
                .timestamp_opt(0, 0)
                .unwrap(),
        );
    });
    assert_eq!(app.tree.mode, ViewMode::Tag);
    assert_eq!(app.tree.groups.first().unwrap().key, GroupKey::Pinned);
    assert_eq!(app.tree.groups.last().unwrap().key, GroupKey::Untagged);
    // Pinned hosts also stay in their normal group.
    let untagged = app.tree.groups.last().unwrap();
    assert_eq!(app.servers[untagged.hosts[0]].alias, "bastion");
    // The first row is a group header; the selection starts on its first host.
    assert!(matches!(app.selected_row(), Some(Row::Host { .. })));
    assert_eq!(app.selected_server().unwrap().alias, "bastion");

    let s = screen(&mut app);
    assert!(s.contains("▾ ★ Pinned\u{20}"), "{s}");
    assert!(!s.contains("Pinned ("), "Pinned has no count: {s}");
    assert!(s.contains("Servers · by tag"));
}

#[test]
fn host_with_many_tags_is_in_every_group_with_the_same_details() {
    let mut app = app();
    let prod = &app.tree.groups[app
        .tree
        .groups
        .iter()
        .position(|g| g.key == tag("prod"))
        .unwrap()];
    assert_eq!(prod.hosts.len(), 2, "count is per group");
    select_in(&mut app, tag("prod"), "web-01");
    let a = app.selected_server().unwrap();
    select_in(&mut app, tag("eu"), "web-01");
    let b = app.selected_server().unwrap();
    assert_eq!(a.alias, b.alias);
    let s = screen(&mut app);
    assert!(s.contains("╭ web-01 "), "details title is the alias: {s}");
    assert!(s.contains("Jump      bastion"));
    assert!(s.contains("Forwards  L 8080:localhost:80"));
    assert!(s.contains("⚠ PROD host"));
}

#[test]
fn v_toggles_view_keeps_host_and_is_remembered() {
    let dir = crate::test_support::unique_temp_dir("v_toggles_view");
    let path = dir.join("ui-state.json");
    let _ = std::fs::remove_dir_all(&dir);

    let mut app = app();
    app.ui_state_path = Some(path.clone());
    select_in(&mut app, tag("web"), "web-01");

    assert!(matches!(input::handle_key(&mut app, ch('v')), Effect::None));
    assert_eq!(app.tree.mode, ViewMode::File);
    assert_eq!(app.selected_server().unwrap().alias, "web-01");
    assert_eq!(UiState::load(&path).view, ViewMode::File);
    let s = screen(&mut app);
    assert!(s.contains("Servers · by file"), "{s}");
    assert!(s.contains("v by tag"), "hint names the other view: {s}");

    input::handle_key(&mut app, ch('v'));
    assert_eq!(app.tree.mode, ViewMode::Tag);
    assert_eq!(UiState::load(&path).view, ViewMode::Tag);
    assert_eq!(app.selected_server().unwrap().alias, "web-01");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn enter_space_and_arrows_fold_groups() {
    let mut app = app();
    let prod = tag("prod");
    let row = group_row(&app, &prod);
    app.list_state.select(Some(row));
    let rows = app.tree.rows.len();

    // Enter on a group folds it, never starts ssh.
    assert!(matches!(
        input::handle_key(&mut app, key(KeyCode::Enter)),
        Effect::None
    ));
    assert_eq!(app.tree.rows.len(), rows - 2);
    assert_eq!(app.list_state.selected(), Some(row));
    assert!(screen(&mut app).contains("▸ prod (2)"));

    // Space unfolds, → moves to the first child, ← goes back to the group.
    input::handle_key(&mut app, ch(' '));
    assert_eq!(app.tree.rows.len(), rows);
    input::handle_key(&mut app, key(KeyCode::Right));
    assert_eq!(app.selected_server().unwrap().alias, "db-01");
    input::handle_key(&mut app, key(KeyCode::Left));
    assert_eq!(app.list_state.selected(), Some(row));
    input::handle_key(&mut app, key(KeyCode::Left));
    assert!(!app.tree.is_expanded(app.selected_row().unwrap().group()));
    input::handle_key(&mut app, key(KeyCode::Right));
    assert!(app.tree.is_expanded(app.selected_row().unwrap().group()));

    // Group summary in the details pane, fold hints in the bar.
    let s = screen(&mut app);
    assert!(s.contains("Hosts     2"), "{s}");
    assert!(s.contains("⏎ fold"), "{s}");

    // Host-only keys do nothing on a group row.
    for k in ['e', 'd', 'p', 'c', 'o'] {
        assert!(matches!(input::handle_key(&mut app, ch(k)), Effect::None));
        assert!(matches!(app.mode, ScreenMode::Main), "{k}");
    }
}

#[test]
fn search_opens_matching_groups_hides_empty_and_esc_clears() {
    let mut app = app();
    // Fold prod first: a match inside must still be shown.
    app.list_state.select(Some(group_row(&app, &tag("prod"))));
    input::handle_key(&mut app, key(KeyCode::Enter));

    input::handle_key(&mut app, ch('/'));
    input::handle_key(&mut app, ch('d'));
    input::handle_key(&mut app, ch('b'));
    let keys: Vec<_> = app.tree.groups.iter().map(|g| g.key.clone()).collect();
    assert_eq!(keys, vec![tag("db"), tag("prod")]);
    assert!(
        app.tree
            .groups
            .iter()
            .enumerate()
            .all(|(i, _)| app.tree.is_expanded(i))
    );
    assert_eq!(app.selected_server().unwrap().alias, "db-01");
    let s = screen(&mut app);
    assert!(s.contains("4 hosts"), "header counts all hosts: {s}");
    assert!(s.contains("/ db▏"), "{s}");

    // Enter keeps the filter; Esc in the tree clears it.
    input::handle_key(&mut app, key(KeyCode::Enter));
    assert!(matches!(app.mode, ScreenMode::Main));
    assert_eq!(app.search_query, "db");
    assert!(screen(&mut app).contains("Esc clear"));
    input::handle_key(&mut app, key(KeyCode::Esc));
    assert!(app.search_query.is_empty());
    assert_eq!(app.servers.len(), 4);
    // The fold from before the search is kept.
    let prod = app
        .tree
        .groups
        .iter()
        .position(|g| g.key == tag("prod"))
        .unwrap();
    assert!(!app.tree.is_expanded(prod));

    // Esc while typing drops the query too.
    input::handle_key(&mut app, ch('/'));
    input::handle_key(&mut app, ch('z'));
    assert!(screen(&mut app).contains("No hosts match `z` · Esc to clear search"));
    input::handle_key(&mut app, key(KeyCode::Esc));
    assert!(app.search_query.is_empty());
    assert!(matches!(app.mode, ScreenMode::Main));
}

#[test]
fn refresh_and_select_returns_to_the_same_row() {
    let mut app = app();
    select_in(&mut app, tag("prod"), "db-01");
    let row = app.list_state.selected();
    app.refresh_and_select("db-01");
    assert_eq!(
        app.list_state.selected(),
        row,
        "same group, not the first db-01 row"
    );
    assert_eq!(app.selected_group().unwrap().key, tag("prod"));
}

#[test]
fn empty_config_shows_hint() {
    let mut app = app_with(|v| v.clear());
    assert_eq!(app.list_state.selected(), None);
    let s = screen(&mut app);
    assert!(s.contains("No hosts yet · press a to add one"), "{s}");
    assert!(s.contains("0 hosts"));
}
