//! Background ping: one TCP connect per host, results kept by alias.
//!
//! A sweep pings every host that is reachable without a jump host, a few at a
//! time, and repeats every [`SWEEP_EVERY`] while auto ping is on. `g` pings the
//! selected host on demand. Results never block the UI: worker threads send
//! [`BgMsg::Ping`] and the loop applies them on the next frame.

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::domain::Server;
use crate::ports::ServerService;

use super::background::BgMsg;

/// Time between two background sweeps.
pub const SWEEP_EVERY: Duration = Duration::from_secs(60);
/// Hosts pinged at the same time during a sweep (a TCP connect costs little).
const WORKERS: usize = 32;
/// Give-up time per host in a sweep: an unreachable network must not hold it for long.
pub const SWEEP_TIMEOUT: Duration = Duration::from_secs(1);
/// Give-up time for `g`, where the user waits for one host.
pub const SINGLE_TIMEOUT: Duration = Duration::from_secs(3);
/// Latency from which the dot and the number turn yellow.
pub const SLOW: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PingStatus {
    /// Ping sent, no answer yet (an older result is replaced when it arrives).
    Pending,
    Up(Duration),
    Down(String),
}

/// Last ping result of every host, and the sweep schedule.
#[derive(Debug)]
pub struct PingBook {
    results: HashMap<String, PingStatus>,
    /// Background sweeps on (`:` → Toggle background ping).
    pub auto: bool,
    sweeping: bool,
    last_sweep: Option<Instant>,
}

impl Default for PingBook {
    fn default() -> Self {
        Self {
            results: HashMap::new(),
            auto: true,
            sweeping: false,
            last_sweep: None,
        }
    }
}

impl PingBook {
    pub fn get(&self, alias: &str) -> Option<&PingStatus> {
        self.results.get(alias)
    }

    pub fn set(&mut self, alias: &str, status: PingStatus) {
        self.results.insert(alias.to_string(), status);
    }

    /// Marks `alias` as waiting, keeping nothing of the old result.
    pub fn mark_pending(&mut self, alias: &str) {
        self.set(alias, PingStatus::Pending);
    }

    pub fn sweeping(&self) -> bool {
        self.sweeping
    }

    /// A sweep is due: auto on, none running, and the last one is old enough.
    pub fn sweep_due(&self, now: Instant) -> bool {
        self.auto
            && !self.sweeping
            && self
                .last_sweep
                .is_none_or(|t| now.duration_since(t) >= SWEEP_EVERY)
    }

    pub fn sweep_started(&mut self) {
        self.sweeping = true;
    }

    pub fn sweep_finished(&mut self, now: Instant) {
        self.sweeping = false;
        self.last_sweep = Some(now);
    }

    /// (online, down) among `aliases`.
    pub fn counts<'a>(&self, aliases: impl Iterator<Item = &'a str>) -> (usize, usize) {
        let mut up = 0;
        let mut down = 0;
        for a in aliases {
            match self.results.get(a) {
                Some(PingStatus::Up(_)) => up += 1,
                Some(PingStatus::Down(_)) => down += 1,
                _ => {}
            }
        }
        (up, down)
    }
}

/// Hosts behind `ProxyJump` / `ProxyCommand` are not pinged in the background:
/// a direct TCP connect would report them down when they are only reachable
/// through the jump host. `g` still pings them directly.
pub fn skipped_by_sweep(s: &Server) -> bool {
    !s.proxy_jump.trim().is_empty() || !s.proxy_command.trim().is_empty()
}

/// `12ms`, `<1ms`, `1.2s`.
pub fn format_latency(d: Duration) -> String {
    let ms = d.as_millis();
    if ms == 0 {
        "<1ms".to_string()
    } else if ms < 1000 {
        format!("{ms}ms")
    } else {
        format!("{:.1}s", d.as_secs_f64())
    }
}

fn result_msg(
    alias: String,
    (up, dur, err): (bool, Duration, Option<String>),
    announce: bool,
) -> BgMsg {
    let status = match err {
        Some(e) => PingStatus::Down(e),
        None if up => PingStatus::Up(dur),
        None => PingStatus::Down(String::new()),
    };
    BgMsg::Ping {
        alias,
        status,
        announce,
    }
}

/// Pings one host (`g`); the result also shows on the status line.
pub fn spawn_ping(svc: Arc<dyn ServerService>, tx: Sender<BgMsg>, srv: Server) {
    thread::spawn(move || {
        let res = svc.ping(&srv, SINGLE_TIMEOUT);
        let _ = tx.send(result_msg(srv.alias, res, true));
    });
}

/// Pings `servers`, at most [`WORKERS`] at a time, then sends `SweepDone`.
pub fn spawn_sweep(svc: Arc<dyn ServerService>, tx: Sender<BgMsg>, servers: Vec<Server>) {
    thread::spawn(move || {
        let queue = Arc::new(Mutex::new(VecDeque::from(servers)));
        let n = WORKERS
            .min(queue.lock().map(|q| q.len()).unwrap_or(0))
            .max(1);
        let workers: Vec<_> = (0..n)
            .map(|_| {
                let queue = Arc::clone(&queue);
                let svc = Arc::clone(&svc);
                let tx = tx.clone();
                thread::spawn(move || {
                    loop {
                        let next = queue.lock().ok().and_then(|mut q| q.pop_front());
                        let Some(srv) = next else { break };
                        let res = svc.ping(&srv, SWEEP_TIMEOUT);
                        if tx.send(result_msg(srv.alias, res, false)).is_err() {
                            break;
                        }
                    }
                })
            })
            .collect();
        for w in workers {
            let _ = w.join();
        }
        let _ = tx.send(BgMsg::SweepDone);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latency_format_and_sweep_schedule() {
        assert_eq!(format_latency(Duration::from_micros(300)), "<1ms");
        assert_eq!(format_latency(Duration::from_millis(18)), "18ms");
        assert_eq!(format_latency(Duration::from_millis(1240)), "1.2s");

        let mut book = PingBook::default();
        let t0 = Instant::now();
        assert!(book.sweep_due(t0), "first sweep runs at once");
        book.sweep_started();
        assert!(!book.sweep_due(t0), "never two sweeps at a time");
        book.sweep_finished(t0);
        assert!(!book.sweep_due(t0 + Duration::from_secs(5)));
        assert!(book.sweep_due(t0 + SWEEP_EVERY));
        book.auto = false;
        assert!(!book.sweep_due(t0 + SWEEP_EVERY * 2), "auto off: no sweep");
    }

    #[test]
    fn jump_hosts_are_left_to_g() {
        let mut s = Server::default();
        assert!(!skipped_by_sweep(&s));
        s.proxy_jump = "bastion".into();
        assert!(skipped_by_sweep(&s));
        s.proxy_jump.clear();
        s.proxy_command = "nc %h %p".into();
        assert!(skipped_by_sweep(&s));
    }
}
