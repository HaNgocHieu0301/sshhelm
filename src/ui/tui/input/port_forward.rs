//! Keys in the port-forwarding modal (`f`).

use std::sync::Arc;

use crossterm::event::{KeyCode, KeyEvent};

use crate::ui::validation::{validate_bind_address, validate_host, validate_port};

use super::super::background;
use super::super::state::{AppState, PortForwardForm, ProdAction, ScreenMode};
use super::super::theme::ERR;
use super::{Effect, Step, SuspendTask};

/// Number of focusable rows in the modal.
const FIELDS: usize = 6;

pub fn handle(app: &mut AppState, pf: &mut PortForwardForm, key: KeyEvent) -> Step {
    let mut next_mode = None;
    let mut effect = Effect::None;

    match key.code {
        KeyCode::Esc => next_mode = Some(ScreenMode::Main),
        KeyCode::Tab | KeyCode::Down => pf.field_idx = (pf.field_idx + 1) % FIELDS,
        KeyCode::BackTab | KeyCode::Up => {
            pf.field_idx = if pf.field_idx == 0 {
                FIELDS - 1
            } else {
                pf.field_idx - 1
            };
        }
        KeyCode::Left if pf.field_idx == 0 => {
            pf.ft_idx = if pf.ft_idx == 0 { 2 } else { pf.ft_idx - 1 };
        }
        KeyCode::Right if pf.field_idx == 0 => pf.ft_idx = (pf.ft_idx + 1) % 3,
        KeyCode::Left | KeyCode::Right if pf.field_idx == 5 => pf.mode_idx = (pf.mode_idx + 1) % 2,
        KeyCode::Backspace => match pf.field_idx {
            1 => {
                pf.port.pop();
            }
            2 if pf.ft_idx != 2 => {
                pf.host.pop();
            }
            3 if pf.ft_idx != 2 => {
                pf.host_port.pop();
            }
            4 => {
                pf.bind_addr.pop();
            }
            _ => {}
        },
        KeyCode::Char(c) => match pf.field_idx {
            1 => pf.port.push(c),
            2 if pf.ft_idx != 2 => pf.host.push(c),
            3 if pf.ft_idx != 2 => pf.host_port.push(c),
            4 => pf.bind_addr.push(c),
            _ => {}
        },
        KeyCode::Enter => match build_forward_args(pf) {
            Ok(args) => {
                // Drop an earlier "Invalid …" from this form.
                app.status_override = None;
                let action = if pf.mode_idx == 0 {
                    ProdAction::StartForward(args)
                } else {
                    ProdAction::SshWithArgs(args)
                };
                if pf.server.is_prod() {
                    next_mode = Some(ScreenMode::ConfirmProd {
                        server: pf.server.clone(),
                        action,
                    });
                } else {
                    effect = start(app, &pf.server.alias, action);
                    next_mode = Some(ScreenMode::Main);
                }
            }
            Err(msg) => app.set_status_temp(msg, ERR),
        },
        _ => {}
    }

    (next_mode, effect)
}

/// Runs a validated forward: in the background, or with an interactive ssh.
pub(super) fn start(app: &mut AppState, alias: &str, action: ProdAction) -> Effect {
    match action {
        ProdAction::StartForward(args) => {
            background::spawn_start_forward(
                Arc::clone(&app.service),
                app.bg_tx.clone(),
                alias.to_string(),
                args,
            );
            Effect::None
        }
        ProdAction::SshWithArgs(args) => Effect::Suspend(SuspendTask::SshWithArgs {
            alias: alias.to_string(),
            args,
        }),
        ProdAction::Ssh | ProdAction::Edit => Effect::None,
    }
}

/// A forward port cannot be left empty (ssh would reject `-L 8080:host:`).
fn required_port(port: &str) -> Result<(), String> {
    if port.is_empty() {
        return Err("required".to_string());
    }
    validate_port(port)
}

/// Host part of `-L`/`-R`: an IP (IPv6 is bracketed for ssh) or a hostname of
/// letters, digits, `.`, `-` and `_` only.
fn forward_host(host: &str) -> Result<String, String> {
    let bare = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    if let Ok(ip) = bare.parse::<std::net::IpAddr>() {
        return Ok(if ip.is_ipv6() {
            format!("[{bare}]")
        } else {
            bare.to_string()
        });
    }
    validate_host(host)?;
    if let Some(c) = host
        .chars()
        .find(|c| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')))
    {
        return Err(format!("'{c}' is not allowed in a hostname"));
    }
    Ok(host.to_string())
}

/// Validates the form and builds the `-L` / `-R` / `-D` ssh arguments.
pub(in crate::ui::tui) fn build_forward_args(pf: &PortForwardForm) -> Result<Vec<String>, String> {
    let port = pf.port.trim();
    let bind_addr = pf.bind_addr.trim();
    required_port(port).map_err(|e| format!("Invalid port: {e}"))?;
    if !bind_addr.is_empty() {
        validate_bind_address(bind_addr).map_err(|e| format!("Invalid bind address: {e}"))?;
    }

    if pf.ft_idx == 2 {
        let spec = if bind_addr.is_empty() {
            port.to_string()
        } else {
            format!("{bind_addr}:{port}")
        };
        return Ok(vec!["-D".to_string(), spec]);
    }

    let host = forward_host(pf.host.trim()).map_err(|e| format!("Invalid host: {e}"))?;
    let host_port = pf.host_port.trim();
    required_port(host_port).map_err(|e| format!("Invalid host port: {e}"))?;
    let base = format!("{port}:{host}:{host_port}");
    let spec = if bind_addr.is_empty() {
        base
    } else {
        format!("{bind_addr}:{base}")
    };
    let flag = if pf.ft_idx == 0 { "-L" } else { "-R" };
    Ok(vec![flag.to_string(), spec])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Server;

    fn form(port: &str, host: &str, host_port: &str) -> PortForwardForm {
        let mut pf = PortForwardForm::new(Server::default());
        pf.port = port.into();
        pf.host = host.into();
        pf.host_port = host_port.into();
        pf
    }

    #[test]
    fn rejects_bad_host_and_empty_ports() {
        let err = |pf: PortForwardForm| build_forward_args(&pf).unwrap_err();
        assert!(err(form("8080", "localhost!", "80")).starts_with("Invalid host:"));
        assert_eq!(
            err(form("8080", "localhost", "")),
            "Invalid host port: required"
        );
        assert_eq!(err(form("", "localhost", "80")), "Invalid port: required");
        let mut dynamic = form("", "", "");
        dynamic.ft_idx = 2;
        assert_eq!(
            build_forward_args(&dynamic).unwrap_err(),
            "Invalid port: required"
        );
    }

    #[test]
    fn builds_local_remote_and_ipv6_specs() {
        let ok = |pf: PortForwardForm| build_forward_args(&pf).unwrap();
        assert_eq!(
            ok(form("8080", "db.internal", "5432")),
            ["-L", "8080:db.internal:5432"]
        );
        assert_eq!(ok(form("8080", "::1", "80")), ["-L", "8080:[::1]:80"]);
        let mut remote = form("9000", "10.0.0.2", "22");
        remote.ft_idx = 1;
        remote.bind_addr = "127.0.0.1".into();
        assert_eq!(ok(remote), ["-R", "127.0.0.1:9000:10.0.0.2:22"]);
    }
}
