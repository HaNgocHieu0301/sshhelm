use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

use regex::Regex;

use crate::domain::{ConfigFileInfo, Server};
use crate::ports::{AppResult, ServerRepository, ServerService, SshExit};

pub struct ServerServiceImpl {
    repo: Arc<dyn ServerRepository>,
    forwards: Arc<Mutex<HashMap<String, Vec<u32>>>>,
    /// `ssh -G` host and port by alias; cleared whenever the config is loaded again.
    destinations: Mutex<HashMap<String, (String, i32)>>,
}

impl ServerServiceImpl {
    pub fn new(repo: Arc<dyn ServerRepository>) -> Self {
        Self {
            repo,
            forwards: Arc::new(Mutex::new(HashMap::new())),
            destinations: Mutex::new(HashMap::new()),
        }
    }

    /// Host and port ssh would connect to: `ssh -G` (cached), else the config values.
    fn destination(&self, server: &Server) -> (String, i32) {
        let cached = self
            .destinations
            .lock()
            .ok()
            .and_then(|m| m.get(&server.alias).cloned());
        if let Some(d) = cached {
            return d;
        }
        if let Some(d) = resolve_ssh_destination(&server.alias, &self.config_args()) {
            if let Ok(mut m) = self.destinations.lock() {
                m.insert(server.alias.clone(), d.clone());
            }
            return d;
        }
        let h = if server.host.trim().is_empty() {
            server.alias.clone()
        } else {
            server.host.trim().to_string()
        };
        (h, if server.port > 0 { server.port } else { 22 })
    }

    /// `-F <file>` when the app is not on ssh's default config, else nothing.
    fn config_args(&self) -> Vec<String> {
        ssh_config_args(self.repo.custom_config_path().as_deref())
    }
}

/// `["-F", file]` for a non-default config, else empty.
pub fn ssh_config_args(custom: Option<&std::path::Path>) -> Vec<String> {
    match custom {
        Some(p) => vec!["-F".to_string(), p.to_string_lossy().into_owned()],
        None => Vec::new(),
    }
}

pub fn validate_server(srv: &Server) -> AppResult<()> {
    if srv.alias.trim().is_empty() {
        return Err("alias is required".to_string());
    }
    let alias_re = Regex::new(r"^[A-Za-z0-9_.-]+$").expect("valid regex");
    if !alias_re.is_match(&srv.alias) {
        return Err("alias may contain letters, digits, dot, dash, underscore".to_string());
    }
    if srv.host.trim().is_empty() {
        return Err("Host/IP is required".to_string());
    }
    if srv.host.parse::<IpAddr>().is_err() {
        if srv.host.contains(' ') {
            return Err("host must not contain spaces".to_string());
        }
        let host_re = Regex::new(r"^[A-Za-z0-9.-]+$").expect("valid regex");
        if !host_re.is_match(&srv.host) {
            return Err("host contains invalid characters".to_string());
        }
        if srv.host.starts_with('.') || srv.host.ends_with('.') {
            return Err("host must not start or end with a dot".to_string());
        }
        for lbl in srv.host.split('.') {
            if lbl.is_empty() {
                return Err("host must not contain empty labels".to_string());
            }
            if lbl.starts_with('-') || lbl.ends_with('-') {
                return Err("hostname labels must not start or end with a hyphen".to_string());
            }
        }
    }
    if srv.port != 0 && (srv.port < 1 || srv.port > 65535) {
        return Err("port must be a number between 1 and 65535".to_string());
    }
    Ok(())
}

impl ServerService for ServerServiceImpl {
    fn list_servers(&self, query: &str) -> AppResult<Vec<Server>> {
        if query.is_empty()
            && let Ok(mut m) = self.destinations.lock()
        {
            m.clear();
        }
        let mut servers = self.repo.list_servers(query).map_err(|e| {
            tracing::error!(error = %e, "failed to list servers");
            e
        })?;

        servers.sort_by(|a, b| {
            let pi = a.pinned_at.is_some();
            let pj = b.pinned_at.is_some();
            if pi != pj {
                return pj.cmp(&pi);
            }
            if pi && pj {
                return b.pinned_at.cmp(&a.pinned_at);
            }
            a.alias.cmp(&b.alias)
        });

        Ok(servers)
    }

    fn update_server(&self, server: &Server, new_server: &Server) -> AppResult<()> {
        if let Err(e) = validate_server(new_server) {
            tracing::warn!(error = %e, alias = %new_server.alias, "validation failed on update");
            return Err(e);
        }
        self.repo.update_server(server, new_server).map_err(|e| {
            tracing::error!(error = %e, alias = %server.alias, "failed to update server");
            e
        })
    }

    fn add_server(&self, server: &Server) -> AppResult<()> {
        if let Err(e) = validate_server(server) {
            tracing::warn!(error = %e, alias = %server.alias, "validation failed on add");
            return Err(e);
        }
        self.repo.add_server(server).map_err(|e| {
            tracing::error!(error = %e, alias = %server.alias, "failed to add server");
            e
        })
    }

    fn delete_server(&self, server: &Server) -> AppResult<()> {
        self.repo.delete_server(server).map_err(|e| {
            tracing::error!(error = %e, alias = %server.alias, "failed to delete server");
            e
        })
    }

    fn set_pinned(&self, alias: &str, pinned: bool) -> AppResult<()> {
        self.repo.set_pinned(alias, pinned).map_err(|e| {
            tracing::error!(error = %e, alias = %alias, pinned = pinned, "failed to set pin state");
            e
        })
    }

    fn ssh(&self, alias: &str) -> AppResult<SshExit> {
        self.ssh_with_args(alias, &[])
    }

    fn ssh_with_args(&self, alias: &str, extra_args: &[String]) -> AppResult<SshExit> {
        tracing::info!(alias = %alias, args = ?extra_args, "ssh start");
        let mut cmd = Command::new("ssh");
        cmd.args(self.config_args()).args(extra_args).arg(alias);
        let exit = run_interactive(&mut cmd).map_err(|e| {
            tracing::error!(alias = %alias, error = %e, "ssh command failed");
            format!("failed to start ssh: {e}")
        })?;
        if exit.code == Some(0) {
            if let Err(e) = self.repo.record_ssh(alias) {
                tracing::error!(alias = %alias, error = %e, "failed to record ssh metadata");
            }
        } else {
            tracing::warn!(alias = %alias, code = ?exit.code, "ssh exited with an error");
        }
        tracing::info!(alias = %alias, "ssh end");
        Ok(exit)
    }

    fn start_forward(&self, alias: &str, extra_args: &[String]) -> AppResult<u32> {
        let mut cmd = Command::new("ssh");
        cmd.args(self.config_args())
            .args(extra_args)
            .arg("-N")
            .arg(alias)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());

        #[cfg(unix)]
        {
            // SAFETY: setsid() is async-signal-safe and detaches the child process into a new session.
            unsafe {
                cmd.pre_exec(|| {
                    libc::setsid();
                    Ok(())
                });
            }
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("failed to start ssh: {e}"))?;
        let pid = child.id();

        {
            let mut map = self.forwards.lock().expect("forwards mutex poisoned");
            map.entry(alias.to_string()).or_default().push(pid);
        }

        let forwards = Arc::clone(&self.forwards);
        let alias_owned = alias.to_string();
        thread::spawn(move || {
            let _ = child.wait();
            let mut map = forwards.lock().expect("forwards mutex poisoned");
            if let Some(pids) = map.get_mut(&alias_owned) {
                pids.retain(|&p| p != pid);
                if pids.is_empty() {
                    map.remove(&alias_owned);
                }
            }
        });

        Ok(pid)
    }

    fn stop_forwarding(&self, alias: &str) -> AppResult<()> {
        let pids = {
            let mut map = self.forwards.lock().expect("forwards mutex poisoned");
            map.remove(alias).unwrap_or_default()
        };

        if pids.is_empty() {
            return Ok(());
        }

        #[cfg(unix)]
        {
            let mut errs = Vec::new();
            for pid in pids {
                // SAFETY: sending SIGTERM to a spawned child PID.
                let rc = unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) };
                if rc != 0 {
                    // SAFETY: sending SIGKILL to a spawned child PID after SIGTERM failed.
                    let rc_kill = unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) };
                    if rc_kill != 0 {
                        errs.push(format!("failed to kill pid {pid}"));
                    }
                }
            }
            if !errs.is_empty() {
                return Err(format!("errors stopping forwards: {}", errs.join(", ")));
            }
        }

        Ok(())
    }

    fn is_forwarding(&self, alias: &str) -> bool {
        let map = self.forwards.lock().expect("forwards mutex poisoned");
        map.get(alias).map(|v| !v.is_empty()).unwrap_or(false)
    }

    fn config_warnings(&self) -> Vec<String> {
        self.repo.config_warnings()
    }

    fn config_files(&self) -> Vec<ConfigFileInfo> {
        self.repo.config_files()
    }

    fn config_indent(&self) -> usize {
        self.repo.config_indent()
    }

    fn key_candidates(&self) -> Vec<crate::key_files::KeyCandidate> {
        let Some(home) = crate::key_files::home_dir() else {
            return Vec::new();
        };
        crate::key_files::identity_file_candidates(&home.join(".ssh"), Some(&home))
    }

    fn key_stamp(&self, key_path: &str) -> Option<std::time::SystemTime> {
        let home = crate::key_files::home_dir();
        let pub_path = crate::key_files::pub_path_for(&crate::key_files::expand_key_path(
            key_path,
            home.as_deref(),
        ));
        std::fs::metadata(pub_path).and_then(|m| m.modified()).ok()
    }

    fn key_fingerprint(&self, key_path: &str) -> Option<crate::key_files::KeyFingerprint> {
        let home = crate::key_files::home_dir();
        crate::key_files::public_key_fingerprint(key_path, home.as_deref())
    }

    fn agent_fingerprints(&self) -> Option<Vec<String>> {
        crate::key_files::agent_fingerprints()
    }

    fn ssh_add(&self, key_path: &str) -> AppResult<i32> {
        let home = crate::key_files::home_dir();
        let path = crate::key_files::expand_key_path(key_path, home.as_deref());
        let status = std::process::Command::new("ssh-add")
            .arg(&path)
            .status()
            .map_err(|e| format!("cannot run ssh-add: {e}"))?;
        Ok(status.code().unwrap_or(-1))
    }

    fn generate_key(
        &self,
        path: &std::path::Path,
        key_type: crate::key_files::KeyType,
        comment: &str,
        passphrase: &str,
        overwrite: bool,
    ) -> AppResult<()> {
        crate::key_files::generate_key(path, key_type, comment, passphrase, overwrite)
    }

    fn ping(&self, server: &Server, timeout: Duration) -> (bool, Duration, Option<String>) {
        let (host, port) = self.destination(server);
        // `ssh -G` and the name lookup are not part of the latency.
        let addrs = match resolve_with_timeout(&host, port, timeout) {
            Ok(a) => a,
            Err(e) => return (false, Duration::ZERO, Some(e)),
        };
        connect(&addrs, timeout)
    }
}

/// First address that accepts a TCP connection within `timeout` (all
/// addresses together). Latency covers the successful connect only.
fn connect(addrs: &[SocketAddr], timeout: Duration) -> (bool, Duration, Option<String>) {
    let deadline = Instant::now() + timeout;
    let mut last_err = None;
    for addr in addrs {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        let start = Instant::now();
        match TcpStream::connect_timeout(addr, left) {
            Ok(_stream) => return (true, start.elapsed(), None),
            Err(e) => last_err = Some(e.to_string()),
        }
    }
    (
        false,
        Duration::ZERO,
        Some(last_err.unwrap_or_else(|| "connection timed out".to_string())),
    )
}

/// `host:port` addresses; a name lookup gives up after `timeout`.
fn resolve_with_timeout(
    host: &str,
    port: i32,
    timeout: Duration,
) -> Result<Vec<SocketAddr>, String> {
    let port = u16::try_from(port).map_err(|_| format!("invalid port {port}"))?;
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = bare.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let (tx, rx) = mpsc::channel();
    let name = host.to_string();
    // A lookup that never answers keeps this thread until the resolver gives up.
    thread::spawn(move || {
        let _ = tx.send(
            (name.as_str(), port)
                .to_socket_addrs()
                .map(|a| a.collect::<Vec<_>>()),
        );
    });
    match rx.recv_timeout(timeout) {
        Ok(Ok(addrs)) if !addrs.is_empty() => Ok(addrs),
        Ok(Ok(_)) => Err("unable to resolve address".to_string()),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("name lookup timed out".to_string()),
    }
}

fn resolve_ssh_destination(alias: &str, config_args: &[String]) -> Option<(String, i32)> {
    let alias = alias.trim();
    if alias.is_empty() {
        return None;
    }
    let output = Command::new("ssh")
        .args(config_args)
        .args(["-G", alias])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut host = String::new();
    let mut port = 0;
    for line in stdout.lines() {
        if line.starts_with("hostname ")
            && let Some(h) = line.split_whitespace().nth(1)
        {
            host = h.to_string();
        }
        if line.starts_with("port ")
            && let Some(p_str) = line.split_whitespace().nth(1)
            && let Ok(p) = p_str.parse::<i32>()
        {
            port = p;
        }
    }
    if host.is_empty() {
        host = alias.to_string();
    }
    if port == 0 {
        port = 22;
    }
    Some((host, port))
}

/// Lines of ssh's stderr kept for the error popup.
const STDERR_TAIL: usize = 5;

/// Runs an interactive command with the terminal's stdin / stdout; stderr goes
/// through a pipe so its last lines can be kept, and is copied to the
/// terminal as it arrives (password prompts use `/dev/tty`, not stderr).
fn run_interactive(cmd: &mut Command) -> std::io::Result<SshExit> {
    cmd.stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    let stderr = child.stderr.take();
    let tail = Arc::new(Mutex::new(VecDeque::new()));
    let (done_tx, done_rx) = mpsc::channel();
    if let Some(err) = stderr {
        let tail = Arc::clone(&tail);
        thread::spawn(move || {
            tee_lines(err, std::io::stderr(), &tail, STDERR_TAIL);
            let _ = done_tx.send(());
        });
    } else {
        let _ = done_tx.send(());
    }
    let status = child.wait()?;
    // A ControlPersist master can keep the pipe open after ssh exits: do not
    // wait for EOF forever.
    let _ = done_rx.recv_timeout(Duration::from_millis(300));
    let stderr_tail = tail
        .lock()
        .map(|t| t.iter().cloned().collect())
        .unwrap_or_default();
    Ok(SshExit {
        code: status.code(),
        stderr_tail,
    })
}

/// Copies `input` to `out` chunk by chunk and keeps its last `keep` non-empty
/// lines in `tail`.
fn tee_lines<R: Read, W: Write>(
    mut input: R,
    mut out: W,
    tail: &Mutex<VecDeque<String>>,
    keep: usize,
) {
    let push = |raw: &[u8]| {
        let line = String::from_utf8_lossy(raw).trim_end().to_string();
        if line.is_empty() {
            return;
        }
        if let Ok(mut t) = tail.lock() {
            t.push_back(line);
            while t.len() > keep {
                t.pop_front();
            }
        }
    };
    let mut buf = [0u8; 4096];
    let mut pending: Vec<u8> = Vec::new();
    loop {
        let n = match input.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        let _ = out.write_all(&buf[..n]);
        let _ = out.flush();
        pending.extend_from_slice(&buf[..n]);
        while let Some(pos) = pending.iter().position(|&b| b == b'\n') {
            push(&pending[..pos]);
            pending.drain(..=pos);
        }
    }
    push(&pending);
}

#[cfg(test)]
mod tee_tests {
    use super::*;

    #[test]
    fn tee_copies_everything_and_keeps_last_lines() {
        let input = "a\r\nb\n\nc\nd\ne\nf\nno newline";
        let mut out = Vec::new();
        let tail = Mutex::new(VecDeque::new());
        tee_lines(input.as_bytes(), &mut out, &tail, 5);
        assert_eq!(out, input.as_bytes(), "terminal sees stderr unchanged");
        let kept: Vec<_> = tail.into_inner().unwrap().into_iter().collect();
        assert_eq!(kept, vec!["c", "d", "e", "f", "no newline"]);
    }
}

#[cfg(test)]
mod config_arg_tests {
    use super::*;
    use crate::ssh_config_file::SshConfigRepository;

    #[test]
    fn default_config_gets_no_dash_f_other_paths_do() {
        let home = crate::test_support::unique_temp_dir("cfg-args");
        let meta = home.join("meta.json");
        let default = SshConfigRepository::with_home(
            home.join(".ssh/config"),
            meta.clone(),
            Some(home.clone()),
        );
        assert_eq!(
            ssh_config_args(default.custom_config_path().as_deref()),
            Vec::<String>::new()
        );
        let other = SshConfigRepository::with_home(home.join("alt.conf"), meta, Some(home.clone()));
        assert_eq!(
            ssh_config_args(other.custom_config_path().as_deref()),
            vec![
                "-F".to_string(),
                home.join("alt.conf").to_string_lossy().into_owned()
            ]
        );
    }

    #[test]
    fn ssh_g_reads_the_app_config_with_dash_f() {
        if Command::new("ssh").arg("-V").output().is_err() {
            return; // no ssh client on this machine
        }
        let dir = crate::test_support::unique_temp_dir("ssh-g");
        let cfg = dir.join("alt.conf");
        std::fs::write(&cfg, "Host s6probe\n  HostName 10.77.0.1\n  Port 2201\n").unwrap();
        let args = ssh_config_args(Some(&cfg));
        assert_eq!(
            resolve_ssh_destination("s6probe", &args),
            Some(("10.77.0.1".to_string(), 2201))
        );
    }
}

#[cfg(test)]
mod ping_tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn latency_is_the_connect_only_and_ip_literals_skip_dns() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let addrs = resolve_with_timeout("127.0.0.1", port as i32, Duration::from_secs(1)).unwrap();
        assert_eq!(addrs, [SocketAddr::from(([127, 0, 0, 1], port))]);
        let (up, latency, err) = connect(&addrs, Duration::from_secs(1));
        assert!(up && err.is_none());
        assert!(latency < Duration::from_millis(50), "{latency:?}");
        assert!(resolve_with_timeout("[::1]", 22, Duration::from_secs(1)).is_ok());
        assert!(resolve_with_timeout("h", 70000, Duration::from_secs(1)).is_err());
    }

    #[test]
    fn total_connect_time_is_capped() {
        // TEST-NET-1 addresses are never routed: each connect would hang until timeout.
        let addrs: Vec<SocketAddr> = (1..=3)
            .map(|i| SocketAddr::from(([192, 0, 2, i], 22)))
            .collect();
        let t = Instant::now();
        let (up, _, _) = connect(&addrs, Duration::from_millis(300));
        assert!(!up);
        assert!(
            t.elapsed() < Duration::from_millis(900),
            "{:?}",
            t.elapsed()
        );
    }
}
