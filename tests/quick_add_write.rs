//! What Quick Add writes. Temp home only; the real ~/.ssh and
//! ~/.config are never touched.

use std::fs;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use sshhelm::domain::Server;
use sshhelm::ports::ServerService;
use sshhelm::services::ServerServiceImpl;
use sshhelm::ssh_config_file::SshConfigRepository;

#[test]
fn add_writes_only_the_host_block_and_keeps_tags_in_metadata() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let home = std::env::temp_dir().join(format!("sshhelm_quick_add_{nanos}"));
    let ssh = home.join(".ssh");
    fs::create_dir_all(&ssh).unwrap();
    let cfg = ssh.join("config");
    let before = "# my config\nHost web\n  HostName 10.0.0.1\n";
    fs::write(&cfg, before).unwrap();
    let meta = home.join(".config/sshhelm/metadata.json");
    let repo = Arc::new(SshConfigRepository::with_home(
        cfg.clone(),
        meta.clone(),
        Some(home.clone()),
    ));
    let svc = ServerServiceImpl::new(repo);

    let new = Server {
        alias: "prod-api-03".into(),
        aliases: vec!["prod-api-03".into()],
        host: "10.20.1.13".into(),
        user: "deploy".into(),
        port: 0, // empty Port field
        identity_files: vec!["~/.ssh/id_ed25519".into()],
        tags: vec!["prod".into(), "api".into()],
        ..Default::default()
    };
    svc.add_server(&new).unwrap();

    let after = fs::read_to_string(&cfg).unwrap();
    assert!(
        after.starts_with(before),
        "existing text kept byte for byte: {after}"
    );
    let added = &after[before.len()..];
    assert!(added.contains("Host prod-api-03\n"), "{added}");
    assert!(added.contains("HostName 10.20.1.13"));
    assert!(added.contains("User deploy"));
    assert!(added.contains("IdentityFile ~/.ssh/id_ed25519"));
    assert!(
        !added.contains("Port"),
        "empty port writes no Port line: {added}"
    );
    assert!(!added.contains('#'), "no comment: {added}");
    assert!(
        !added.contains("prod\n") && !added.contains("api\n"),
        "no tags: {added}"
    );

    let meta_text = fs::read_to_string(&meta).unwrap();
    assert!(
        meta_text.contains("prod-api-03") && meta_text.contains("\"api\""),
        "{meta_text}"
    );
    assert!(
        ssh.join("config.original.backup").exists(),
        "one-time original backup"
    );
    let timestamped = fs::read_dir(&ssh)
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| e.file_name().to_string_lossy().ends_with("-sshhelm.backup"));
    assert!(timestamped, "timestamped backup");

    let listed = svc.list_servers("prod-api-03").unwrap();
    assert_eq!(listed[0].tags, vec!["prod", "api"]);
    let _ = fs::remove_dir_all(&home);
}
