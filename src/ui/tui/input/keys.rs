//! Keys screen (`K`): move, filter, add a host from a key, generate, copy the
//! public key, `ssh-add`.

use crossterm::event::{KeyCode, KeyEvent};

use crate::key_files::expand_key_path;
use crate::ui::server_form::{KeyGen, KeyGenAction, ServerFormMode};

use super::super::help::HelpState;
use super::super::keys::{KeysState, alias_from_key_name};
use super::super::state::{AppState, ScreenMode};
use super::super::theme::OK;
use super::server_form::{copy_pubkey, redact, shown_key_path};
use super::{Effect, Step, SuspendTask};

pub fn handle(app: &mut AppState, keys: &mut KeysState, key: KeyEvent) -> Step {
    if let Some(g) = keys.key_gen.as_mut() {
        match g.handle_key(key, app.home.as_deref()) {
            KeyGenAction::None => return (None, Effect::None),
            KeyGenAction::Cancel => {
                keys.key_gen = None;
                return (None, Effect::None);
            }
            KeyGenAction::Generate {
                path,
                key_type,
                comment,
                passphrase,
                overwrite,
            } => {
                let abs = expand_key_path(&path, app.home.as_deref());
                match app
                    .service
                    .generate_key(&abs, key_type, &comment, &passphrase, overwrite)
                {
                    Ok(()) => {
                        let shown = shown_key_path(&abs, app.home.as_deref());
                        app.key_cache.remove(&shown);
                        let reloaded = KeysState::load(app, Some(&shown));
                        app.set_status_temp("key created · y copy pubkey".to_string(), OK);
                        return (Some(ScreenMode::Keys(reloaded)), Effect::None);
                    }
                    Err(e) => {
                        g.error = Some(redact(&e, &passphrase));
                        return (None, Effect::None);
                    }
                }
            }
        }
    }
    if keys.filtering {
        match key.code {
            KeyCode::Esc => {
                keys.filter.clear();
                keys.filtering = false;
                keys.idx = 0;
            }
            KeyCode::Enter => keys.filtering = false,
            KeyCode::Backspace => {
                keys.filter.pop();
                keys.idx = 0;
            }
            KeyCode::Up => keys.move_by(-1),
            KeyCode::Down => keys.move_by(1),
            KeyCode::Char(c) => {
                keys.filter.push(c);
                keys.idx = 0;
            }
            _ => {}
        }
        return (None, Effect::None);
    }
    let next = match key.code {
        KeyCode::Esc if !keys.filter.is_empty() => {
            keys.filter.clear();
            keys.idx = 0;
            None
        }
        KeyCode::Esc
        | KeyCode::Char('q')
        | KeyCode::Char('K')
        | KeyCode::Tab
        | KeyCode::Char('1') => Some(app.close_keys()),
        KeyCode::Char('/') => {
            keys.filtering = true;
            None
        }
        KeyCode::Char('?') => Some(ScreenMode::Help(HelpState {
            keys: Some(keys.clone()),
            ..Default::default()
        })),
        KeyCode::Up | KeyCode::Char('k') => {
            keys.move_by(-1);
            None
        }
        KeyCode::Down | KeyCode::Char('j') => {
            keys.move_by(1);
            None
        }
        KeyCode::PageUp => {
            keys.move_by(-10);
            None
        }
        KeyCode::PageDown => {
            keys.move_by(10);
            None
        }
        KeyCode::Home => {
            keys.idx = 0;
            None
        }
        KeyCode::End => {
            keys.select_last();
            None
        }
        KeyCode::Enter | KeyCode::Char('a') => keys.selected().cloned().map(|k| {
            let servers = app.all_servers.clone();
            let alias = alias_from_key_name(k.name(), &servers);
            let mut mode = app.server_form(ServerFormMode::Add, None);
            if let ScreenMode::ServerForm(form) = &mut mode {
                form.prefill_key(&k.path, alias.as_deref());
            }
            app.keys_return = Some(k.path);
            mode
        }),
        KeyCode::Char('g') => {
            keys.key_gen = Some(KeyGen::suggest_free(app.home.as_deref()));
            None
        }
        KeyCode::Char('y') => {
            if let Some(k) = keys.selected() {
                let path = k.path.clone();
                copy_pubkey(app, &path);
            }
            None
        }
        KeyCode::Char('s') => {
            if let Some(k) = keys.selected() {
                return (
                    None,
                    Effect::Suspend(SuspendTask::SshAdd {
                        key: k.path.clone(),
                    }),
                );
            }
            None
        }
        _ => None,
    };
    (next, Effect::None)
}
