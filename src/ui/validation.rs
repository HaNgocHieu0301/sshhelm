use std::collections::{HashMap, HashSet};
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use regex::Regex;

pub type ValidateFn = fn(&str) -> Result<(), String>;

#[derive(Clone)]
pub struct FieldValidator {
    pub required: bool,
    pub pattern: Option<Regex>,
    pub validate: Option<ValidateFn>,
    pub message: &'static str,
}

#[derive(Debug, Default)]
pub struct ValidationState {
    errors: RwLock<HashMap<String, String>>,
}

impl ValidationState {
    pub fn new() -> Self {
        Self {
            errors: RwLock::new(HashMap::new()),
        }
    }

    pub fn set_error(&self, field: &str, err_msg: &str) {
        let mut map = self.errors.write().expect("validation lock poisoned");
        if err_msg.is_empty() {
            map.remove(field);
        } else {
            map.insert(field.to_string(), err_msg.to_string());
        }
    }

    pub fn get_error(&self, field: &str) -> String {
        let map = self.errors.read().expect("validation lock poisoned");
        map.get(field).cloned().unwrap_or_default()
    }

    pub fn has_errors(&self) -> bool {
        let map = self.errors.read().expect("validation lock poisoned");
        !map.is_empty()
    }

    pub fn get_error_count(&self) -> usize {
        let map = self.errors.read().expect("validation lock poisoned");
        map.len()
    }

    pub fn get_all_errors(&self) -> Vec<String> {
        let map = self.errors.read().expect("validation lock poisoned");
        let field_order = [
            "Alias",
            "Host",
            "Port",
            "User",
            "Keys",
            "Tags",
            "ConnectTimeout",
            "ConnectionAttempts",
            "ServerAliveInterval",
            "ServerAliveCountMax",
            "IPQoS",
            "BindAddress",
            "LocalForward",
            "RemoteForward",
            "DynamicForward",
            "NumberOfPasswordPrompts",
            "CanonicalizeMaxDots",
            "EscapeChar",
        ];
        let order_set: HashSet<&str> = field_order.iter().copied().collect();
        let mut errors = Vec::with_capacity(map.len());
        for field in field_order {
            if let Some(err) = map.get(field) {
                errors.push(format!("{field}: {err}"));
            }
        }
        for (field, err) in map.iter() {
            if !order_set.contains(field.as_str()) {
                errors.push(format!("{field}: {err}"));
            }
        }
        errors
    }

    pub fn clear(&self) {
        let mut map = self.errors.write().expect("validation lock poisoned");
        map.clear();
    }
}

const INVALID_HOST_CHARS: &str = "@#$%^&*()=+[]{}|\\;:'\"<>,?/";
const INVALID_ADDRESS_CHARS: &str = "@#$%^&()=+{}|\\;:'\"<>,?/";

pub fn get_field_validators() -> HashMap<&'static str, FieldValidator> {
    let mut v = HashMap::new();
    v.insert(
        "Alias",
        FieldValidator {
            required: true,
            pattern: Some(Regex::new(r"^[a-zA-Z0-9._-]+$").expect("regex")),
            validate: None,
            message: "Alias is required and can only contain letters, numbers, dots, hyphens, and underscores",
        },
    );
    v.insert(
        "Host",
        FieldValidator {
            required: true,
            pattern: None,
            validate: Some(validate_host),
            message: "Host is required and must be a valid hostname or IP address",
        },
    );
    v.insert(
        "Port",
        FieldValidator {
            required: false,
            pattern: Some(Regex::new(r"^([1-9]\d{0,4})$").expect("regex")),
            validate: Some(validate_port),
            message: "Port must be between 1 and 65535",
        },
    );
    v.insert(
        "User",
        FieldValidator {
            required: false,
            pattern: Some(Regex::new(r"^[a-zA-Z][a-zA-Z0-9._-]*$").expect("regex")),
            validate: None,
            message: "User must start with a letter and contain only letters, numbers, dots, hyphens, and underscores",
        },
    );
    v.insert(
        "Keys",
        FieldValidator {
            required: false,
            pattern: None,
            validate: Some(validate_key_paths),
            message: "Key file not found or not accessible",
        },
    );
    v.insert(
        "ConnectTimeout",
        FieldValidator {
            required: false,
            pattern: None,
            validate: Some(validate_connect_timeout),
            message: "ConnectTimeout must be a positive number or 'none'",
        },
    );
    v.insert(
        "ConnectionAttempts",
        FieldValidator {
            required: false,
            pattern: Some(Regex::new(r"^[1-9]\d*$").expect("regex")),
            validate: None,
            message: "ConnectionAttempts must be a positive number",
        },
    );
    v.insert(
        "ServerAliveInterval",
        FieldValidator {
            required: false,
            pattern: Some(Regex::new(r"^\d+$").expect("regex")),
            validate: Some(validate_non_negative_number),
            message: "ServerAliveInterval must be a non-negative number",
        },
    );
    v.insert(
        "ServerAliveCountMax",
        FieldValidator {
            required: false,
            pattern: Some(Regex::new(r"^\d+$").expect("regex")),
            validate: Some(validate_non_negative_number),
            message: "ServerAliveCountMax must be a non-negative number",
        },
    );
    v.insert(
        "IPQoS",
        FieldValidator {
            required: false,
            pattern: None,
            validate: Some(validate_ip_qos),
            message: "IPQoS must be valid QoS values (e.g., 'af21 cs1', 'lowdelay', 'ef')",
        },
    );
    v.insert(
        "BindAddress",
        FieldValidator {
            required: false,
            pattern: None,
            validate: Some(validate_bind_address),
            message: "BindAddress must be a valid IP address, hostname, or '*'",
        },
    );
    v.insert(
        "LocalForward",
        FieldValidator {
            required: false,
            pattern: None,
            validate: Some(validate_port_forward),
            message: "LocalForward must be in format '[bind_address:]port:host:hostport'",
        },
    );
    v.insert(
        "RemoteForward",
        FieldValidator {
            required: false,
            pattern: None,
            validate: Some(validate_port_forward),
            message: "RemoteForward must be in format '[bind_address:]port:host:hostport'",
        },
    );
    v.insert(
        "DynamicForward",
        FieldValidator {
            required: false,
            pattern: None,
            validate: Some(validate_dynamic_forward),
            message: "DynamicForward must be in format '[bind_address:]port'",
        },
    );
    v.insert(
        "NumberOfPasswordPrompts",
        FieldValidator {
            required: false,
            pattern: Some(Regex::new(r"^\d+$").expect("regex")),
            validate: Some(validate_password_prompts),
            message: "NumberOfPasswordPrompts must be between 0 and 10",
        },
    );
    v.insert(
        "CanonicalizeMaxDots",
        FieldValidator {
            required: false,
            pattern: Some(Regex::new(r"^\d+$").expect("regex")),
            validate: Some(validate_non_negative_number),
            message: "CanonicalizeMaxDots must be a non-negative number",
        },
    );
    v.insert(
        "EscapeChar",
        FieldValidator {
            required: false,
            pattern: None,
            validate: Some(validate_escape_char),
            message: "EscapeChar must be a single character, 'none', or ^X format (e.g., ^A)",
        },
    );
    v.insert(
        "UserKnownHostsFile",
        FieldValidator {
            required: false,
            pattern: None,
            validate: Some(validate_known_hosts_files),
            message: "Known hosts file not found or not accessible",
        },
    );
    v
}

pub fn validate_port(value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Ok(());
    }
    let port: i32 = value
        .parse()
        .map_err(|_| "invalid port number".to_string())?;
    if !(1..=65535).contains(&port) {
        return Err("port must be between 1 and 65535".to_string());
    }
    Ok(())
}

pub fn validate_connect_timeout(value: &str) -> Result<(), String> {
    if value.is_empty() || value == "none" {
        return Ok(());
    }
    let timeout: i32 = value
        .parse()
        .map_err(|_| "invalid timeout value".to_string())?;
    if timeout <= 0 {
        return Err("timeout must be positive or 'none'".to_string());
    }
    Ok(())
}

pub fn validate_non_negative_number(value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Ok(());
    }
    let num: i32 = value.parse().map_err(|_| "invalid number".to_string())?;
    if num < 0 {
        return Err("must be non-negative".to_string());
    }
    Ok(())
}

pub fn validate_password_prompts(value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Ok(());
    }
    let num: i32 = value.parse().map_err(|_| "invalid number".to_string())?;
    if !(0..=10).contains(&num) {
        return Err("must be between 0 and 10".to_string());
    }
    Ok(())
}

pub fn validate_escape_char(value: &str) -> Result<(), String> {
    if value.is_empty() || value == "none" || value == "~" {
        return Ok(());
    }
    let bytes = value.as_bytes();
    if bytes.len() == 2 && bytes[0] == b'^' && bytes[1].is_ascii_alphabetic() {
        return Ok(());
    }
    if bytes.len() == 1 && (32..=126).contains(&bytes[0]) {
        return Ok(());
    }
    Err("invalid escape character format".to_string())
}

pub fn validate_ip_qos(value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Ok(());
    }
    let valid_values: HashSet<&str> = [
        "af11",
        "af12",
        "af13",
        "af21",
        "af22",
        "af23",
        "af31",
        "af32",
        "af33",
        "af41",
        "af42",
        "af43",
        "cs0",
        "cs1",
        "cs2",
        "cs3",
        "cs4",
        "cs5",
        "cs6",
        "cs7",
        "ef",
        "le",
        "lowdelay",
        "throughput",
        "reliability",
        "none",
    ]
    .into_iter()
    .collect();
    let parts: Vec<&str> = value.split_whitespace().collect();
    if parts.len() > 2 {
        return Err("IPQoS accepts at most 2 values".to_string());
    }
    for part in parts {
        if !valid_values.contains(part.to_lowercase().as_str()) {
            return Err(format!("invalid IPQoS value: {part}"));
        }
    }
    Ok(())
}

fn validate_file_path(path: &str) -> (bool, bool, bool) {
    let home_dir = std::env::var("HOME").unwrap_or_default();
    let expanded = if let Some(rest) = path.strip_prefix("~/")
        && !home_dir.is_empty()
    {
        Path::new(&home_dir).join(rest)
    } else if path.starts_with('~') && !home_dir.is_empty() {
        PathBuf::from(&home_dir)
    } else {
        PathBuf::from(path)
    };

    match fs::metadata(&expanded) {
        Ok(meta) => {
            if meta.is_dir() {
                return (true, true, true);
            }
            // Metadata only: a key file is never opened or read (it may be a private key).
            (true, true, false)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (false, false, false),
        Err(_) => (true, false, false),
    }
}

fn validate_file_paths(files: &str, separator: char) -> Result<(), String> {
    if files.is_empty() {
        return Ok(());
    }
    if files.contains(['\n', '\r', '\t']) {
        return Err("file path contains invalid characters".to_string());
    }
    let paths: Vec<&str> = if separator == ' ' {
        files.split_whitespace().collect()
    } else {
        files.split(separator).collect()
    };

    let mut invalid_paths = Vec::new();
    let mut inaccessible_paths = Vec::new();
    for raw in paths {
        let p = raw.trim();
        if p.is_empty() {
            continue;
        }
        let (exists, accessible, is_dir) = validate_file_path(p);
        if !exists {
            invalid_paths.push(p.to_string());
        } else if is_dir {
            invalid_paths.push(format!("{p} (is a directory)"));
        } else if !accessible {
            inaccessible_paths.push(p.to_string());
        }
    }

    let mut errors = Vec::new();
    if !invalid_paths.is_empty() {
        errors.push(format!("file(s) not found: {}", invalid_paths.join(", ")));
    }
    if !inaccessible_paths.is_empty() {
        errors.push(format!(
            "file(s) not accessible: {}",
            inaccessible_paths.join(", ")
        ));
    }
    if !errors.is_empty() {
        Err(errors.join("; "))
    } else {
        Ok(())
    }
}

pub fn validate_key_paths(keys: &str) -> Result<(), String> {
    validate_file_paths(keys, ',')
}

pub fn validate_known_hosts_files(files: &str) -> Result<(), String> {
    validate_file_paths(files, ' ')
}

pub fn validate_host(host: &str) -> Result<(), String> {
    if host.is_empty() {
        return Err("host is required".to_string());
    }
    if host.contains(' ') {
        return Err("host cannot contain spaces".to_string());
    }
    if host.parse::<IpAddr>().is_ok() {
        return Ok(());
    }
    if host.len() > 253 {
        return Err("hostname too long".to_string());
    }
    if host.chars().any(|c| INVALID_HOST_CHARS.contains(c)) {
        return Err("host contains invalid characters".to_string());
    }
    if host.starts_with('.') || host.ends_with('.') {
        return Err("hostname cannot start or end with a dot".to_string());
    }
    if host.contains("..") {
        return Err("hostname cannot contain consecutive dots".to_string());
    }
    for label in host.split('.') {
        if label.is_empty() {
            return Err("hostname has empty label".to_string());
        }
        if label.len() > 63 {
            return Err("hostname label too long".to_string());
        }
        if label.starts_with('-') || label.ends_with('-') {
            return Err("hostname label cannot start or end with hyphen".to_string());
        }
    }
    Ok(())
}

pub fn validate_port_forward(forward: &str) -> Result<(), String> {
    if forward.is_empty() {
        return Ok(());
    }
    for raw in forward.split(',') {
        let fwd = raw.trim();
        if fwd.is_empty() {
            continue;
        }
        let parts: Vec<&str> = fwd.split(':').collect();
        if parts.len() < 3 || parts.len() > 4 {
            return Err("invalid format, expected [bind_address:]port:host:hostport".to_string());
        }
        let (port_idx, host_port_idx) = if parts.len() == 3 {
            (0, 2)
        } else {
            if !parts[0].is_empty() && parts[0] != "*" {
                validate_bind_address(parts[0])
                    .map_err(|e| format!("invalid bind address: {e}"))?;
            }
            (1, 3)
        };
        let port: i32 = parts[port_idx]
            .parse()
            .map_err(|_| format!("invalid port number: {}", parts[port_idx]))?;
        if !(1..=65535).contains(&port) {
            return Err(format!("invalid port number: {}", parts[port_idx]));
        }
        let host_port: i32 = parts[host_port_idx]
            .parse()
            .map_err(|_| format!("invalid host port number: {}", parts[host_port_idx]))?;
        if !(1..=65535).contains(&host_port) {
            return Err(format!(
                "invalid host port number: {}",
                parts[host_port_idx]
            ));
        }
    }
    Ok(())
}

pub fn validate_dynamic_forward(forward: &str) -> Result<(), String> {
    if forward.is_empty() {
        return Ok(());
    }
    for raw in forward.split(',') {
        let fwd = raw.trim();
        if fwd.is_empty() {
            continue;
        }
        let parts: Vec<&str> = fwd.split(':').collect();
        if parts.len() > 2 {
            return Err("invalid format, expected [bind_address:]port".to_string());
        }
        let port_str = if parts.len() == 1 {
            parts[0]
        } else {
            if !parts[0].is_empty() && parts[0] != "*" {
                validate_bind_address(parts[0])
                    .map_err(|e| format!("invalid bind address: {e}"))?;
            }
            parts[1]
        };
        let port: i32 = port_str
            .parse()
            .map_err(|_| format!("invalid port number: {port_str}"))?;
        if !(1..=65535).contains(&port) {
            return Err(format!("invalid port number: {port_str}"));
        }
    }
    Ok(())
}

pub fn validate_bind_address(address: &str) -> Result<(), String> {
    if address.is_empty() || address == "*" {
        return Ok(());
    }
    if address.contains(' ') {
        return Err("address cannot contain spaces".to_string());
    }
    if address.parse::<IpAddr>().is_ok() {
        return Ok(());
    }
    if address.chars().any(|c| INVALID_ADDRESS_CHARS.contains(c)) {
        return Err("address contains invalid characters".to_string());
    }
    if address.starts_with('.') || address.ends_with('.') {
        return Err("address cannot start or end with a dot".to_string());
    }
    if address.starts_with('-') || address.ends_with('-') {
        return Err("address cannot start or end with hyphen".to_string());
    }
    if address.contains("..") {
        return Err("address cannot contain consecutive dots".to_string());
    }
    if address.contains('.') && address.chars().all(|c| c == '.' || c.is_ascii_digit()) {
        let segments: Vec<&str> = address.split('.').collect();
        if segments.len() == 4 {
            for seg in segments {
                if seg.is_empty() {
                    return Err("invalid IP address format".to_string());
                }
                let num: i32 = seg
                    .parse()
                    .map_err(|_| "invalid IP address format".to_string())?;
                if !(0..=255).contains(&num) {
                    return Err("invalid IP address format".to_string());
                }
            }
            return Ok(());
        }
        return Err("invalid address format".to_string());
    }
    if address.contains('.') {
        for label in address.split('.') {
            if label.starts_with('-') || label.ends_with('-') {
                return Err("address label cannot start or end with hyphen".to_string());
            }
        }
    }
    Ok(())
}

pub fn strip_color_tags(s: &str) -> String {
    let re = Regex::new(r"\[[^\]]*\]").expect("valid regex");
    re.replace_all(s, "").into_owned()
}
