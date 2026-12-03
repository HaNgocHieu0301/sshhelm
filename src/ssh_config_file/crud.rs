use crate::domain::Server;
use crate::ssh_config_file::ast::{Config, Host, KV, Node, Pattern};

pub const MAX_BACKUPS: usize = 10;
pub const TEMP_SUFFIX: &str = ".tmp";
pub const BACKUP_SUFFIX: &str = "sshhelm.backup";
pub const SSH_CONFIG_PERMS: u32 = 0o600;
pub const ORIGINAL_BACKUP_NAME: &str = "config.original.backup";

/// Substring matches; when there are none, aliases matched letter by letter.
pub fn filter_servers(servers: &[Server], query: &str) -> Vec<Server> {
    let terms = query_terms(query);
    let pick = |fuzzy: bool| -> Vec<Server> {
        servers
            .iter()
            .filter(|s| !terms.is_empty() && terms.iter().all(|t| term_matches(s, t, fuzzy)))
            .cloned()
            .collect()
    };
    let exact = pick(false);
    if exact.is_empty() { pick(true) } else { exact }
}

/// Every whitespace-separated term matches as a substring (see [`term_matches`]).
pub fn matches_query(server: &Server, query_lower: &str) -> bool {
    let terms = query_terms(query_lower);
    !terms.is_empty() && terms.iter().all(|t| term_matches(server, t, false))
}

/// Lowercased terms of a search; `tag: x` is one term `tag:x`.
pub fn query_terms(query: &str) -> Vec<String> {
    let mut q = query.to_lowercase();
    while q.contains("tag: ") {
        q = q.replace("tag: ", "tag:");
    }
    q.split_whitespace().map(str::to_string).collect()
}

/// `tag:<text>` matches tags only. Otherwise a substring of host, user, a tag
/// or an alias; with `fuzzy`, also the letters in order in an alias (`pa1` → `prod-api-01`).
pub fn term_matches(server: &Server, term: &str, fuzzy: bool) -> bool {
    if let Some(tag) = term.strip_prefix("tag:") {
        let tag = tag.trim();
        return server.tags.iter().any(|t| t.to_lowercase().contains(tag));
    }
    let lower = |v: &str| v.to_lowercase();
    lower(&server.host).contains(term)
        || lower(&server.user).contains(term)
        || server.tags.iter().any(|t| lower(t).contains(term))
        || server.aliases.iter().any(|a| lower(a).contains(term))
        || (fuzzy
            && server
                .aliases
                .iter()
                .any(|a| subsequence(&lower(a), term).is_some()))
}

/// Char indices of `needle`'s chars found in order in `hay`, if all are found.
pub fn subsequence(hay: &str, needle: &str) -> Option<Vec<usize>> {
    let mut found = Vec::new();
    let mut want = needle.chars().peekable();
    for (i, c) in hay.chars().enumerate() {
        if want.peek() == Some(&c) {
            found.push(i);
            want.next();
        }
    }
    want.peek().is_none().then_some(found)
}

pub fn server_exists(cfg: &Config, alias: &str) -> bool {
    find_host_by_alias_index(cfg, alias).is_some()
}

pub fn find_host_by_alias_index(cfg: &Config, alias: &str) -> Option<usize> {
    cfg.hosts
        .iter()
        .position(|h| host_contains_pattern(h, alias))
}

pub fn host_contains_pattern(host: &Host, target: &str) -> bool {
    host.patterns.iter().any(|p| p.as_str() == target)
}

/// Indent of new key lines when nothing in the file shows another one.
pub const DEFAULT_INDENT: usize = 2;

/// Indent used by the file: that of the first key line under a `Host`.
pub fn config_indent(cfg: &Config) -> usize {
    cfg.hosts
        .iter()
        .filter(|h| !h.implicit)
        .find_map(host_indent)
        .unwrap_or(DEFAULT_INDENT)
}

/// [`create_host_from_server`] with key lines indented by `indent` spaces.
pub fn create_host_from_server_indented(server: &Server, indent: usize) -> Host {
    let mut host = create_host_from_server(server);
    for node in &mut host.nodes {
        if let Node::KV(kv) = node {
            kv.leading_space = indent;
        }
    }
    host
}

pub fn create_host_from_server(server: &Server) -> Host {
    // No comment on the `Host` line: sshhelm never writes comments into the
    // config, and the Quick Add preview must match what is written.
    let mut host = Host::new(vec![Pattern::new(&server.alias)]);

    // Basic config
    add_kv_node_if_not_empty(&mut host, "HostName", &server.host);
    add_kv_node_if_not_empty(&mut host, "User", &server.user);
    if server.port != 0 {
        add_kv_node_if_not_empty(&mut host, "Port", &server.port.to_string());
    }
    for identity_file in &server.identity_files {
        add_kv_node_if_not_empty(&mut host, "IdentityFile", identity_file);
    }

    // Connection and proxy settings
    add_kv_node_if_not_empty(&mut host, "ProxyJump", &server.proxy_jump);
    add_kv_node_if_not_empty(&mut host, "ProxyCommand", &server.proxy_command);
    add_kv_node_if_not_empty(&mut host, "RemoteCommand", &server.remote_command);
    add_kv_node_if_not_empty(&mut host, "RequestTTY", &server.request_tty);
    add_kv_node_if_not_empty(&mut host, "ConnectTimeout", &server.connect_timeout);
    add_kv_node_if_not_empty(&mut host, "ConnectionAttempts", &server.connection_attempts);

    // Port forwarding
    for forward in &server.local_forward {
        let cfg_fmt = convert_cli_forward_to_config_format(forward);
        add_kv_node_if_not_empty(&mut host, "LocalForward", &cfg_fmt);
    }
    for forward in &server.remote_forward {
        let cfg_fmt = convert_cli_forward_to_config_format(forward);
        add_kv_node_if_not_empty(&mut host, "RemoteForward", &cfg_fmt);
    }
    for forward in &server.dynamic_forward {
        add_kv_node_if_not_empty(&mut host, "DynamicForward", forward);
    }

    // Authentication and key management
    add_kv_node_if_not_empty(
        &mut host,
        "PubkeyAuthentication",
        &server.pubkey_authentication,
    );
    add_kv_node_if_not_empty(
        &mut host,
        "PubkeyAcceptedAlgorithms",
        &server.pubkey_accepted_algorithms,
    );
    add_kv_node_if_not_empty(
        &mut host,
        "HostbasedAcceptedAlgorithms",
        &server.hostbased_accepted_algorithms,
    );
    add_kv_node_if_not_empty(
        &mut host,
        "PasswordAuthentication",
        &server.password_authentication,
    );
    add_kv_node_if_not_empty(
        &mut host,
        "PreferredAuthentications",
        &server.preferred_authentications,
    );
    add_kv_node_if_not_empty(&mut host, "IdentitiesOnly", &server.identities_only);
    add_kv_node_if_not_empty(&mut host, "AddKeysToAgent", &server.add_keys_to_agent);
    add_kv_node_if_not_empty(&mut host, "IdentityAgent", &server.identity_agent);

    // Agent and X11 forwarding
    add_kv_node_if_not_empty(&mut host, "ForwardAgent", &server.forward_agent);
    add_kv_node_if_not_empty(&mut host, "ForwardX11", &server.forward_x11);
    add_kv_node_if_not_empty(&mut host, "ForwardX11Trusted", &server.forward_x11_trusted);

    // Connection multiplexing
    add_kv_node_if_not_empty(&mut host, "ControlMaster", &server.control_master);
    add_kv_node_if_not_empty(&mut host, "ControlPath", &server.control_path);
    add_kv_node_if_not_empty(&mut host, "ControlPersist", &server.control_persist);

    // Connection reliability
    add_kv_node_if_not_empty(
        &mut host,
        "ServerAliveInterval",
        &server.server_alive_interval,
    );
    add_kv_node_if_not_empty(
        &mut host,
        "ServerAliveCountMax",
        &server.server_alive_count_max,
    );
    add_kv_node_if_not_empty(&mut host, "Compression", &server.compression);
    add_kv_node_if_not_empty(&mut host, "TCPKeepAlive", &server.tcp_keep_alive);
    add_kv_node_if_not_empty(&mut host, "BatchMode", &server.batch_mode);

    // Security
    add_kv_node_if_not_empty(
        &mut host,
        "StrictHostKeyChecking",
        &server.strict_host_key_checking,
    );
    add_kv_node_if_not_empty(
        &mut host,
        "UserKnownHostsFile",
        &server.user_known_hosts_file,
    );
    add_kv_node_if_not_empty(&mut host, "HostKeyAlgorithms", &server.host_key_algorithms);
    add_kv_node_if_not_empty(&mut host, "VerifyHostKeyDNS", &server.verify_host_key_dns);
    add_kv_node_if_not_empty(&mut host, "UpdateHostKeys", &server.update_host_keys);
    add_kv_node_if_not_empty(&mut host, "HashKnownHosts", &server.hash_known_hosts);
    add_kv_node_if_not_empty(&mut host, "VisualHostKey", &server.visual_host_key);

    // Command execution
    add_kv_node_if_not_empty(&mut host, "LocalCommand", &server.local_command);
    add_kv_node_if_not_empty(
        &mut host,
        "PermitLocalCommand",
        &server.permit_local_command,
    );
    add_kv_node_if_not_empty(&mut host, "EscapeChar", &server.escape_char);

    // Environment settings
    for env in &server.send_env {
        add_kv_node_if_not_empty(&mut host, "SendEnv", env);
    }
    for env in &server.set_env {
        add_kv_node_if_not_empty(&mut host, "SetEnv", env);
    }

    // Debugging
    add_kv_node_if_not_empty(&mut host, "LogLevel", &server.log_level);

    host
}

pub fn add_kv_node_if_not_empty(host: &mut Host, key: &str, value: &str) {
    if value.is_empty() {
        return;
    }
    let indent = host_indent(host).unwrap_or(DEFAULT_INDENT);
    let kv = KV::new(key, value, indent);
    insert_kv_node_after_last_kv(host, kv);
}

pub fn insert_kv_node_after_last_kv(host: &mut Host, kv_node: KV) {
    let last_kv_index = host.nodes.iter().rposition(|n| matches!(n, Node::KV(_)));
    let node = Node::KV(kv_node);
    match last_kv_index {
        None => {
            if host.nodes.is_empty() {
                host.nodes.push(node);
            } else {
                host.nodes.insert(0, node);
            }
        }
        Some(idx) => {
            host.nodes.insert(idx + 1, node);
        }
    }
}

pub fn remove_nodes_by_key(nodes: &mut Vec<Node>, key: &str) {
    nodes.retain(|node| match node {
        Node::KV(kv) => !kv.key.eq_ignore_ascii_case(key),
        _ => true,
    });
}

/// Scalar `Host` keys and their values for `server` (`""` = no line).
fn scalar_values(server: &Server) -> Vec<(&'static str, String)> {
    let port_value = if server.port != 0 {
        server.port.to_string()
    } else {
        String::new()
    };
    let new_server = server;
    let updates: [(&str, &str); 64] = [
        ("hostname", &new_server.host),
        ("user", &new_server.user),
        ("port", &port_value),
        ("proxycommand", &new_server.proxy_command),
        ("proxyjump", &new_server.proxy_jump),
        ("remotecommand", &new_server.remote_command),
        ("requesttty", &new_server.request_tty),
        ("sessiontype", &new_server.session_type),
        ("connecttimeout", &new_server.connect_timeout),
        ("connectionattempts", &new_server.connection_attempts),
        ("bindaddress", &new_server.bind_address),
        ("bindinterface", &new_server.bind_interface),
        ("addressfamily", &new_server.address_family),
        ("exitonforwardfailure", &new_server.exit_on_forward_failure),
        ("ipqos", &new_server.ip_qos),
        ("canonicalizehostname", &new_server.canonicalize_hostname),
        ("canonicaldomains", &new_server.canonical_domains),
        (
            "canonicalizefallbacklocal",
            &new_server.canonicalize_fallback_local,
        ),
        ("canonicalizemaxdots", &new_server.canonicalize_max_dots),
        (
            "canonicalizepermittedcnames",
            &new_server.canonicalize_permitted_cnames,
        ),
        ("clearallforwardings", &new_server.clear_all_forwardings),
        ("gatewayports", &new_server.gateway_ports),
        ("pubkeyauthentication", &new_server.pubkey_authentication),
        (
            "passwordauthentication",
            &new_server.password_authentication,
        ),
        (
            "preferredauthentications",
            &new_server.preferred_authentications,
        ),
        (
            "pubkeyacceptedalgorithms",
            &new_server.pubkey_accepted_algorithms,
        ),
        (
            "pubkeyacceptedkeytypes",
            &new_server.pubkey_accepted_algorithms,
        ),
        (
            "hostbasedacceptedalgorithms",
            &new_server.hostbased_accepted_algorithms,
        ),
        (
            "hostbasedkeytypes",
            &new_server.hostbased_accepted_algorithms,
        ),
        (
            "hostbasedacceptedkeytypes",
            &new_server.hostbased_accepted_algorithms,
        ),
        ("identitiesonly", &new_server.identities_only),
        ("addkeystoagent", &new_server.add_keys_to_agent),
        ("identityagent", &new_server.identity_agent),
        (
            "kbdinteractiveauthentication",
            &new_server.kbd_interactive_authentication,
        ),
        (
            "challengeresponseauthentication",
            &new_server.kbd_interactive_authentication,
        ),
        (
            "numberofpasswordprompts",
            &new_server.number_of_password_prompts,
        ),
        ("forwardagent", &new_server.forward_agent),
        ("forwardx11", &new_server.forward_x11),
        ("forwardx11trusted", &new_server.forward_x11_trusted),
        ("controlmaster", &new_server.control_master),
        ("controlpath", &new_server.control_path),
        ("controlpersist", &new_server.control_persist),
        ("serveraliveinterval", &new_server.server_alive_interval),
        ("serveralivecountmax", &new_server.server_alive_count_max),
        ("compression", &new_server.compression),
        ("tcpkeepalive", &new_server.tcp_keep_alive),
        ("batchmode", &new_server.batch_mode),
        (
            "stricthostkeychecking",
            &new_server.strict_host_key_checking,
        ),
        ("checkhostip", &new_server.check_host_ip),
        ("fingerprinthash", &new_server.fingerprint_hash),
        ("userknownhostsfile", &new_server.user_known_hosts_file),
        ("hostkeyalgorithms", &new_server.host_key_algorithms),
        ("macs", &new_server.macs),
        ("ciphers", &new_server.ciphers),
        ("kexalgorithms", &new_server.kex_algorithms),
        ("verifyhostkeydns", &new_server.verify_host_key_dns),
        ("updatehostkeys", &new_server.update_host_keys),
        ("hashknownhosts", &new_server.hash_known_hosts),
        ("visualhostkey", &new_server.visual_host_key),
        ("localcommand", &new_server.local_command),
        ("permitlocalcommand", &new_server.permit_local_command),
        ("escapechar", &new_server.escape_char),
        ("loglevel", &new_server.log_level),
        ("batchmode", &new_server.batch_mode),
    ];
    updates.iter().map(|(k, v)| (*k, v.to_string())).collect()
}

/// Indent of the first key line in `host`, if it has one.
pub fn host_indent(host: &Host) -> Option<usize> {
    host.nodes.iter().find_map(|n| match n {
        Node::KV(kv) => Some(kv.leading_space),
        _ => None,
    })
}

/// Applies `new_server` to `host`, touching only what differs from `old`: an
/// unchanged field keeps its line exactly (value, indent, comment, position),
/// so an empty Port stays absent and other lines are not re-indented.
pub fn update_host_nodes(host: &mut Host, old: &Server, new_server: &Server) {
    let before = scalar_values(old);
    let after = scalar_values(new_server);
    for ((key, old_value), (_, value)) in before.iter().zip(after.iter()) {
        if old_value == value {
            continue;
        }
        if !value.is_empty() {
            update_or_add_kv_node(host, key, value);
        } else {
            remove_nodes_by_key(&mut host.nodes, key);
        }
    }

    if old.identity_files != new_server.identity_files {
        replace_list(host, "IdentityFile", &new_server.identity_files);
    }

    if old.local_forward != new_server.local_forward {
        let v: Vec<String> = new_server
            .local_forward
            .iter()
            .map(|f| convert_cli_forward_to_config_format(f))
            .collect();
        replace_list(host, "LocalForward", &v);
    }

    if old.remote_forward != new_server.remote_forward {
        let v: Vec<String> = new_server
            .remote_forward
            .iter()
            .map(|f| convert_cli_forward_to_config_format(f))
            .collect();
        replace_list(host, "RemoteForward", &v);
    }

    if old.dynamic_forward != new_server.dynamic_forward {
        replace_list(host, "DynamicForward", &new_server.dynamic_forward);
    }

    if old.send_env != new_server.send_env {
        replace_list(host, "SendEnv", &new_server.send_env);
    }

    if old.set_env != new_server.set_env {
        replace_list(host, "SetEnv", &new_server.set_env);
    }
}

/// Replaces every `key` line with `values`, keeping the place of the first
/// old line when there was one.
fn replace_list(host: &mut Host, key: &str, values: &[String]) {
    let indent = host_indent(host).unwrap_or(DEFAULT_INDENT);
    let at = host
        .nodes
        .iter()
        .position(|n| matches!(n, Node::KV(kv) if kv.key.eq_ignore_ascii_case(key)));
    remove_nodes_by_key(&mut host.nodes, key);
    let new_nodes: Vec<Node> = values
        .iter()
        .filter(|v| !v.is_empty())
        .map(|v| Node::KV(KV::new(get_proper_key_case(key), v.as_str(), indent)))
        .collect();
    match at {
        Some(i) => {
            let i = i.min(host.nodes.len());
            host.nodes.splice(i..i, new_nodes);
        }
        None => {
            for n in new_nodes {
                if let Node::KV(kv) = n {
                    insert_kv_node_after_last_kv(host, kv);
                }
            }
        }
    }
}

pub fn update_or_add_kv_node(host: &mut Host, key: &str, new_value: &str) {
    for node in &mut host.nodes {
        if let Node::KV(kv) = node
            && kv.key.eq_ignore_ascii_case(key)
        {
            kv.set_value(new_value);
            return;
        }
    }
    let indent = host_indent(host).unwrap_or(DEFAULT_INDENT);
    let kv = KV::new(get_proper_key_case(key), new_value, indent);
    insert_kv_node_after_last_kv(host, kv);
}

pub fn get_proper_key_case(key: &str) -> &str {
    match key.to_lowercase().as_str() {
        "hostname" => "HostName",
        "user" => "User",
        "port" => "Port",
        "identityfile" => "IdentityFile",
        "proxycommand" => "ProxyCommand",
        "proxyjump" => "ProxyJump",
        "remotecommand" => "RemoteCommand",
        "requesttty" => "RequestTTY",
        "sessiontype" => "SessionType",
        "connecttimeout" => "ConnectTimeout",
        "connectionattempts" => "ConnectionAttempts",
        "bindaddress" => "BindAddress",
        "bindinterface" => "BindInterface",
        "addressfamily" => "AddressFamily",
        "exitonforwardfailure" => "ExitOnForwardFailure",
        "ipqos" => "IPQoS",
        "canonicalizehostname" => "CanonicalizeHostname",
        "canonicaldomains" => "CanonicalDomains",
        "canonicalizefallbacklocal" => "CanonicalizeFallbackLocal",
        "canonicalizemaxdots" => "CanonicalizeMaxDots",
        "canonicalizepermittedcnames" => "CanonicalizePermittedCNAMEs",
        "localforward" => "LocalForward",
        "remoteforward" => "RemoteForward",
        "dynamicforward" => "DynamicForward",
        "clearallforwardings" => "ClearAllForwardings",
        "gatewayports" => "GatewayPorts",
        "pubkeyauthentication" => "PubkeyAuthentication",
        "passwordauthentication" => "PasswordAuthentication",
        "preferredauthentications" => "PreferredAuthentications",
        "pubkeyacceptedalgorithms" | "pubkeyacceptedkeytypes" => "PubkeyAcceptedAlgorithms",
        "hostbasedacceptedalgorithms" | "hostbasedkeytypes" | "hostbasedacceptedkeytypes" => {
            "HostbasedAcceptedAlgorithms"
        }
        "identitiesonly" => "IdentitiesOnly",
        "addkeystoagent" => "AddKeysToAgent",
        "identityagent" => "IdentityAgent",
        "kbdinteractiveauthentication" | "challengeresponseauthentication" => {
            "KbdInteractiveAuthentication"
        }
        "numberofpasswordprompts" => "NumberOfPasswordPrompts",
        "forwardagent" => "ForwardAgent",
        "forwardx11" => "ForwardX11",
        "forwardx11trusted" => "ForwardX11Trusted",
        "controlmaster" => "ControlMaster",
        "controlpath" => "ControlPath",
        "controlpersist" => "ControlPersist",
        "serveraliveinterval" => "ServerAliveInterval",
        "serveralivecountmax" => "ServerAliveCountMax",
        "compression" => "Compression",
        "tcpkeepalive" => "TCPKeepAlive",
        "stricthostkeychecking" => "StrictHostKeyChecking",
        "checkhostip" => "CheckHostIP",
        "fingerprinthash" => "FingerprintHash",
        "verifyhostkeydns" => "VerifyHostKeyDNS",
        "updatehostkeys" => "UpdateHostKeys",
        "hashknownhosts" => "HashKnownHosts",
        "visualhostkey" => "VisualHostKey",
        "userknownhostsfile" => "UserKnownHostsFile",
        "hostkeyalgorithms" => "HostKeyAlgorithms",
        "macs" => "MACs",
        "ciphers" => "Ciphers",
        "kexalgorithms" => "KexAlgorithms",
        "localcommand" => "LocalCommand",
        "permitlocalcommand" => "PermitLocalCommand",
        "escapechar" => "EscapeChar",
        "sendenv" => "SendEnv",
        "setenv" => "SetEnv",
        "loglevel" => "LogLevel",
        "batchmode" => "BatchMode",
        _ => key,
    }
}

pub fn convert_cli_forward_to_config_format(forward: &str) -> String {
    let bytes = forward.as_bytes();
    let mut last_port_start: Option<usize> = None;
    for i in (0..bytes.len()).rev() {
        if bytes[i] == b':' && i + 1 < bytes.len() {
            let tail = &bytes[i + 1..];
            if !tail.is_empty() && tail.iter().all(|b| b.is_ascii_digit()) {
                last_port_start = Some(i);
                break;
            }
        }
    }
    let Some(last_port_start) = last_port_start else {
        return forward.to_string();
    };

    let mut in_brackets: i32 = 0;
    for i in (0..last_port_start).rev() {
        match bytes[i] {
            b']' => in_brackets += 1,
            b'[' => in_brackets -= 1,
            b':' if in_brackets == 0 => {
                let next_char = bytes.get(i + 1).copied().unwrap_or(b' ');
                if next_char != b':' {
                    let local_part = &forward[..i];
                    let remote_part = &forward[i + 1..];
                    return format!("{local_part} {remote_part}");
                }
            }
            _ => {}
        }
    }
    forward.to_string()
}

pub fn remove_host_by_alias(hosts: &mut Vec<Host>, alias: &str) -> bool {
    if let Some(pos) = hosts.iter().position(|h| host_contains_pattern(h, alias)) {
        hosts.remove(pos);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{filter_servers, matches_query, subsequence};
    use crate::domain::Server;

    fn srv(alias: &str, host: &str, tags: &[&str]) -> Server {
        Server {
            alias: alias.into(),
            aliases: vec![alias.into()],
            host: host.into(),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn tag_prefix_matches_tags_only() {
        let prod = srv("api", "10.0.0.1", &["Prod", "api"]);
        let named = srv("prod-box", "prod.example.com", &["dev"]);
        assert!(matches_query(&prod, "tag:prod"));
        assert!(!matches_query(&named, "tag:prod"));
        assert!(
            matches_query(&named, "prod"),
            "plain text still matches alias/host"
        );
        assert!(
            matches_query(&prod, "tag: api"),
            "spaces after tag: are ignored"
        );
        assert!(!matches_query(&prod, "tag:db"));
    }

    #[test]
    fn every_term_must_match_and_aliases_match_fuzzily() {
        let api = srv("prod-api-01", "10.0.0.1", &["prod"]);
        let db = srv("stg-db-01", "10.0.0.2", &["staging"]);
        let both = [api.clone(), db.clone()];
        let found = |q: &str| -> Vec<String> {
            filter_servers(&both, q)
                .into_iter()
                .map(|s| s.alias)
                .collect()
        };
        assert_eq!(
            found("pa1"),
            ["prod-api-01"],
            "letters in order, no substring hit"
        );
        assert_eq!(
            found("db"),
            ["stg-db-01"],
            "a substring hit turns fuzzy off"
        );
        assert!(found("zz").is_empty());
        assert!(matches_query(&api, "tag:prod api"));
        assert!(!matches_query(&db, "tag:prod api"));
        assert!(!matches_query(&api, "api 10.0.0.2"));
        assert!(!matches_query(&api, "   "));
        assert!(
            !matches_query(&api, "tag: staging"),
            "tag: x stays one term"
        );
        assert_eq!(subsequence("prod-api-01", "pa1"), Some(vec![0, 5, 10]));
        assert_eq!(subsequence("web", "wx"), None);
    }
}
