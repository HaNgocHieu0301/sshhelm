//! Read-only resolution of `Include` directives (sshhelm never writes included files).
//!
//! Follows ssh_config(5): several paths per line, `~` and `${VAR}` expansion,
//! glob patterns (matches in lexical order), relative paths resolved against
//! `~/.ssh`, nesting up to [`MAX_DEPTH`]. Hosts are returned in the order ssh
//! evaluates them: a block, then whatever its `Include` lines pull in.
//! Missing files are skipped silently like ssh does; unreadable ones and loops
//! become warnings.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::domain::{ConfigFileInfo, Server, ServerSource};
use crate::ssh_config_file::ast::{Config, Node};
use crate::ssh_config_file::config_io::load_config;
use crate::ssh_config_file::mapper::host_to_server;

/// Same nesting limit as OpenSSH (`READCONF_MAX_DEPTH`).
pub const MAX_DEPTH: usize = 16;

/// Every host reachable from the main config, plus problems met on the way.
#[derive(Debug, Default)]
pub struct ResolvedConfig {
    /// Hosts in ssh evaluation order, each with its [`ServerSource`].
    pub servers: Vec<Server>,
    /// Files met while loading, main config first, in load order. Unreadable
    /// includes are listed with `error` set so the UI can still show them.
    pub files: Vec<ConfigFileInfo>,
    /// Human-readable problems (unreadable include, loop, depth limit).
    pub warnings: Vec<String>,
}

impl ResolvedConfig {
    pub fn find(&self, alias: &str) -> Option<&Server> {
        self.servers.iter().find(|s| s.alias == alias)
    }
}

/// Loads `main` and every file it includes.
///
/// `home` is used for `~` and for resolving relative include paths (`~/.ssh/<path>`).
/// An error is returned only when the main config itself cannot be read.
pub fn resolve(main: &Path, home: Option<&Path>) -> Result<ResolvedConfig, String> {
    let cfg = load_config(main).map_err(|e| format!("failed to load config: {e}"))?;
    let mut out = ResolvedConfig::default();
    let mut seen_aliases = HashSet::new();
    let mut stack = vec![canonical(main)];
    out.files.push(ConfigFileInfo {
        path: main.to_path_buf(),
        read_only: !is_writable(main),
        error: None,
    });
    let ctx = Ctx {
        home,
        ssh_dir: home.map(|h| h.join(".ssh")),
    };
    walk(
        &ctx,
        &cfg,
        main,
        !is_writable(main),
        0,
        &mut stack,
        &mut seen_aliases,
        &mut out,
    );
    Ok(out)
}

struct Ctx<'a> {
    home: Option<&'a Path>,
    ssh_dir: Option<PathBuf>,
}

#[allow(clippy::too_many_arguments)]
fn walk(
    ctx: &Ctx<'_>,
    cfg: &Config,
    file: &Path,
    read_only: bool,
    depth: usize,
    stack: &mut Vec<PathBuf>,
    seen_aliases: &mut HashSet<String>,
    out: &mut ResolvedConfig,
) {
    for host in &cfg.hosts {
        if !host.implicit
            && let Some(mut server) = host_to_server(host)
        {
            // The main file keeps its historical behaviour (duplicates listed);
            // an included block never shadows an alias ssh would resolve earlier.
            if depth == 0 || !seen_aliases.contains(&server.alias) {
                seen_aliases.insert(server.alias.clone());
                server.source = ServerSource {
                    file: file.to_path_buf(),
                    line: host.line,
                    read_only,
                };
                out.servers.push(server);
            }
        }
        for node in &host.nodes {
            if let Node::Include(inc) = node {
                for pattern in &inc.paths {
                    for path in expand(ctx, pattern, &mut out.warnings) {
                        include_file(ctx, &path, depth + 1, stack, seen_aliases, out);
                    }
                }
            }
        }
    }
}

fn include_file(
    ctx: &Ctx<'_>,
    path: &Path,
    depth: usize,
    stack: &mut Vec<PathBuf>,
    seen_aliases: &mut HashSet<String>,
    out: &mut ResolvedConfig,
) {
    if depth > MAX_DEPTH {
        out.warnings.push(format!(
            "Include nested deeper than {MAX_DEPTH} levels at {}",
            path.display()
        ));
        return;
    }
    if path.is_dir() {
        return;
    }
    let canon = canonical(path);
    if stack.contains(&canon) {
        out.warnings
            .push(format!("Include loop skipped: {}", path.display()));
        return;
    }
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            out.warnings
                .push(format!("Cannot read include {}: {e}", path.display()));
            out.files.push(ConfigFileInfo {
                path: path.to_path_buf(),
                read_only: true,
                error: Some(e.to_string()),
            });
            return;
        }
    };
    let cfg = match Config::decode(&content) {
        Ok(c) => c,
        Err(e) => {
            out.warnings
                .push(format!("Cannot parse include {}: {e}", path.display()));
            out.files.push(ConfigFileInfo {
                path: path.to_path_buf(),
                read_only: true,
                error: Some(e),
            });
            return;
        }
    };
    out.files.push(ConfigFileInfo {
        path: path.to_path_buf(),
        read_only: true,
        error: None,
    });
    stack.push(canon);
    walk(ctx, &cfg, path, true, depth, stack, seen_aliases, out);
    stack.pop();
}

/// Turns one `Include` argument into the existing paths it names, in lexical order.
fn expand(ctx: &Ctx<'_>, pattern: &str, warnings: &mut Vec<String>) -> Vec<PathBuf> {
    let full = resolve_include_path(pattern, ctx.home, ctx.ssh_dir.as_deref());
    let text = full.to_string_lossy().into_owned();
    if !text.contains(['*', '?', '[']) {
        return vec![full];
    }
    match glob::glob(&text) {
        Ok(paths) => {
            let mut v: Vec<PathBuf> = paths.flatten().collect();
            v.sort();
            v
        }
        Err(e) => {
            warnings.push(format!("Bad Include pattern {pattern:?}: {e}"));
            Vec::new()
        }
    }
}

/// Expands `${VAR}` and `~`, then anchors relative paths in `ssh_dir` (`~/.ssh`).
pub fn resolve_include_path(pattern: &str, home: Option<&Path>, ssh_dir: Option<&Path>) -> PathBuf {
    let expanded = expand_env(pattern);
    let path = if expanded == "~" {
        home.map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from(&expanded))
    } else if let Some(rest) = expanded.strip_prefix("~/") {
        match home {
            Some(h) => h.join(rest),
            None => PathBuf::from(&expanded),
        }
    } else {
        PathBuf::from(&expanded)
    };
    if path.is_absolute() {
        path
    } else {
        match ssh_dir {
            Some(d) => d.join(path),
            None => path,
        }
    }
}

/// Replaces `${NAME}` with the environment value (empty when unset).
fn expand_env(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find('}') {
            Some(end) => {
                out.push_str(&std::env::var(&after[..end]).unwrap_or_default());
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

fn canonical(p: &Path) -> PathBuf {
    fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// A missing main config is writable (it will be created); otherwise check permissions.
fn is_writable(p: &Path) -> bool {
    match fs::metadata(p) {
        Ok(m) => !m.permissions().readonly(),
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_home(name: &str) -> PathBuf {
        let dir = crate::test_support::unique_temp_dir(&format!("include-{name}"));
        fs::create_dir_all(dir.join(".ssh")).unwrap();
        dir
    }

    fn write(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn aliases(r: &ResolvedConfig) -> Vec<&str> {
        r.servers.iter().map(|s| s.alias.as_str()).collect()
    }

    #[test]
    fn loads_globs_tilde_relative_and_nested_in_ssh_order() {
        let home = temp_home("order");
        let ssh = home.join(".ssh");
        write(
            &ssh.join("config"),
            "Include conf.d/*.conf\n\nHost main-a\n  HostName 10.0.0.1\n\nInclude ~/.other/ssh/config\nHost main-b\n  HostName 10.0.0.2\n",
        );
        write(
            &ssh.join("conf.d/b.conf"),
            "Host stg-1\n  HostName 10.1.0.1\n",
        );
        write(
            &ssh.join("conf.d/a.conf"),
            "# prod hosts\nHost prod-1 prod-1-alias\n  HostName 10.2.0.1\nInclude nested.conf\n",
        );
        write(&ssh.join("nested.conf"), "Host deep-1\n  User ops\n");
        write(
            &home.join(".other/ssh/config"),
            "Host other-1\n  HostName 10.3.0.1\n",
        );
        write(&ssh.join("conf.d/ignored.txt"), "Host not-matched\n");

        let r = resolve(&ssh.join("config"), Some(&home)).unwrap();
        assert_eq!(
            aliases(&r),
            ["prod-1", "deep-1", "stg-1", "main-a", "other-1", "main-b"]
        );
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let files: Vec<_> = r.files.iter().map(|f| f.path.clone()).collect();
        assert_eq!(
            files,
            [
                ssh.join("config"),
                ssh.join("conf.d/a.conf"),
                ssh.join("nested.conf"),
                ssh.join("conf.d/b.conf"),
                home.join(".other/ssh/config"),
            ]
        );
        assert!(!r.files[0].read_only && r.files[1..].iter().all(|f| f.read_only));

        let prod = r.find("prod-1").unwrap();
        assert_eq!(prod.source.file, ssh.join("conf.d/a.conf"));
        assert_eq!(prod.source.line, 2);
        assert!(prod.source.read_only);
        assert_eq!(prod.source.label(Some(&home)), "~/.ssh/conf.d/a.conf:2");

        let main_b = r.find("main-b").unwrap();
        assert_eq!(main_b.source.file, ssh.join("config"));
        assert_eq!(main_b.source.line, 7);
        assert!(!main_b.source.read_only);
        assert_eq!(r.find("deep-1").unwrap().user, "ops");
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn include_inside_host_block_and_quoted_paths() {
        let home = temp_home("quoted");
        let ssh = home.join(".ssh");
        write(
            &ssh.join("config"),
            "Host a\n  User x\n  Include \"my dir/extra.conf\" missing.conf\nHost b\n",
        );
        write(&ssh.join("my dir/extra.conf"), "Host c\n");
        let r = resolve(&ssh.join("config"), Some(&home)).unwrap();
        assert_eq!(aliases(&r), ["a", "c", "b"]);
        assert!(r.warnings.is_empty(), "missing files are ignored like ssh");
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn loops_are_reported_and_included_duplicates_do_not_shadow() {
        let home = temp_home("loop");
        let ssh = home.join(".ssh");
        write(
            &ssh.join("config"),
            "Host dup\n  HostName main\nInclude loop.conf\n",
        );
        write(
            &ssh.join("loop.conf"),
            "Host dup\n  HostName included\nHost only-inc\nInclude loop.conf\n",
        );
        let r = resolve(&ssh.join("config"), Some(&home)).unwrap();
        assert_eq!(aliases(&r), ["dup", "only-inc"]);
        assert_eq!(r.find("dup").unwrap().host, "main");
        assert_eq!(r.warnings.len(), 1);
        assert!(r.warnings[0].contains("loop"), "{:?}", r.warnings);
        let _ = fs::remove_dir_all(&home);
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_include_becomes_warning() {
        use std::os::unix::fs::PermissionsExt;
        let home = temp_home("unreadable");
        let ssh = home.join(".ssh");
        write(&ssh.join("config"), "Include locked.conf\nHost ok\n");
        let locked = ssh.join("locked.conf");
        write(&locked, "Host hidden\n");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        let r = resolve(&ssh.join("config"), Some(&home)).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o600)).unwrap();
        // Root can read anything; only assert the warning when the read failed.
        if r.find("hidden").is_none() {
            assert_eq!(aliases(&r), ["ok"]);
            assert!(r.warnings[0].starts_with("Cannot read include"));
            let f = r.files.iter().find(|f| f.path == locked).unwrap();
            assert!(f.read_only && f.error.is_some());
        }
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn missing_main_config_is_empty_and_writable() {
        let home = temp_home("missing");
        let r = resolve(&home.join(".ssh/config"), Some(&home)).unwrap();
        assert!(r.servers.is_empty());
        assert!(is_writable(&home.join(".ssh/config")));
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn path_resolution() {
        let home = Path::new("/home/u");
        let ssh = Path::new("/home/u/.ssh");
        let r = |p| resolve_include_path(p, Some(home), Some(ssh));
        assert_eq!(r("~/.orb/config"), PathBuf::from("/home/u/.orb/config"));
        assert_eq!(r("conf.d/*"), PathBuf::from("/home/u/.ssh/conf.d/*"));
        assert_eq!(r("/etc/ssh/x"), PathBuf::from("/etc/ssh/x"));
        assert_eq!(r("~"), PathBuf::from("/home/u"));
        assert_eq!(expand_env("${SSHHELM_SURELY_UNSET_VAR}/a"), "/a");
        assert_eq!(expand_env("a${b"), "a${b");
    }
}
