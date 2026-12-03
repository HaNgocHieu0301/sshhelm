//! Work that runs on helper threads and reports back to the UI through `BgMsg`.

use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::thread;

use ratatui::style::Color;

use crate::domain::Server;
use crate::ports::ServerService;

use super::ping::PingStatus;
use super::theme::{ERR, OK};

/// Message from a background thread to the UI loop.
pub enum BgMsg {
    /// Show a temporary status-line message.
    Status(String, Color),
    /// Every host reloaded from disk; keep the selection close to `usize`.
    Refreshed(Vec<Server>, usize),
    /// Ping result of one host; `announce` also shows it on the status line (`g`).
    Ping {
        alias: String,
        status: PingStatus,
        announce: bool,
    },
    /// A background ping sweep finished.
    SweepDone,
}

/// Reload every host from disk (`r`); the UI applies search and sort.
pub fn spawn_refresh(svc: Arc<dyn ServerService>, tx: Sender<BgMsg>, prev_idx: usize) {
    thread::spawn(move || match svc.list_servers("") {
        Ok(servers) => {
            let _ = tx.send(BgMsg::Refreshed(servers, prev_idx));
        }
        Err(e) => {
            let _ = tx.send(BgMsg::Status(format!("Refresh failed: {e}"), ERR));
        }
    });
}

/// Stop every port forward of `alias` (`x`).
pub fn spawn_stop_forwarding(svc: Arc<dyn ServerService>, tx: Sender<BgMsg>, alias: String) {
    thread::spawn(move || {
        let msg = match svc.stop_forwarding(&alias) {
            Ok(()) => BgMsg::Status(format!("Stopped forwarding for {alias}"), OK),
            Err(e) => BgMsg::Status(format!("Failed to stop forwarding: {e}"), ERR),
        };
        let _ = tx.send(msg);
    });
}

/// Start a background port forward (`f`, mode "Only forward").
pub fn spawn_start_forward(
    svc: Arc<dyn ServerService>,
    tx: Sender<BgMsg>,
    alias: String,
    args: Vec<String>,
) {
    thread::spawn(move || match svc.start_forward(&alias, &args) {
        Ok(pid) => {
            let _ = tx.send(BgMsg::Status(
                format!("Port forwarding started (pid {pid})"),
                OK,
            ));
        }
        Err(e) => {
            let _ = tx.send(BgMsg::Status(format!("Forward failed: {e}"), ERR));
        }
    });
}
