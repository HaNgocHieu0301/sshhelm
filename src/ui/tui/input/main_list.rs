//! Keys on the main screen (server list focused).

use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent};

use crate::domain::Server;
use crate::ui::server_form::ServerFormMode;
use crate::ui::tree::Row;
use crate::ui::utils::build_ssh_command;

use super::super::background;
use super::super::help::HelpState;
use super::super::palette::Palette;
use super::super::state::{AppState, PortForwardForm, ProdAction, ScreenMode};
use super::super::theme::{ERR, OK};
use super::{Effect, Step, SuspendTask};

pub fn handle(app: &mut AppState, key: KeyEvent) -> Step {
    let mut next_mode = None;
    let mut effect = Effect::None;

    match key.code {
        KeyCode::Char('q') => effect = Effect::Quit,
        KeyCode::Char(':') => next_mode = Some(ScreenMode::Palette(Palette::default())),
        KeyCode::Char('?') => next_mode = Some(ScreenMode::Help(HelpState::default())),
        KeyCode::Char('/') => next_mode = Some(ScreenMode::Search),
        KeyCode::Char('K') | KeyCode::Tab | KeyCode::Char('2') => next_mode = Some(app.open_keys()),
        KeyCode::Char('j') | KeyCode::Down => select_next(app),
        KeyCode::Char('k') | KeyCode::Up => select_prev(app),
        KeyCode::Enter => match app.selected_row() {
            Some(Row::Group(g)) => {
                let open = app.tree.is_expanded(g);
                app.set_group_expanded(!open);
            }
            Some(Row::Host { .. }) => {
                if let Some(srv) = app.selected_server() {
                    if srv.is_prod() {
                        next_mode = Some(ScreenMode::ConfirmProd {
                            server: srv,
                            action: ProdAction::Ssh,
                        });
                    } else {
                        effect = Effect::Suspend(SuspendTask::Ssh { alias: srv.alias });
                    }
                }
            }
            None => {}
        },
        KeyCode::Char(' ') => {
            if let Some(Row::Group(g)) = app.selected_row() {
                let open = app.tree.is_expanded(g);
                app.set_group_expanded(!open);
            }
        }
        KeyCode::Left | KeyCode::Char('h') => match app.selected_row() {
            Some(Row::Host { group, .. }) => {
                let row = app.tree.row_of_group(group);
                app.list_state.select(row);
            }
            Some(Row::Group(g)) if app.tree.is_expanded(g) => app.set_group_expanded(false),
            _ => {}
        },
        KeyCode::Right | KeyCode::Char('l') => {
            if let Some(Row::Group(g)) = app.selected_row() {
                if app.tree.is_expanded(g) {
                    if app.tree.groups[g].hosts.is_empty() {
                        return (next_mode, effect);
                    }
                    let next = app.list_state.selected().map(|i| i + 1);
                    app.list_state.select(next);
                } else {
                    app.set_group_expanded(true);
                }
            }
        }
        KeyCode::Char('v') => {
            // The pane title shows the new view; no status message needed.
            app.toggle_view();
        }
        KeyCode::Esc => {
            if !app.search_query.is_empty() {
                app.search_query.clear();
                app.refilter();
            }
        }
        KeyCode::Char('p') => {
            if let Some(srv) = app.selected_server() {
                let pinned = srv.pinned_at.is_none();
                let _ = app.service.set_pinned(&srv.alias, pinned);
                app.refresh_servers();
            }
        }
        KeyCode::Char('s') => {
            app.sort_mode = app.sort_mode.toggle_field();
            app.set_status_temp(format!("Sort: {}", app.sort_mode.as_str()), OK);
            app.refilter();
        }
        KeyCode::Char('S') => {
            app.sort_mode = app.sort_mode.reverse();
            app.set_status_temp(format!("Sort: {}", app.sort_mode.as_str()), OK);
            app.refilter();
        }
        KeyCode::Char('c') => {
            if let Some(srv) = app.selected_server() {
                let cmd = build_ssh_command(&srv);
                match arboard::Clipboard::new().and_then(|mut cb| cb.set_text(cmd.clone())) {
                    Ok(()) => app.set_status_temp(format!("Copied: {cmd}"), OK),
                    Err(_) => app.set_status_temp("Failed to copy to clipboard".to_string(), OK),
                }
            }
        }
        KeyCode::Char('g') => {
            if let Some(srv) = app.selected_server() {
                app.ping_now(srv);
            }
        }
        KeyCode::Char('r') => {
            let prev_idx = app.list_state.selected().unwrap_or(0);
            app.set_status_temp("Refreshing…".to_string(), OK);
            background::spawn_refresh(Arc::clone(&app.service), app.bg_tx.clone(), prev_idx);
        }
        KeyCode::Char('a') => {
            next_mode = Some(app.server_form(ServerFormMode::Add, None));
        }
        KeyCode::Char('e') => {
            if let Some(srv) = app.selected_server()
                && !refuse_read_only(app, &srv, "edit")
            {
                next_mode = Some(if srv.is_prod() {
                    ScreenMode::ConfirmProd {
                        server: srv,
                        action: ProdAction::Edit,
                    }
                } else {
                    app.server_form(ServerFormMode::Edit, Some(srv))
                });
            }
        }
        KeyCode::Char('d') => {
            if let Some(srv) = app.selected_server()
                && !refuse_read_only(app, &srv, "delete")
            {
                next_mode = Some(ScreenMode::DeleteConfirm(srv));
            }
        }
        KeyCode::Char('o') => {
            if let Some(srv) = app.selected_server() {
                if srv.source.file.as_os_str().is_empty() {
                    app.set_status_temp(format!("No source file known for {}", srv.alias), ERR);
                } else {
                    effect = Effect::Suspend(SuspendTask::OpenEditor {
                        alias: srv.alias,
                        file: srv.source.file,
                        line: srv.source.line,
                    });
                }
            }
        }
        KeyCode::Char('t') => {
            if let Some(srv) = app.selected_server() {
                let input = srv.tags.join(", ");
                next_mode = Some(ScreenMode::EditTags { server: srv, input });
            }
        }
        KeyCode::Char('f') => {
            if let Some(srv) = app.selected_server() {
                next_mode = Some(ScreenMode::PortForward(PortForwardForm::new(srv)));
            }
        }
        KeyCode::Char('x') => {
            if let Some(srv) = app.selected_server() {
                background::spawn_stop_forwarding(
                    Arc::clone(&app.service),
                    app.bg_tx.clone(),
                    srv.alias,
                );
            }
        }
        _ => {}
    }

    (next_mode, effect)
}

/// Shows why `action` is not allowed on a host from a read-only file.
/// Returns `true` when the action must be skipped.
pub(super) fn refuse_read_only(app: &mut AppState, srv: &Server, action: &str) -> bool {
    if !srv.source.read_only {
        return false;
    }
    let label = srv.source.label(app.home.as_deref());
    app.set_status_temp(
        format!(
            "Cannot {action} {}: {label} is read-only · o: open in editor",
            srv.alias
        ),
        ERR,
    );
    true
}

/// Moves the selection down, wrapping to the top.
fn select_next(app: &mut AppState) {
    if !app.tree.rows.is_empty() {
        let cur = app.list_state.selected().unwrap_or(0);
        let next = if cur + 1 < app.tree.rows.len() {
            cur + 1
        } else {
            0
        };
        app.list_state.select(Some(next));
    }
}

/// Moves the selection up, wrapping to the bottom.
fn select_prev(app: &mut AppState) {
    if !app.tree.rows.is_empty() {
        let cur = app.list_state.selected().unwrap_or(0);
        let prev = if cur > 0 {
            cur - 1
        } else {
            app.tree.rows.len() - 1
        };
        app.list_state.select(Some(prev));
    }
}
