use chrono::{DateTime, FixedOffset, Local};
use unicode_width::UnicodeWidthStr;

use crate::domain::Server;

const SSH_YES: &str = "yes";
const SSH_NO: &str = "no";
const SSH_FORCE: &str = "force";
const SSH_AUTO: &str = "auto";
const SESSION_TYPE_NONE: &str = "none";
const SESSION_TYPE_SUBSYSTEM: &str = "subsystem";

pub fn cell_pad(s: &str, width: usize) -> String {
    let w = UnicodeWidthStr::width(s);
    if w >= width {
        s.to_string()
    } else {
        format!("{s}{}", " ".repeat(width - w))
    }
}

pub fn pinned_icon(pinned_at: Option<DateTime<FixedOffset>>) -> &'static str {
    if pinned_at.is_none() { "📡" } else { "📌" }
}

pub fn humanize_duration(t: Option<DateTime<FixedOffset>>) -> String {
    let Some(dt) = t else {
        return "never".to_string();
    };
    let d = Local::now().signed_duration_since(dt);
    let secs = d.num_seconds();
    if secs < 60 {
        return "just now".to_string();
    }
    let mins = d.num_minutes();
    if mins < 60 {
        return format!("{mins}m ago");
    }
    let hours = d.num_hours();
    if hours < 48 {
        return format!("{hours}h ago");
    }
    let days = hours / 24;
    if days < 60 {
        return format!("{days}d ago");
    }
    if days < 365 {
        let months = (days / 30).max(1);
        return format!("{months}mo ago");
    }
    let years = (days / 365).max(1);
    format!("{years}y ago")
}

pub fn render_tag_badges_for_list(tags: &[String]) -> String {
    if tags.is_empty() {
        return String::new();
    }
    let max_tags = 2;
    let shown = &tags[..tags.len().min(max_tags)];
    let mut parts: Vec<String> = shown
        .iter()
        .map(|t| format!("[black:#5FAFFF] {t} [-:-:-]"))
        .collect();
    if tags.len() > shown.len() {
        parts.push(format!("[#8A8A8A]+{}[-]", tags.len() - shown.len()));
    }
    parts.join(" ")
}

pub fn short_commit(c: &str) -> String {
    let c = c.trim();
    if c.is_empty() || c == "unknown" || c == "(devel)" {
        return String::new();
    }
    c.chars().take(7).collect()
}

pub fn build_ssh_command(s: &Server) -> String {
    let mut parts = vec!["ssh".to_string()];

    // Proxy options
    if !s.proxy_jump.is_empty() {
        parts.push("-J".to_string());
        parts.push(quote_if_needed(&s.proxy_jump));
    }
    add_quoted_option(&mut parts, "ProxyCommand", &s.proxy_command);

    // Connection timing options
    add_option(&mut parts, "ConnectTimeout", &s.connect_timeout);
    add_option(&mut parts, "ConnectionAttempts", &s.connection_attempts);
    if !s.bind_address.is_empty() {
        parts.push("-b".to_string());
        parts.push(s.bind_address.clone());
    }
    if !s.bind_interface.is_empty() {
        parts.push("-B".to_string());
        parts.push(s.bind_interface.clone());
    }
    add_option(&mut parts, "AddressFamily", &s.address_family);
    add_option(&mut parts, "IPQoS", &s.ip_qos);
    add_option(&mut parts, "CanonicalizeHostname", &s.canonicalize_hostname);
    add_option(&mut parts, "CanonicalDomains", &s.canonical_domains);
    add_option(
        &mut parts,
        "CanonicalizeFallbackLocal",
        &s.canonicalize_fallback_local,
    );
    add_option(&mut parts, "CanonicalizeMaxDots", &s.canonicalize_max_dots);
    add_quoted_option(
        &mut parts,
        "CanonicalizePermittedCNAMEs",
        &s.canonicalize_permitted_cnames,
    );

    // Port forwarding options
    for fwd in &s.local_forward {
        parts.push("-L".to_string());
        parts.push(fwd.clone());
    }
    for fwd in &s.remote_forward {
        parts.push("-R".to_string());
        parts.push(fwd.clone());
    }
    for fwd in &s.dynamic_forward {
        parts.push("-D".to_string());
        parts.push(fwd.clone());
    }
    if s.clear_all_forwardings == SSH_YES {
        parts.push("-o".to_string());
        parts.push("ClearAllForwardings=yes".to_string());
    }
    if s.exit_on_forward_failure == SSH_YES {
        parts.push("-o".to_string());
        parts.push("ExitOnForwardFailure=yes".to_string());
    }
    if !s.gateway_ports.is_empty() {
        parts.push("-o".to_string());
        parts.push(format!("GatewayPorts={}", s.gateway_ports));
    }

    // Auth options
    add_option(&mut parts, "PubkeyAuthentication", &s.pubkey_authentication);
    add_option(
        &mut parts,
        "PubkeyAcceptedAlgorithms",
        &s.pubkey_accepted_algorithms,
    );
    add_option(
        &mut parts,
        "HostbasedAcceptedAlgorithms",
        &s.hostbased_accepted_algorithms,
    );
    add_option(
        &mut parts,
        "PasswordAuthentication",
        &s.password_authentication,
    );
    add_option(
        &mut parts,
        "PreferredAuthentications",
        &s.preferred_authentications,
    );
    add_option(&mut parts, "IdentitiesOnly", &s.identities_only);
    add_option(&mut parts, "AddKeysToAgent", &s.add_keys_to_agent);
    add_quoted_option(&mut parts, "IdentityAgent", &s.identity_agent);
    add_option(
        &mut parts,
        "KbdInteractiveAuthentication",
        &s.kbd_interactive_authentication,
    );
    add_option(
        &mut parts,
        "NumberOfPasswordPrompts",
        &s.number_of_password_prompts,
    );

    // Forwarding options
    if s.forward_agent == SSH_YES {
        parts.push("-A".to_string());
    } else if s.forward_agent == SSH_NO {
        parts.push("-a".to_string());
    }
    if s.forward_x11 == SSH_YES {
        parts.push("-X".to_string());
    } else if s.forward_x11 == SSH_NO {
        parts.push("-x".to_string());
    }
    if s.forward_x11_trusted == SSH_YES {
        parts.push("-Y".to_string());
    }

    // Multiplexing options
    add_option(&mut parts, "ControlMaster", &s.control_master);
    add_quoted_option(&mut parts, "ControlPath", &s.control_path);
    add_option(&mut parts, "ControlPersist", &s.control_persist);

    // Connection reliability
    add_option(&mut parts, "ServerAliveInterval", &s.server_alive_interval);
    add_option(&mut parts, "ServerAliveCountMax", &s.server_alive_count_max);
    if s.compression == SSH_YES {
        parts.push("-C".to_string());
    }
    add_option(&mut parts, "TCPKeepAlive", &s.tcp_keep_alive);
    if s.batch_mode == SSH_YES {
        parts.push("-o".to_string());
        parts.push("BatchMode=yes".to_string());
    }

    // Security options
    add_option(
        &mut parts,
        "StrictHostKeyChecking",
        &s.strict_host_key_checking,
    );
    add_option(&mut parts, "CheckHostIP", &s.check_host_ip);
    add_option(&mut parts, "FingerprintHash", &s.fingerprint_hash);
    add_quoted_option(&mut parts, "UserKnownHostsFile", &s.user_known_hosts_file);
    add_option(&mut parts, "HostKeyAlgorithms", &s.host_key_algorithms);
    if !s.macs.is_empty() {
        parts.push("-m".to_string());
        parts.push(s.macs.clone());
    }
    if !s.ciphers.is_empty() {
        parts.push("-c".to_string());
        parts.push(s.ciphers.clone());
    }
    add_option(&mut parts, "KexAlgorithms", &s.kex_algorithms);
    add_option(&mut parts, "VerifyHostKeyDNS", &s.verify_host_key_dns);
    add_option(&mut parts, "UpdateHostKeys", &s.update_host_keys);
    add_option(&mut parts, "HashKnownHosts", &s.hash_known_hosts);
    add_option(&mut parts, "VisualHostKey", &s.visual_host_key);

    // Command execution
    add_quoted_option(&mut parts, "LocalCommand", &s.local_command);
    add_option(&mut parts, "PermitLocalCommand", &s.permit_local_command);
    if !s.escape_char.is_empty() {
        parts.push("-e".to_string());
        parts.push(s.escape_char.clone());
    }

    // Environment options
    for env in &s.send_env {
        parts.push("-o".to_string());
        parts.push(format!("SendEnv={env}"));
    }
    for env in &s.set_env {
        parts.push("-o".to_string());
        parts.push(format!("SetEnv={}", quote_if_needed(env)));
    }

    // TTY and logging
    if !s.request_tty.is_empty() {
        match s.request_tty.as_str() {
            SSH_YES => parts.push("-t".to_string()),
            SSH_NO => parts.push("-T".to_string()),
            SSH_FORCE => parts.push("-tt".to_string()),
            SSH_AUTO => {}
            other => {
                parts.push("-o".to_string());
                parts.push(format!("RequestTTY={other}"));
            }
        }
    }
    if !s.log_level.is_empty() {
        match s.log_level.to_lowercase().as_str() {
            "quiet" => parts.push("-q".to_string()),
            "verbose" | "debug" | "debug1" => parts.push("-v".to_string()),
            "debug2" => parts.push("-vv".to_string()),
            "debug3" => parts.push("-vvv".to_string()),
            _ => {}
        }
    }
    if !s.session_type.is_empty() {
        match s.session_type.as_str() {
            SESSION_TYPE_NONE => parts.push("-N".to_string()),
            SESSION_TYPE_SUBSYSTEM => parts.push("-s".to_string()),
            other => {
                parts.push("-o".to_string());
                parts.push(format!("SessionType={other}"));
            }
        }
    }

    // Port
    if s.port != 0 && s.port != 22 {
        parts.push("-p".to_string());
        parts.push(s.port.to_string());
    }

    // Identity files
    for key_file in &s.identity_files {
        parts.push("-i".to_string());
        parts.push(quote_if_needed(key_file));
    }

    // User@Host
    let user_host = if !s.user.is_empty() && !s.host.is_empty() {
        format!("{}@{}", s.user, s.host)
    } else if !s.host.is_empty() {
        s.host.clone()
    } else {
        s.alias.clone()
    };
    parts.push(user_host);

    // RemoteCommand
    if !s.remote_command.is_empty() {
        if s.remote_command == SESSION_TYPE_NONE {
            parts.push("-o".to_string());
            parts.push("RemoteCommand=none".to_string());
        } else {
            parts.push(quote_if_needed(&s.remote_command));
        }
    }

    parts.join(" ")
}

fn add_option(parts: &mut Vec<String>, key: &str, value: &str) {
    if !value.is_empty() {
        parts.push("-o".to_string());
        parts.push(format!("{key}={value}"));
    }
}

fn add_quoted_option(parts: &mut Vec<String>, key: &str, value: &str) {
    if !value.is_empty() {
        parts.push("-o".to_string());
        parts.push(format!("{key}={}", quote_if_needed(value)));
    }
}

fn quote_if_needed(val: &str) -> String {
    if val.contains([' ', '\t']) {
        format!("{val:?}")
    } else {
        val.to_string()
    }
}
