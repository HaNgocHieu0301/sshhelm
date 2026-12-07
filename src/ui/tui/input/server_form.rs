//! Keys in the add / edit server form (`a`, `e`). The form widget lives in
//! `crate::ui::server_form`; this only persists its result.

use std::path::Path;

use crossterm::event::KeyEvent;

use crate::key_files::{expand_key_path, pub_path_for};
use crate::ui::server_form::{FormAction, ServerForm};

use super::super::state::{AppState, ScreenMode};
use super::super::theme::{ERR, OK};
use super::{Effect, Step};

pub(super) fn shown_key_path(path: &Path, home: Option<&Path>) -> String {
    if let Some(h) = home {
        if let Ok(rel) = path.strip_prefix(h.join(".ssh")) {
            return format!("~/.ssh/{}", rel.display());
        }
        if let Ok(rel) = path.strip_prefix(h) {
            return format!("~/{}", rel.display());
        }
    }
    path.display().to_string()
}

pub(super) fn copy_pubkey(app: &mut AppState, keys: &str) {
    let token = keys.rsplit(',').next().unwrap_or("").trim();
    if token.is_empty() {
        app.set_status_temp("no public key".to_string(), ERR);
        return;
    }
    let abs = expand_key_path(token, app.home.as_deref());
    let name = abs.file_name().and_then(|n| n.to_str()).unwrap_or(token);
    let pub_path = pub_path_for(&abs);
    match std::fs::read_to_string(&pub_path) {
        Ok(text) => match arboard::Clipboard::new().and_then(|mut cb| cb.set_text(text)) {
            Ok(()) => app.set_status_temp(format!("copied {name}.pub"), OK),
            Err(_) => app.set_status_temp("Failed to copy to clipboard".to_string(), ERR),
        },
        Err(_) => app.set_status_temp(format!("no public key for {name}"), ERR),
    }
}

pub(super) fn redact(msg: &str, secret: &str) -> String {
    if secret.is_empty() {
        msg.to_string()
    } else {
        msg.replace(secret, "****")
    }
}

pub fn handle(app: &mut AppState, form: &mut ServerForm, key: KeyEvent) -> Step {
    let next_mode = match form.handle_key(key) {
        FormAction::None => None,
        FormAction::Cancel => Some(ScreenMode::Main),
        FormAction::CopyPubkey(keys) => {
            copy_pubkey(app, &keys);
            None
        }
        FormAction::Generate {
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
                    form.set_key_suggestions(app.service.key_candidates());
                    form.finish_generate(&shown_key_path(&abs, app.home.as_deref()));
                    app.set_status_temp("key created · y copy pubkey".to_string(), OK);
                }
                Err(e) => form.set_generate_error(redact(&e, &passphrase)),
            }
            None
        }
        FormAction::Save(server, original) => {
            let res = if let Some(ref orig) = *original {
                app.service.update_server(orig, &server)
            } else {
                app.service.add_server(&server)
            };
            match res {
                Ok(()) => {
                    // Land on the saved host (new or renamed).
                    app.refresh_and_select(&server.alias);
                    let verb = if original.is_some() { "Saved" } else { "Added" };
                    app.set_status_temp(format!("{verb} {}", server.alias), OK);
                    Some(ScreenMode::Main)
                }
                // Keep the form and what was typed so the user can fix and retry.
                Err(e) => {
                    form.set_save_error(format!("Save failed: {e}"));
                    None
                }
            }
        }
    };
    (next_mode, Effect::None)
}
