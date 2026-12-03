//! Replays the cases recorded from the Go `internal/adapters/ui/` package
//! (fixture `tests/fixtures/ui-port/cases.jsonl`) against `sshhelm::ui::port`.
//!
//! The fixture holds neutral placeholder values for the three machine-dependent
//! functions. `GetAvailableSSHKeys` is checked against a fake `$HOME/.ssh` built
//! by this test; network interfaces and known_hosts files depend on the host OS
//! (`ifconfig`, `/etc/ssh`) and are skipped.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use sshhelm::ui::port;

fn arg(args: &[Value], i: usize) -> String {
    args[i].as_str().expect("string arg").to_string()
}

/// Builds `<tmp>/.ssh` holding dummy files only: no real key material.
fn fake_home() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let home = std::env::temp_dir().join(format!("sshhelm_ui_port_{nanos}"));
    let ssh = home.join(".ssh");
    fs::create_dir_all(&ssh).unwrap();
    let dummy_key = "-----BEGIN OPENSSH PRIVATE KEY-----\nnot-a-real-key\n";
    for name in [
        "id_ed25519",
        "id_rsa",
        "example-prod",
        "example-staging.pem",
    ] {
        fs::write(ssh.join(name), dummy_key).unwrap();
    }
    // Files the scan must ignore.
    fs::write(ssh.join("example-prod.pub"), "ssh-ed25519 AAAA test\n").unwrap();
    fs::write(ssh.join("config"), "Host example\n").unwrap();
    fs::write(ssh.join("known_hosts"), "").unwrap();
    fs::write(ssh.join("notes.txt"), "plain text\n").unwrap();
    home
}

/// Runs `GetAvailableSSHKeys` with `$HOME` pointed at a fake home.
fn ssh_keys_in_fake_home() -> Vec<String> {
    let home = fake_home();
    let old = std::env::var_os("HOME");
    // SAFETY: this is the only test in this binary that reads or writes HOME.
    unsafe { std::env::set_var("HOME", &home) };
    let keys = port::get_available_ssh_keys().unwrap();
    match old {
        Some(v) => unsafe { std::env::set_var("HOME", v) },
        None => unsafe { std::env::remove_var("HOME") },
    }
    let _ = fs::remove_dir_all(&home);
    keys
}

#[test]
fn recorded_ui_port_cases() {
    let raw = include_str!("fixtures/ui-port/cases.jsonl");
    let (mut checked, mut skipped) = (0, 0);
    for (line_no, line) in raw.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let case: Value = serde_json::from_str(line).expect("valid case json");
        let func = case["fn"].as_str().unwrap();
        let args = case["args"].as_array().unwrap();
        let got = match func {
            "GetSSHFieldDefault" => json!(port::get_ssh_field_default(arg(args, 0)).unwrap()),
            "GetSSHFieldDefaultWithFallback" => json!(
                port::get_ssh_field_default_with_fallback(arg(args, 0), arg(args, 1)).unwrap()
            ),
            "GetFieldPlaceholder" => json!(port::get_field_placeholder(arg(args, 0)).unwrap()),
            "GetFieldsByCategory" => json!(port::get_fields_by_category(arg(args, 0)).unwrap()),
            "GetAllCategories" => json!(port::get_all_categories().unwrap()),
            "DefaultStatusText" => json!(port::default_status_text().unwrap()),
            "GetAvailableSSHKeys" => json!(ssh_keys_in_fake_home()),
            // Depend on the OS (`ifconfig`, `/etc/ssh`): placeholders only.
            "GetNetworkInterfaces" | "GetAvailableKnownHostsFiles" => {
                skipped += 1;
                continue;
            }
            other => panic!("unknown fn {other} at line {}", line_no + 1),
        };
        // A null `ok` from Go means a nil slice, which the port returns as empty.
        let expected = match &case["ok"] {
            Value::Null => json!([]),
            v => v.clone(),
        };
        assert_eq!(got, expected, "case line {}: {line}", line_no + 1);
        checked += 1;
    }
    assert_eq!(checked + skipped, 189, "fixture case count changed");
    assert_eq!(skipped, 2);
}
