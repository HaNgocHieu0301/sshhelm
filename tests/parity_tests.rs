use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, FixedOffset};

use sshhelm::domain::Server;
use sshhelm::ports::ServerService;
use sshhelm::services::{ServerServiceImpl, validate_server};
use sshhelm::ssh_config_file::SshConfigRepository;
use sshhelm::ssh_config_file::ast::Config;
use sshhelm::ssh_config_file::crud::convert_cli_forward_to_config_format;
use sshhelm::ssh_config_file::mapper::convert_config_forward_to_cli_format;
use sshhelm::ui::field_help::{get_all_categories, get_field_help, get_fields_by_category};
use sshhelm::ui::sort::{SortMode, sort_servers_for_ui};
use sshhelm::ui::utils::build_ssh_command;
use sshhelm::ui::validation::{
    ValidationState, get_field_validators, validate_bind_address, validate_dynamic_forward,
    validate_host, validate_key_paths, validate_port_forward,
};

fn temp_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("sshhelm_test_{name}_{nanos}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn test_convert_cli_forward_to_config_format() {
    let cases = [
        ("8080:localhost:80", "8080 localhost:80"),
        ("127.0.0.1:8080:localhost:80", "127.0.0.1:8080 localhost:80"),
        ("*:8080:localhost:80", "*:8080 localhost:80"),
        ("8080:localhost:3000", "8080 localhost:3000"),
        ("0.0.0.0:80:localhost:8080", "0.0.0.0:80 localhost:8080"),
        ("8080:[2001:db8::1]:80", "8080 [2001:db8::1]:80"),
        ("3306:db.example.com:3306", "3306 db.example.com:3306"),
        ("8080:localhost", "8080:localhost"),
        ("8080", "8080"),
    ];
    for (input, expected) in cases {
        assert_eq!(convert_cli_forward_to_config_format(input), expected);
    }
}

#[test]
fn test_convert_config_forward_to_cli_format() {
    let cases = [
        ("8080 localhost:80", "8080:localhost:80"),
        ("127.0.0.1:8080 localhost:80", "127.0.0.1:8080:localhost:80"),
        ("*:8080 localhost:80", "*:8080:localhost:80"),
        ("8080 localhost:3000", "8080:localhost:3000"),
        ("0.0.0.0:80 localhost:8080", "0.0.0.0:80:localhost:8080"),
        ("8080 [2001:db8::1]:80", "8080:[2001:db8::1]:80"),
        ("3306 db.example.com:3306", "3306:db.example.com:3306"),
        ("8080:localhost:80", "8080:localhost:80"),
        ("8080", "8080"),
    ];
    for (input, expected) in cases {
        assert_eq!(convert_config_forward_to_cli_format(input), expected);
    }
}

#[test]
fn test_field_help() {
    let h = get_field_help("Host").expect("Host help");
    assert_eq!(h.field, "Host");
    assert!(!h.description.is_empty());
    assert!(!h.syntax.is_empty());
    assert!(!h.examples.is_empty());

    let pj = get_field_help("ProxyJump").expect("ProxyJump help");
    assert_eq!(pj.category, "Connection");
    assert!(!pj.since.is_empty());

    let lf = get_field_help("LocalForward").expect("LocalForward help");
    assert_eq!(lf.category, "Forwarding");

    assert!(get_field_help("NonExistentField").is_none());

    for (cat, min_count) in [
        ("Basic", 5),
        ("Connection", 5),
        ("Forwarding", 4),
        ("Authentication", 5),
        ("Security", 5),
    ] {
        assert!(get_fields_by_category(cat).len() >= min_count);
    }

    let cats = get_all_categories();
    for expected in [
        "Basic",
        "Connection",
        "Forwarding",
        "Authentication",
        "Security",
    ] {
        assert!(cats.contains(&expected.to_string()));
    }
}

#[test]
fn test_build_ssh_command_port_forwarding_and_complete() {
    let srv = Server {
        alias: "myserver".into(),
        host: "example.com".into(),
        user: "admin".into(),
        port: 2222,
        local_forward: vec!["8080:localhost:80".into(), "3306:db.internal:3306".into()],
        remote_forward: vec!["9090:localhost:9090".into()],
        dynamic_forward: vec!["1080".into()],
        identity_files: vec!["~/.ssh/id_rsa".into()],
        ..Default::default()
    };
    let cmd = build_ssh_command(&srv);
    assert!(cmd.starts_with("ssh "));
    assert!(cmd.contains("-p 2222"));
    assert!(cmd.contains("-i ~/.ssh/id_rsa"));
    assert!(cmd.contains("-L 8080:localhost:80"));
    assert!(cmd.contains("-L 3306:db.internal:3306"));
    assert!(cmd.contains("-R 9090:localhost:9090"));
    assert!(cmd.contains("-D 1080"));
    assert!(cmd.contains("admin@example.com"));
}

#[test]
fn test_validation_functions() {
    assert!(validate_host("192.168.1.1").is_ok());
    assert!(validate_host("example.com").is_ok());
    assert!(validate_host("").is_err());
    assert!(validate_host("example .com").is_err());
    assert!(validate_host("example@com").is_err());
    assert!(validate_host(".example.com").is_err());
    assert!(validate_host("example.com.").is_err());
    assert!(validate_host("example..com").is_err());
    assert!(validate_host("-example.com").is_err());
    assert!(validate_host("example-.com").is_err());

    assert!(validate_port_forward("8080:localhost:80").is_ok());
    assert!(validate_port_forward("127.0.0.1:8080:localhost:80").is_ok());
    assert!(validate_port_forward("8080:localhost:80, 3000:localhost:3000").is_ok());
    assert!(validate_port_forward("").is_ok());
    assert!(validate_port_forward("8080:localhost").is_err());
    assert!(validate_port_forward("127.0.0.1:8080:localhost:80:extra").is_err());
    assert!(validate_port_forward("abc:localhost:80").is_err());
    assert!(validate_port_forward("70000:localhost:80").is_err());
    assert!(validate_port_forward("127.0.0.0.0.0.1:8080:localhost:80").is_err());
    assert!(validate_port_forward("192.168.1.256:8080:localhost:80").is_err());

    assert!(validate_dynamic_forward("1080").is_ok());
    assert!(validate_dynamic_forward("127.0.0.1:1080").is_ok());
    assert!(validate_dynamic_forward("1080, 1081").is_ok());
    assert!(validate_dynamic_forward("").is_ok());
    assert!(validate_dynamic_forward("127.0.0.1:1080:extra").is_err());
    assert!(validate_dynamic_forward("abc").is_err());
    assert!(validate_dynamic_forward("70000").is_err());

    assert!(validate_bind_address("192.168.1.1").is_ok());
    assert!(validate_bind_address("::1").is_ok());
    assert!(validate_bind_address("*").is_ok());
    assert!(validate_bind_address("localhost").is_ok());
    assert!(validate_bind_address("127.0.0.0.0.0.1").is_err());
    assert!(validate_bind_address("192.168.1.256").is_err());

    assert!(validate_key_paths("~/.ssh/id_rsa\n").is_err());
    assert!(validate_key_paths("~/.ssh/id_rsa\t").is_err());
    assert!(validate_key_paths("~/.ssh/id_rsa\r").is_err());

    let validators = get_field_validators();
    assert!(validators.contains_key("Alias"));
    assert!(validators.contains_key("EscapeChar"));

    let state = ValidationState::new();
    state.set_error("User", "Invalid username");
    state.set_error("Port", "Invalid port");
    state.set_error("Alias", "Required");
    state.set_error("Host", "Required");
    let errs = state.get_all_errors();
    assert_eq!(errs.len(), 4);
    assert!(errs[0].starts_with("Alias:"));
    assert!(errs[1].starts_with("Host:"));
    assert!(errs[2].starts_with("Port:"));
    assert!(errs[3].starts_with("User:"));
    state.clear();
    assert!(!state.has_errors());
}

#[test]
fn test_ssh_config_ast_roundtrip_and_crud_backups() {
    let dir = temp_dir("crud");
    let ssh_dir = dir.join(".ssh");
    fs::create_dir_all(&ssh_dir).unwrap();
    let cfg_path = ssh_dir.join("config");
    let meta_path = dir.join(".config/sshhelm").join("metadata.json");

    let initial = "# Global comment\n\nHost *\n    ServerAliveInterval 60\n\n# Prod web\nHost web-01\n    HostName 10.0.0.1\n    User deploy\n    Port 2222\n\n";
    fs::write(&cfg_path, initial).unwrap();

    // AST round-trip preserves comments & blank lines byte-for-byte
    let parsed = Config::decode(initial).unwrap();
    assert_eq!(parsed.to_string(), initial);

    let repo = Arc::new(SshConfigRepository::new(
        cfg_path.clone(),
        meta_path.clone(),
    ));
    let svc = ServerServiceImpl::new(repo.clone());

    let list = svc.list_servers("").unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].alias, "web-01");
    assert_eq!(list[0].port, 2222);

    // Add server
    let added = Server {
        alias: "db-01".into(),
        host: "10.0.0.2".into(),
        user: "postgres".into(),
        port: 5432,
        tags: vec!["prod".into(), "db".into()],
        ..Default::default()
    };
    svc.add_server(&added).unwrap();
    assert!(ssh_dir.join("config.original.backup").exists());

    // Pin & verify sort order
    svc.set_pinned("web-01", true).unwrap();
    let sorted = svc.list_servers("").unwrap();
    assert_eq!(sorted[0].alias, "web-01");
    assert_eq!(sorted[1].alias, "db-01");

    // Rename & update
    let mut updated = added.clone();
    updated.alias = "db-primary".into();
    updated.port = 5433;
    svc.update_server(&added, &updated).unwrap();

    let after_update = svc.list_servers("db-primary").unwrap();
    assert_eq!(after_update.len(), 1);
    assert_eq!(after_update[0].port, 5433);
    assert_eq!(after_update[0].tags, vec!["prod", "db"]);

    // Verify original comment is still intact
    let raw = fs::read_to_string(&cfg_path).unwrap();
    assert!(raw.contains("# Global comment"));
    assert!(raw.contains("# Prod web"));
    // New hosts get no comment (lazyssh (Go) wrote `# Added by lazyssh`) and no tags.
    assert!(raw.contains("Host db-primary\n"), "{raw}");
    assert!(!raw.contains("Added by lazyssh"));
    assert!(!raw.contains("prod"), "tags stay in metadata: {raw}");

    // Delete
    svc.delete_server(&updated).unwrap();
    assert_eq!(svc.list_servers("").unwrap().len(), 1);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_sort_modes_and_service_validation() {
    let dt1 = DateTime::<FixedOffset>::parse_from_rfc3339("2026-01-01T10:00:00Z").unwrap();
    let dt2 = DateTime::<FixedOffset>::parse_from_rfc3339("2026-01-02T10:00:00Z").unwrap();
    let mut servers = vec![
        Server {
            alias: "beta".into(),
            host: "1.1.1.1".into(),
            last_seen: Some(dt1),
            ..Default::default()
        },
        Server {
            alias: "alpha".into(),
            host: "1.1.1.2".into(),
            last_seen: Some(dt2),
            ..Default::default()
        },
        Server {
            alias: "gamma".into(),
            host: "1.1.1.3".into(),
            pinned_at: Some(dt1),
            ..Default::default()
        },
    ];

    sort_servers_for_ui(&mut servers, SortMode::ByAliasAsc);
    assert_eq!(servers[0].alias, "gamma");
    assert_eq!(servers[1].alias, "alpha");
    assert_eq!(servers[2].alias, "beta");

    let mode = SortMode::ByAliasAsc.reverse();
    assert_eq!(mode, SortMode::ByAliasDesc);
    sort_servers_for_ui(&mut servers, mode);
    assert_eq!(servers[0].alias, "gamma");
    assert_eq!(servers[1].alias, "beta");
    assert_eq!(servers[2].alias, "alpha");

    assert_eq!(
        validate_server(&Server {
            alias: "".into(),
            host: "1.2.3.4".into(),
            ..Default::default()
        })
        .unwrap_err(),
        "alias is required"
    );
    assert_eq!(
        validate_server(&Server {
            alias: "ok".into(),
            host: "".into(),
            ..Default::default()
        })
        .unwrap_err(),
        "Host/IP is required"
    );
}
