//! What editing tags, editing a host and adding a host write to the
//! config. Temp home only; the real ~/.ssh is never touched.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sshhelm::domain::Server;
use sshhelm::ports::ServerService;
use sshhelm::services::ServerServiceImpl;
use sshhelm::ssh_config_file::SshConfigRepository;

static N: AtomicUsize = AtomicUsize::new(0);

fn setup(name: &str, config: &str) -> (PathBuf, PathBuf, ServerServiceImpl) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let home =
        std::env::temp_dir().join(format!("sshhelm-write-{name}-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    let ssh = home.join(".ssh");
    fs::create_dir_all(&ssh).unwrap();
    let cfg = ssh.join("config");
    fs::write(&cfg, config).unwrap();
    let meta = home.join(".config/sshhelm/metadata.json");
    let repo = Arc::new(SshConfigRepository::with_home(
        cfg.clone(),
        meta,
        Some(home.clone()),
    ));
    (home, cfg, ServerServiceImpl::new(repo))
}

fn get(svc: &ServerServiceImpl, alias: &str) -> Server {
    svc.list_servers("")
        .unwrap()
        .into_iter()
        .find(|s| s.alias == alias)
        .unwrap()
}

fn ssh_files(home: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(home.join(".ssh"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

const TWO: &str = "Host web\n  HostName 10.0.0.1\n  IdentityFile ~/.ssh/id_a\n\nHost unreach\n  HostName 10.9.9.9\n  User ops\n  IdentityFile ~/.ssh/id_b\n";

#[test]
fn changing_tags_writes_only_metadata() {
    let (home, cfg, svc) = setup("tags", TWO);
    let old = get(&svc, "unreach");
    let mut new = old.clone();
    new.tags = vec!["lab".into()];
    svc.update_server(&old, &new).unwrap();

    assert_eq!(fs::read_to_string(&cfg).unwrap(), TWO, "config untouched");
    assert_eq!(ssh_files(&home), vec!["config"], "no backup file");
    assert_eq!(get(&svc, "unreach").tags, vec!["lab".to_string()]);
}

#[test]
fn editing_a_host_without_port_writes_no_port_and_keeps_other_lines() {
    let (_home, cfg, svc) = setup("noport", TWO);
    let old = get(&svc, "unreach");
    let mut new = old.clone();
    new.user = "root".into();
    svc.update_server(&old, &new).unwrap();

    let after = fs::read_to_string(&cfg).unwrap();
    assert_eq!(after, TWO.replace("  User ops", "  User root"), "{after}");
    assert!(!after.contains("Port"));

    // Same with the Port field cleared in the form (port 0).
    let old = get(&svc, "unreach");
    let mut new = old.clone();
    new.port = 0;
    new.user = "ops".into();
    svc.update_server(&old, &new).unwrap();
    assert_eq!(fs::read_to_string(&cfg).unwrap(), TWO);
}

#[test]
fn clearing_the_port_removes_the_line() {
    let cfg_text = "Host a\n  HostName h\n  Port 2222\n";
    let (_home, cfg, svc) = setup("clear", cfg_text);
    let old = get(&svc, "a");
    let mut new = old.clone();
    new.port = 0;
    svc.update_server(&old, &new).unwrap();
    assert_eq!(fs::read_to_string(&cfg).unwrap(), "Host a\n  HostName h\n");
}

fn new_host() -> Server {
    Server {
        alias: "new".into(),
        aliases: vec!["new".into()],
        host: "10.1.1.1".into(),
        user: "me".into(),
        ..Default::default()
    }
}

#[test]
fn added_host_gets_a_blank_line_and_the_file_indent() {
    let (_h, cfg, svc) = setup("add2", "Host a\n  HostName h\n");
    svc.add_server(&new_host()).unwrap();
    assert_eq!(
        fs::read_to_string(&cfg).unwrap(),
        "Host a\n  HostName h\n\nHost new\n  HostName 10.1.1.1\n  User me\n"
    );

    let (_h, cfg, svc) = setup("add4", "Host a\n    HostName h\n\n");
    svc.add_server(&new_host()).unwrap();
    assert_eq!(
        fs::read_to_string(&cfg).unwrap(),
        "Host a\n    HostName h\n\nHost new\n    HostName 10.1.1.1\n    User me\n",
        "existing blank line reused, 4 spaces followed"
    );

    let (_h, cfg, svc) = setup("add0", "");
    svc.add_server(&new_host()).unwrap();
    assert_eq!(
        fs::read_to_string(&cfg).unwrap(),
        "Host new\n  HostName 10.1.1.1\n  User me\n",
        "empty file: 2 spaces, no leading blank line"
    );
}
