//! Key handling. One file per [`ScreenMode`]; each handler returns the next mode
//! (if it changes) and an [`Effect`] the event loop must run.

mod help;
mod keys;
mod main_list;
mod modals;
mod palette;
pub(in crate::ui::tui) mod port_forward;
mod search;
mod server_form;

use std::path::PathBuf;

use crossterm::event::KeyEvent;

use super::keys::KeysState;
use super::state::{AppState, ScreenMode};

/// Something only the event loop can do, because it owns the terminal.
pub enum Effect {
    None,
    Quit,
    /// Leave the TUI, run an interactive command, then come back.
    Suspend(SuspendTask),
}

pub enum SuspendTask {
    /// `ssh <alias>`, then reload the list (last-seen / count changed).
    Ssh { alias: String },
    /// `ssh <args> <alias>` (port forward + SSH).
    SshWithArgs { alias: String, args: Vec<String> },
    /// Interactive `ssh-add <key>`, then back to the Keys screen on that key.
    SshAdd { key: String },
    /// Open the file defining `alias` in `$VISUAL` / `$EDITOR` / `vi` at `line`,
    /// then reload and reselect `alias`.
    OpenEditor {
        alias: String,
        file: PathBuf,
        line: usize,
    },
}

/// Result of a mode handler: `Some(mode)` switches screen, `None` keeps it.
pub(super) type Step = (Option<ScreenMode>, Effect);

pub fn handle_key(app: &mut AppState, key: KeyEvent) -> Effect {
    // Take the mode out so handlers can borrow both it and the rest of the state.
    let mut mode = std::mem::replace(&mut app.mode, ScreenMode::Main);
    let status_before = app.status_override.as_ref().map(|s| s.2);
    let (next, effect) = match &mut mode {
        ScreenMode::Main => main_list::handle(app, key),
        ScreenMode::Search => search::handle(app, key),
        ScreenMode::DeleteConfirm(srv) => modals::delete_confirm(app, srv, key),
        ScreenMode::EditTags { server, input } => modals::edit_tags(app, server, input, key),
        ScreenMode::PortForward(form) => port_forward::handle(app, form, key),
        ScreenMode::ServerForm(form) => server_form::handle(app, form, key),
        ScreenMode::ErrorModal(_) => modals::error(key),
        ScreenMode::ConfirmProd { server, action } => {
            modals::confirm_prod(app, server, action, key)
        }
        ScreenMode::Palette(p) => palette::handle(app, p, key),
        ScreenMode::Help(h) => help::handle(h, key),
        ScreenMode::SshError(info) => modals::ssh_error(app, info, key),
        ScreenMode::Keys(k) => keys::handle(app, k, key),
    };
    let next = match (next, &mode) {
        // The add form opened from the Keys screen goes back there when it closes.
        (Some(ScreenMode::Main), ScreenMode::ServerForm(form)) if app.keys_return.is_some() => {
            let opened_on = app.keys_return.take().unwrap_or_default();
            let ended_on = form
                .values
                .get("Keys")
                .and_then(|v| v.rsplit(',').next())
                .map(|t| t.trim().to_string())
                .unwrap_or_default();
            let select = if ended_on.is_empty() {
                opened_on
            } else {
                ended_on
            };
            Some(ScreenMode::Keys(KeysState::load(app, Some(&select))))
        }
        (next, _) => next,
    };
    // A message from before this key does not belong to the dialog it opens.
    let opens_dialog = matches!(mode, ScreenMode::Main)
        && next
            .as_ref()
            .is_some_and(|m| !matches!(m, ScreenMode::Main));
    if opens_dialog && app.status_override.as_ref().map(|s| s.2) == status_before {
        app.status_override = None;
    }
    app.mode = next.unwrap_or(mode);
    effect
}
