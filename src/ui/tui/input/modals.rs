//! Keys in the small modals: delete confirm, edit tags, error, ssh error.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::domain::Server;

use crate::ui::server_form::ServerFormMode;

use super::super::ssh_error::SshErrorInfo;
use super::super::state::{AppState, ProdAction, ScreenMode};
use super::super::theme::{ERR, OK};
use super::{Effect, Step, SuspendTask};

/// Only `d` deletes; Enter is ignored so a stray key cannot delete a host.
pub fn delete_confirm(app: &mut AppState, srv: &Server, key: KeyEvent) -> Step {
    let mut next_mode = None;
    match key.code {
        KeyCode::Char('c' | 'C' | 'n' | 'N') | KeyCode::Esc => {
            next_mode = Some(ScreenMode::Main);
        }
        KeyCode::Char('d') | KeyCode::Char('D') => {
            next_mode = Some(match app.service.delete_server(srv) {
                Ok(()) => {
                    app.refresh_servers();
                    ScreenMode::Main
                }
                Err(e) => ScreenMode::ErrorModal(format!("Delete failed: {e}")),
            });
        }
        _ => {}
    }
    (next_mode, Effect::None)
}

pub fn edit_tags(app: &mut AppState, server: &Server, input: &mut String, key: KeyEvent) -> Step {
    let mut next_mode = None;
    match key.code {
        KeyCode::Esc => next_mode = Some(ScreenMode::Main),
        KeyCode::Enter => {
            let mut new_server = server.clone();
            new_server.tags = input
                .split(',')
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect();
            next_mode = Some(match app.service.update_server(server, &new_server) {
                Ok(()) => {
                    app.refresh_servers();
                    app.set_status_temp("Tags updated".to_string(), OK);
                    ScreenMode::Main
                }
                Err(e) => ScreenMode::ErrorModal(format!("Saving tags failed: {e}")),
            });
        }
        KeyCode::Backspace => {
            input.pop();
        }
        KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => input.clear(),
        KeyCode::Char(_) if key.modifiers.contains(KeyModifiers::CONTROL) => {}
        KeyCode::Char(c) => input.push(c),
        _ => {}
    }
    (next_mode, Effect::None)
}

/// PROD dialog: only `y` goes ahead (a stray Enter must not connect);
/// `n` / `Esc` cancel and stay on the main screen. Other keys are ignored.
pub fn confirm_prod(
    app: &mut AppState,
    server: &Server,
    action: &ProdAction,
    key: KeyEvent,
) -> Step {
    match key.code {
        KeyCode::Char('y') | KeyCode::Char('Y') => match action {
            ProdAction::Ssh => (
                Some(ScreenMode::Main),
                Effect::Suspend(SuspendTask::Ssh {
                    alias: server.alias.clone(),
                }),
            ),
            ProdAction::Edit => (
                Some(app.server_form(ServerFormMode::Edit, Some(server.clone()))),
                Effect::None,
            ),
            ProdAction::SshWithArgs(_) | ProdAction::StartForward(_) => {
                let effect = super::port_forward::start(app, &server.alias, action.clone());
                (Some(ScreenMode::Main), effect)
            }
        },
        KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
            app.set_status_temp(format!("Cancelled: {}", server.alias), OK);
            (Some(ScreenMode::Main), Effect::None)
        }
        _ => (None, Effect::None),
    }
}

pub fn error(key: KeyEvent) -> Step {
    if matches!(key.code, KeyCode::Esc | KeyCode::Enter) {
        (Some(ScreenMode::Main), Effect::None)
    } else {
        (None, Effect::None)
    }
}

/// "Can't connect" popup: `r` retries (PROD still asks `y`), `c` copies the
/// error, Esc / Enter close.
pub fn ssh_error(app: &mut AppState, info: &SshErrorInfo, key: KeyEvent) -> Step {
    match key.code {
        KeyCode::Esc | KeyCode::Enter => (Some(ScreenMode::Main), Effect::None),
        KeyCode::Char('c') => {
            let text = info.clipboard_text();
            match arboard::Clipboard::new().and_then(|mut cb| cb.set_text(text)) {
                Ok(()) => app.set_status_temp("Copied error".to_string(), OK),
                Err(_) => app.set_status_temp("Failed to copy to clipboard".to_string(), ERR),
            }
            (None, Effect::None)
        }
        KeyCode::Char('r') => retry(app, info),
        _ => (None, Effect::None),
    }
}

/// The same ssh again, through the PROD confirm when the host is PROD.
pub(super) fn retry(app: &mut AppState, info: &SshErrorInfo) -> Step {
    let action = match &info.args {
        Some(args) => ProdAction::SshWithArgs(args.clone()),
        None => ProdAction::Ssh,
    };
    let server = app
        .all_servers
        .iter()
        .find(|s| s.alias == info.alias)
        .cloned();
    if let Some(server) = server.filter(|s| s.is_prod()) {
        return (
            Some(ScreenMode::ConfirmProd { server, action }),
            Effect::None,
        );
    }
    let effect = match action {
        ProdAction::Ssh => Effect::Suspend(SuspendTask::Ssh {
            alias: info.alias.clone(),
        }),
        other => super::port_forward::start(app, &info.alias, other),
    };
    (Some(ScreenMode::Main), effect)
}
