use std::collections::HashMap;

use chrono::DateTime;

use crate::domain::Server;
use crate::ssh_config_file::ast::{Config, Host, KV, Node};
use crate::ssh_config_file::metadata_manager::ServerMetadata;

pub fn to_domain_server(cfg: &Config) -> Vec<Server> {
    cfg.hosts.iter().filter_map(host_to_server).collect()
}

/// Maps one `Host` block to a [`Server`]. Returns `None` for blocks with no
/// concrete alias (only wildcard / negated patterns, or the implicit global block).
pub fn host_to_server(host: &Host) -> Option<Server> {
    let mut aliases = Vec::with_capacity(host.patterns.len());
    for pattern in &host.patterns {
        let alias = pattern.as_str();
        if alias
            .chars()
            .any(|c| matches!(c, '!' | '*' | '?' | '[' | ']'))
        {
            continue;
        }
        aliases.push(alias.to_string());
    }
    if aliases.is_empty() {
        return None;
    }
    let mut server = Server {
        alias: aliases[0].clone(),
        aliases,
        port: 22,
        identity_files: Vec::new(),
        ..Default::default()
    };

    for node in &host.nodes {
        if let Node::KV(kv) = node {
            map_kv_to_server(&mut server, kv);
        }
    }
    Some(server)
}

fn map_kv_to_server(server: &mut Server, kv: &KV) {
    let key = kv.key.to_lowercase();
    let value = &kv.value;

    if map_basic_config(server, &key, value)
        || map_connection_config(server, &key, value)
        || map_forwarding_config(server, &key, value)
        || map_authentication_config(server, &key, value)
        || map_security_config(server, &key, value)
        || map_environment_config(server, &key, value)
    {
        return;
    }
    map_debug_config(server, &key, value);
}

fn map_basic_config(server: &mut Server, key: &str, value: &str) -> bool {
    match key {
        "hostname" => server.host = value.to_string(),
        "user" => server.user = value.to_string(),
        "port" => {
            if let Ok(port) = value.parse::<i32>() {
                server.port = port;
            }
        }
        "identityfile" => server.identity_files.push(value.to_string()),
        _ => return false,
    }
    true
}

fn map_connection_config(server: &mut Server, key: &str, value: &str) -> bool {
    match key {
        "proxycommand" => server.proxy_command = value.to_string(),
        "proxyjump" => server.proxy_jump = value.to_string(),
        "remotecommand" => server.remote_command = value.to_string(),
        "requesttty" => server.request_tty = value.to_string(),
        "sessiontype" => server.session_type = value.to_string(),
        "connecttimeout" => server.connect_timeout = value.to_string(),
        "connectionattempts" => server.connection_attempts = value.to_string(),
        "bindaddress" => server.bind_address = value.to_string(),
        "bindinterface" => server.bind_interface = value.to_string(),
        "addressfamily" => server.address_family = value.to_string(),
        "exitonforwardfailure" => server.exit_on_forward_failure = value.to_string(),
        "ipqos" => server.ip_qos = value.to_string(),
        "canonicalizehostname" => server.canonicalize_hostname = value.to_string(),
        "canonicaldomains" => server.canonical_domains = value.to_string(),
        "canonicalizefallbacklocal" => server.canonicalize_fallback_local = value.to_string(),
        "canonicalizemaxdots" => server.canonicalize_max_dots = value.to_string(),
        "canonicalizepermittedcnames" => server.canonicalize_permitted_cnames = value.to_string(),
        "serveraliveinterval" => server.server_alive_interval = value.to_string(),
        "serveralivecountmax" => server.server_alive_count_max = value.to_string(),
        "compression" => server.compression = value.to_string(),
        "tcpkeepalive" => server.tcp_keep_alive = value.to_string(),
        "batchmode" => server.batch_mode = value.to_string(),
        "controlmaster" => server.control_master = value.to_string(),
        "controlpath" => server.control_path = value.to_string(),
        "controlpersist" => server.control_persist = value.to_string(),
        _ => return false,
    }
    true
}

fn map_forwarding_config(server: &mut Server, key: &str, value: &str) -> bool {
    match key {
        "localforward" => server
            .local_forward
            .push(convert_config_forward_to_cli_format(value)),
        "remoteforward" => server
            .remote_forward
            .push(convert_config_forward_to_cli_format(value)),
        "dynamicforward" => server.dynamic_forward.push(value.to_string()),
        "clearallforwardings" => server.clear_all_forwardings = value.to_string(),
        "gatewayports" => server.gateway_ports = value.to_string(),
        "forwardagent" => server.forward_agent = value.to_string(),
        "forwardx11" => server.forward_x11 = value.to_string(),
        "forwardx11trusted" => server.forward_x11_trusted = value.to_string(),
        _ => return false,
    }
    true
}

fn map_authentication_config(server: &mut Server, key: &str, value: &str) -> bool {
    match key {
        "pubkeyauthentication" => server.pubkey_authentication = value.to_string(),
        "pubkeyacceptedalgorithms" | "pubkeyacceptedkeytypes" => {
            server.pubkey_accepted_algorithms = value.to_string()
        }
        "hostbasedacceptedalgorithms" | "hostbasedkeytypes" | "hostbasedacceptedkeytypes" => {
            server.hostbased_accepted_algorithms = value.to_string()
        }
        "passwordauthentication" => server.password_authentication = value.to_string(),
        "preferredauthentications" => server.preferred_authentications = value.to_string(),
        "identitiesonly" => server.identities_only = value.to_string(),
        "addkeystoagent" => server.add_keys_to_agent = value.to_string(),
        "identityagent" => server.identity_agent = value.to_string(),
        "kbdinteractiveauthentication" | "challengeresponseauthentication" => {
            server.kbd_interactive_authentication = value.to_string()
        }
        "numberofpasswordprompts" => server.number_of_password_prompts = value.to_string(),
        _ => return false,
    }
    true
}

fn map_security_config(server: &mut Server, key: &str, value: &str) -> bool {
    match key {
        "stricthostkeychecking" => server.strict_host_key_checking = value.to_string(),
        "checkhostip" => server.check_host_ip = value.to_string(),
        "fingerprinthash" => server.fingerprint_hash = value.to_string(),
        "userknownhostsfile" => server.user_known_hosts_file = value.to_string(),
        "hostkeyalgorithms" => server.host_key_algorithms = value.to_string(),
        "macs" => server.macs = value.to_string(),
        "ciphers" => server.ciphers = value.to_string(),
        "kexalgorithms" => server.kex_algorithms = value.to_string(),
        "verifyhostkeydns" => server.verify_host_key_dns = value.to_string(),
        "updatehostkeys" => server.update_host_keys = value.to_string(),
        "hashknownhosts" => server.hash_known_hosts = value.to_string(),
        "visualhostkey" => server.visual_host_key = value.to_string(),
        _ => return false,
    }
    true
}

fn map_environment_config(server: &mut Server, key: &str, value: &str) -> bool {
    match key {
        "localcommand" => server.local_command = value.to_string(),
        "permitlocalcommand" => server.permit_local_command = value.to_string(),
        "escapechar" => server.escape_char = value.to_string(),
        "sendenv" => server.send_env.push(value.to_string()),
        "setenv" => server.set_env.push(value.to_string()),
        _ => return false,
    }
    true
}

fn map_debug_config(server: &mut Server, key: &str, value: &str) -> bool {
    match key {
        "loglevel" => server.log_level = value.to_string(),
        _ => return false,
    }
    true
}

pub fn merge_metadata(
    mut servers: Vec<Server>,
    metadata: &HashMap<String, ServerMetadata>,
) -> Vec<Server> {
    for server in &mut servers {
        server.last_seen = None;
        if let Some(meta) = metadata.get(&server.alias) {
            server.tags = meta.tags.clone();
            server.ssh_count = meta.ssh_count;
            if !meta.last_seen.is_empty()
                && let Ok(dt) = DateTime::parse_from_rfc3339(&meta.last_seen)
            {
                server.last_seen = Some(dt);
            }
            if !meta.pinned_at.is_empty()
                && let Ok(dt) = DateTime::parse_from_rfc3339(&meta.pinned_at)
            {
                server.pinned_at = Some(dt);
            }
        }
    }
    servers
}

pub fn convert_config_forward_to_cli_format(forward: &str) -> String {
    if let Some(last_space) = forward.rfind(' ') {
        let local_part = &forward[..last_space];
        let remote_part = &forward[last_space + 1..];
        format!("{local_part}:{remote_part}")
    } else {
        forward.to_string()
    }
}
