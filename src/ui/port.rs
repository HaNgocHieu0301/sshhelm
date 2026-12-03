//! The Rust port of `internal/adapters/ui/`.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::process::Command;

fn ssh_field_defaults() -> HashMap<&'static str, &'static str> {
    HashMap::from([
        // Basic fields
        ("Port", "22"),
        ("User", ""),
        // Connection fields
        ("ConnectTimeout", ""),
        ("ConnectionAttempts", "1"),
        ("IPQoS", "af21 cs1"),
        ("BatchMode", "no"),
        ("Compression", "no"),
        ("AddressFamily", "any"),
        ("RequestTTY", "auto"),
        ("SessionType", "default"),
        // Proxy fields
        ("ProxyJump", ""),
        ("ProxyCommand", ""),
        ("RemoteCommand", ""),
        // Port forwarding fields
        ("LocalForward", ""),
        ("RemoteForward", ""),
        ("DynamicForward", ""),
        ("ForwardAgent", "no"),
        ("ForwardX11", "no"),
        ("ForwardX11Trusted", "no"),
        ("ClearAllForwardings", "no"),
        ("ExitOnForwardFailure", "no"),
        ("GatewayPorts", "no"),
        // Authentication fields
        ("PubkeyAuthentication", "yes"),
        ("PasswordAuthentication", "yes"),
        (
            "PreferredAuthentications",
            "gssapi-with-mic,hostbased,publickey,keyboard-interactive,password",
        ),
        ("IdentitiesOnly", "no"),
        ("AddKeysToAgent", "no"),
        ("IdentityAgent", "SSH_AUTH_SOCK"),
        ("KbdInteractiveAuthentication", "yes"),
        ("NumberOfPasswordPrompts", "3"),
        ("PubkeyAcceptedAlgorithms", ""),
        ("HostbasedAcceptedAlgorithms", ""),
        // Multiplexing fields
        ("ControlMaster", "no"),
        ("ControlPath", ""),
        ("ControlPersist", "no"),
        // Keep-alive fields
        ("ServerAliveInterval", "0"),
        ("ServerAliveCountMax", "3"),
        ("TCPKeepAlive", "yes"),
        // Security fields
        ("StrictHostKeyChecking", "ask"),
        ("UserKnownHostsFile", "~/.ssh/known_hosts"),
        ("HostKeyAlgorithms", ""),
        ("Ciphers", ""),
        ("MACs", ""),
        ("CheckHostIP", "no"),
        ("FingerprintHash", "SHA256"),
        ("VerifyHostKeyDNS", "no"),
        ("UpdateHostKeys", "no"),
        ("HashKnownHosts", "no"),
        ("VisualHostKey", "no"),
        // Cryptography fields
        ("KexAlgorithms", ""),
        // Hostname canonicalization fields
        ("CanonicalizeHostname", "no"),
        ("CanonicalDomains", ""),
        ("CanonicalizeFallbackLocal", "yes"),
        ("CanonicalizeMaxDots", "1"),
        ("CanonicalizePermittedCNAMEs", ""),
        // Command execution fields
        ("LocalCommand", ""),
        ("PermitLocalCommand", "no"),
        ("EscapeChar", "~"),
        // Environment fields
        ("SendEnv", ""),
        ("SetEnv", ""),
        // Debugging fields
        ("LogLevel", "INFO"),
        // Bind options
        ("BindAddress", ""),
        ("BindInterface", ""),
    ])
}

/// Port of `GetSSHFieldDefault` (`internal/adapters/ui/defaults.go:114`).
pub fn get_ssh_field_default(field_name: String) -> Result<String, String> {
    let defaults = ssh_field_defaults();
    Ok(defaults
        .get(field_name.as_str())
        .copied()
        .unwrap_or("")
        .to_string())
}

/// Port of `GetSSHFieldDefaultWithFallback` (`internal/adapters/ui/defaults.go:123`).
pub fn get_ssh_field_default_with_fallback(
    field_name: String,
    fallback: String,
) -> Result<String, String> {
    let defaults = ssh_field_defaults();
    Ok(defaults
        .get(field_name.as_str())
        .map(|s| (*s).to_string())
        .unwrap_or(fallback))
}

/// Port of `GetFieldPlaceholder` (`internal/adapters/ui/defaults.go:134`).
pub fn get_field_placeholder(field_name: String) -> Result<String, String> {
    let default_value = get_ssh_field_default(field_name.clone())?;
    let placeholder = match field_name.as_str() {
        "Alias" | "Host" => "required".to_string(),
        "Port" => format!("default: {default_value}"),
        "User" => "default: current username".to_string(),
        "ConnectTimeout" => {
            if default_value.is_empty() {
                "seconds (default: none)".to_string()
            } else {
                format!("default: {default_value} seconds")
            }
        }
        "ConnectionAttempts" => format!("default: {default_value}"),
        "ServerAliveInterval" => {
            if default_value == "0" {
                "seconds (default: 0)".to_string()
            } else {
                format!("default: {default_value} seconds")
            }
        }
        "ServerAliveCountMax"
        | "NumberOfPasswordPrompts"
        | "CanonicalizeMaxDots"
        | "IPQoS"
        | "EscapeChar" => format!("default: {default_value}"),
        "IdentityAgent" => {
            if !default_value.is_empty() {
                format!("default: {default_value}")
            } else {
                "default: SSH_AUTH_SOCK".to_string()
            }
        }
        "UserKnownHostsFile" => {
            if !default_value.is_empty() {
                format!("default: {default_value}")
            } else {
                "default: ~/.ssh/known_hosts".to_string()
            }
        }
        "Keys" => "e.g., ~/.ssh/id_rsa, ~/.ssh/id_ed25519".to_string(),
        "Tags" => "comma-separated tags".to_string(),
        "ProxyJump" => "e.g., bastion.example.com".to_string(),
        "ProxyCommand" => "e.g., ssh -W %h:%p jump.example.com".to_string(),
        "RemoteCommand" => "e.g., tmux attach".to_string(),
        "LocalForward" => "e.g., 8080:localhost:80, 3000:localhost:3000".to_string(),
        "RemoteForward" => "e.g., 80:localhost:8080".to_string(),
        "DynamicForward" => "e.g., 1080, 1081".to_string(),
        "ControlPath" => "e.g., ~/.ssh/master-%r@%h:%p".to_string(),
        "ControlPersist" => "e.g., 10m, 4h, yes, no".to_string(),
        "PreferredAuthentications" => "e.g., publickey,password".to_string(),
        "PubkeyAcceptedAlgorithms"
        | "HostbasedAcceptedAlgorithms"
        | "HostKeyAlgorithms"
        | "Ciphers"
        | "MACs"
        | "KexAlgorithms" => "algorithms (+/-/^ prefix supported)".to_string(),
        "BindAddress" => "IP, hostname, * (all), or localhost".to_string(),
        "CanonicalDomains" => "e.g., example.com, internal.net".to_string(),
        "CanonicalizePermittedCNAMEs" => "e.g., *.example.com:example.net".to_string(),
        "LocalCommand" => "e.g., echo 'Connected to %h'".to_string(),
        "SendEnv" => "e.g., LANG, LC_*, TERM".to_string(),
        "SetEnv" => "e.g., FOO=bar, DEBUG=1".to_string(),
        _ => String::new(),
    };
    Ok(placeholder)
}

/// Port of `GetFieldsByCategory` (`internal/adapters/ui/field_help.go:684`).
pub fn get_fields_by_category(category: String) -> Result<Vec<String>, String> {
    let fields: Vec<&str> = match category.as_str() {
        "Basic" => vec!["Alias", "Host", "Port", "User", "Keys", "Tags"],
        "Connection" => vec![
            "ProxyJump",
            "ProxyCommand",
            "RemoteCommand",
            "ConnectTimeout",
            "ConnectionAttempts",
            "SessionType",
            "RequestTTY",
            "Compression",
            "BatchMode",
            "IPQoS",
            "BindAddress",
            "BindInterface",
            "AddressFamily",
            "CanonicalizeHostname",
            "CanonicalDomains",
            "CanonicalizeFallbackLocal",
            "CanonicalizeMaxDots",
            "CanonicalizePermittedCNAMEs",
        ],
        "Forwarding" => vec![
            "LocalForward",
            "RemoteForward",
            "DynamicForward",
            "ForwardAgent",
            "ForwardX11",
            "ForwardX11Trusted",
            "ClearAllForwardings",
            "ExitOnForwardFailure",
            "GatewayPorts",
        ],
        "Authentication" => vec![
            "PubkeyAuthentication",
            "PasswordAuthentication",
            "PreferredAuthentications",
            "IdentitiesOnly",
            "AddKeysToAgent",
            "KbdInteractiveAuthentication",
            "NumberOfPasswordPrompts",
            "IdentityAgent",
            "PubkeyAcceptedAlgorithms",
            "HostbasedAcceptedAlgorithms",
        ],
        "Multiplexing" => vec!["ControlMaster", "ControlPath", "ControlPersist"],
        "Keep-Alive" => vec!["ServerAliveInterval", "ServerAliveCountMax", "TCPKeepAlive"],
        "Security" => vec![
            "StrictHostKeyChecking",
            "UserKnownHostsFile",
            "HostKeyAlgorithms",
            "Ciphers",
            "MACs",
            "CheckHostIP",
            "FingerprintHash",
            "VerifyHostKeyDNS",
            "UpdateHostKeys",
            "HashKnownHosts",
            "VisualHostKey",
        ],
        "Cryptography" => vec!["KexAlgorithms"],
        "Command" => vec!["LocalCommand", "PermitLocalCommand", "EscapeChar"],
        "Environment" => vec!["SendEnv", "SetEnv"],
        "Debugging" => vec!["LogLevel"],
        _ => vec![],
    };
    Ok(fields.into_iter().map(String::from).collect())
}

/// Port of `GetAllCategories` (`internal/adapters/ui/field_help.go:703`).
pub fn get_all_categories() -> Result<Vec<String>, String> {
    Ok(vec![
        "Basic".to_string(),
        "Connection".to_string(),
        "Forwarding".to_string(),
        "Authentication".to_string(),
        "Multiplexing".to_string(),
        "Keep-Alive".to_string(),
        "Security".to_string(),
        "Debugging".to_string(),
    ])
}

/// Port of `GetNetworkInterfaces` (`internal/adapters/ui/network_interfaces.go:23`).
pub fn get_network_interfaces() -> Result<Vec<String>, String> {
    let mut names = Vec::new();

    #[cfg(target_os = "macos")]
    {
        if let Ok(output) = Command::new("ifconfig").arg("-lu").output()
            && output.status.success()
        {
            let stdout = String::from_utf8_lossy(&output.stdout);
            for part in stdout.split_whitespace() {
                if !part.is_empty() {
                    names.push(part.to_string());
                }
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        if let Ok(entries) = fs::read_dir("/sys/class/net") {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let flags_path = entry.path().join("flags");
                if let Ok(flags_str) = fs::read_to_string(flags_path) {
                    let trimmed = flags_str.trim().trim_start_matches("0x");
                    if let Ok(flags) = u32::from_str_radix(trimmed, 16) {
                        // IFF_UP = 0x1
                        if flags & 0x1 != 0 {
                            names.push(name);
                        }
                    }
                }
            }
        }
    }

    names.sort();
    Ok(names)
}

/// Port of `DefaultStatusText` (`internal/adapters/ui/status_bar.go:22`).
pub fn default_status_text() -> Result<String, String> {
    Ok("[white]↑↓[-] Navigate  • [white]Enter[-] SSH  • [white]f[-] Forward  • [white]x[-] Stop Forward  • [white]c[-] Copy SSH  • [white]a[-] Add  • [white]e[-] Edit  • [white]g[-] Ping  • [white]d[-] Delete  • [white]p[-] Pin/Unpin  • [white]/[-] Search  • [white]q[-] Quit".to_string())
}

fn user_home_dir() -> Option<String> {
    std::env::var("HOME").ok().filter(|s| !s.is_empty())
}

/// Port of `GetAvailableSSHKeys` (`internal/adapters/ui/utils.go:485`).
pub fn get_available_ssh_keys() -> Result<Vec<String>, String> {
    let Some(home_dir) = user_home_dir() else {
        return Ok(Vec::new());
    };
    let ssh_dir = Path::new(&home_dir).join(".ssh");
    let mut keys = Vec::new();

    let common_key_files = [
        "id_ed25519",
        "id_rsa",
        "id_ecdsa",
        "id_dsa",
        "id_ed25519_sk",
        "id_ecdsa_sk",
    ];

    for key_name in common_key_files {
        let key_path = ssh_dir.join(key_name);
        if let Ok(meta) = fs::metadata(&key_path)
            && !meta.is_dir()
            && File::open(&key_path).is_ok()
        {
            keys.push(format!("~/.ssh/{key_name}"));
        }
    }

    let Ok(read_dir) = fs::read_dir(&ssh_dir) else {
        return Ok(keys);
    };
    let mut entries: Vec<_> = read_dir.flatten().collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".pub")
            || name == "known_hosts"
            || name == "config"
            || name == "authorized_keys"
            || name.starts_with('.')
        {
            continue;
        }
        if common_key_files.contains(&name.as_str()) {
            continue;
        }
        if let Ok(mut file) = File::open(&path) {
            let mut buf = [0u8; 100];
            if let Ok(n) = file.read(&mut buf)
                && n > 0
            {
                let content = String::from_utf8_lossy(&buf[..n]);
                if content.contains("PRIVATE KEY") || content.contains("SSH2 ENCRYPTED PRIVATE KEY")
                {
                    keys.push(format!("~/.ssh/{name}"));
                }
            }
        }
    }

    Ok(keys)
}

/// Port of `GetAvailableKnownHostsFiles` (`internal/adapters/ui/utils.go:575`).
pub fn get_available_known_hosts_files() -> Result<Vec<String>, String> {
    let Some(home_dir) = user_home_dir() else {
        return Ok(Vec::new());
    };
    let mut files = Vec::new();
    let ssh_dir = Path::new(&home_dir).join(".ssh");

    let common_paths = [
        ssh_dir.join("known_hosts"),
        ssh_dir.join("known_hosts2"),
        ssh_dir.join("known_hosts.old"),
        Path::new("/etc/ssh/ssh_known_hosts").to_path_buf(),
        Path::new("/etc/ssh/ssh_known_hosts2").to_path_buf(),
    ];

    for path in &common_paths {
        if let Ok(meta) = fs::metadata(path)
            && !meta.is_dir()
            && File::open(path).is_ok()
        {
            let path_str = path.to_string_lossy();
            if let Some(rel) = path_str.strip_prefix(&home_dir) {
                files.push(format!("~{rel}"));
            } else {
                files.push(path_str.into_owned());
            }
        }
    }

    if let Ok(read_dir) = fs::read_dir(&ssh_dir) {
        let mut entries: Vec<_> = read_dir.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            if path.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.contains("known_hosts") && !name.ends_with(".pub") {
                let tilde_notation = format!("~/.ssh/{name}");
                if !files.contains(&tilde_notation) && File::open(&path).is_ok() {
                    files.push(tilde_notation);
                }
            }
        }
    }

    Ok(files)
}
