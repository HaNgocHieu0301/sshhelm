//! Candidate `IdentityFile` paths for the add / edit form.
//!
//! Lists regular files in `~/.ssh` that look like private keys, by name and
//! metadata only. Never opens or reads any key file (private or public).
//! A file that has only a `.pub` and no private key is not listed:
//! `IdentityFile` always points at the private key.

use std::path::{Path, PathBuf};

/// One private-key file that can be offered as `IdentityFile`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyCandidate {
    /// Path shown and written (`~/` when it sits under `home`).
    pub path: String,
    /// A sibling `<name>.pub` exists (metadata only).
    pub has_pub: bool,
}

impl KeyCandidate {
    pub fn new(path: impl Into<String>, has_pub: bool) -> Self {
        Self {
            path: path.into(),
            has_pub,
        }
    }
}

/// Names that are not private keys (ssh config, host-key db, public keys, backups).
fn skipped_name(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.starts_with("config")
        || l.contains("known_hosts")
        || l.starts_with("authorized_keys")
        || l.ends_with(".pub")
        || l.ends_with(".backup")
}

/// Expands `~/` to `home`. Other paths are kept as typed.
pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

pub fn expand_key_path(path: &str, home: Option<&Path>) -> PathBuf {
    let p = path.trim();
    match (p.strip_prefix("~/"), home) {
        (Some(rest), Some(h)) => h.join(rest),
        (None, Some(h)) if p == "~" => h.to_path_buf(),
        _ => PathBuf::from(p),
    }
}

/// True when `path` names an existing regular file (stat only, never opened).
pub fn key_path_is_file(path: &str, home: Option<&Path>) -> bool {
    std::fs::metadata(expand_key_path(path, home))
        .map(|m| m.is_file())
        .unwrap_or(false)
}

/// A typed Key token as the `IdentityFile` that would be written, if it exists.
/// A name with no `/` and not starting with `~` is `~/.ssh/<name>` when that file exists.
pub fn resolve_identity_token(
    token: &str,
    listed: &[KeyCandidate],
    home: Option<&Path>,
) -> Option<String> {
    let t = token.trim();
    if t.is_empty() {
        return None;
    }
    if listed.iter().any(|k| k.path == t) {
        return Some(t.to_string());
    }
    if key_path_is_file(t, home) {
        return Some(t.to_string());
    }
    if !t.contains('/') && !t.starts_with('~') {
        let p = format!("~/.ssh/{t}");
        if key_path_is_file(&p, home) {
            return Some(p);
        }
    }
    None
}

/// Private-key files in `ssh_dir`. Entries with a `.pub` come first, then by name.
pub fn identity_file_candidates(ssh_dir: &Path, conf_home: Option<&Path>) -> Vec<KeyCandidate> {
    let Ok(entries) = std::fs::read_dir(ssh_dir) else {
        return Vec::new();
    };
    let mut out: Vec<KeyCandidate> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            if skipped_name(&name) {
                return None;
            }
            let path = ssh_dir.join(&name);
            let meta = std::fs::metadata(&path).ok()?;
            if !meta.is_file() {
                return None;
            }
            let has_pub = std::fs::metadata(ssh_dir.join(format!("{name}.pub")))
                .map(|m| m.is_file())
                .unwrap_or(false);
            let shown = match conf_home.and_then(|h| path.strip_prefix(h).ok()) {
                Some(rel) => format!("~/{}", rel.display()),
                None => path.display().to_string(),
            };
            Some(KeyCandidate::new(shown, has_pub))
        })
        .collect();
    out.sort_by(|a, b| b.has_pub.cmp(&a.has_pub).then_with(|| a.path.cmp(&b.path)));
    out
}

pub fn pub_path_for(private: &Path) -> PathBuf {
    PathBuf::from(format!("{}.pub", private.display()))
}

/// Supported SSH key algorithms for in-process key generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyType {
    #[default]
    Ed25519,
    Rsa4096,
    EcdsaP256,
}

impl KeyType {
    pub const ALL: [KeyType; 3] = [KeyType::Ed25519, KeyType::Rsa4096, KeyType::EcdsaP256];

    pub fn label(self) -> &'static str {
        match self {
            KeyType::Ed25519 => "ed25519",
            KeyType::Rsa4096 => "rsa 4096",
            KeyType::EcdsaP256 => "ecdsa p256",
        }
    }

    pub fn suffix(self) -> &'static str {
        match self {
            KeyType::Ed25519 => "ed25519",
            KeyType::Rsa4096 => "rsa",
            KeyType::EcdsaP256 => "ecdsa",
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn prev(self) -> Self {
        let idx = Self::ALL.iter().position(|&t| t == self).unwrap_or(0);
        Self::ALL[(idx + Self::ALL.len() - 1) % Self::ALL.len()]
    }
}

/// Creates a key pair of `key_type` in process, in the OpenSSH format `ssh-keygen` writes.
/// An empty `passphrase` leaves the private key unencrypted. The passphrase and the
/// private key never leave this process and are never logged or returned.
/// Refuses to touch existing files unless `overwrite`, which must be true only after
/// the user confirmed with `y`; existing files are then unlinked, never read.
pub fn generate_key(
    path: &Path,
    key_type: KeyType,
    comment: &str,
    passphrase: &str,
    overwrite: bool,
) -> Result<(), String> {
    use ssh_key::rand_core::OsRng;
    use ssh_key::{Algorithm, EcdsaCurve, LineEnding, PrivateKey};

    let pub_path = pub_path_for(path);
    if path.exists() || pub_path.exists() {
        if !overwrite {
            return Err("already exists".to_string());
        }
        for p in [path, pub_path.as_path()] {
            if p.exists() {
                std::fs::remove_file(p)
                    .map_err(|e| format!("cannot replace {}: {e}", p.display()))?;
            }
        }
    }
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
        && !parent.is_dir()
    {
        if parent.file_name() == Some(std::ffi::OsStr::new(".ssh"))
            && parent.parent().is_some_and(Path::is_dir)
        {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new()
                .mode(0o700)
                .create(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        } else {
            return Err(format!("{} does not exist", parent.display()));
        }
    }
    let algorithm = match key_type {
        KeyType::Ed25519 => Algorithm::Ed25519,
        KeyType::Rsa4096 => Algorithm::Rsa { hash: None },
        KeyType::EcdsaP256 => Algorithm::Ecdsa {
            curve: EcdsaCurve::NistP256,
        },
    };
    let mut key = PrivateKey::random(&mut OsRng, algorithm)
        .map_err(|e| format!("cannot generate key: {e}"))?;
    key.set_comment(comment);
    let public = key
        .public_key()
        .to_openssh()
        .map_err(|e| format!("cannot encode public key: {e}"))?;
    if !passphrase.is_empty() {
        key = key
            .encrypt(&mut OsRng, passphrase)
            .map_err(|e| format!("cannot encrypt key: {e}"))?;
    }
    let private = key
        .to_openssh(LineEnding::LF)
        .map_err(|e| format!("cannot encode private key: {e}"))?;
    write_new_file(path, private.as_bytes(), 0o600)?;
    if let Err(e) = write_new_file(&pub_path, format!("{public}\n").as_bytes(), 0o644) {
        let _ = std::fs::remove_file(path);
        return Err(e);
    }
    Ok(())
}

pub fn generate_ed25519_key(
    path: &Path,
    comment: &str,
    passphrase: &str,
    overwrite: bool,
) -> Result<(), String> {
    generate_key(path, KeyType::Ed25519, comment, passphrase, overwrite)
}

/// Creates `path` (failing if it exists) with `mode` set at creation, then writes `bytes`.
fn write_new_file(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)
        .map_err(|e| format!("cannot create {}: {e}", path.display()))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Type, size and fingerprint of a public key, from `ssh-keygen -l`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyFingerprint {
    /// `ED25519`, `RSA`, `ECDSA`, … as printed by `ssh-keygen`.
    pub kind: String,
    pub bits: u32,
    /// `SHA256:…`.
    pub hash: String,
    pub comment: String,
}

/// Parses one `ssh-keygen -l` line: `256 SHA256:abc… me@host (ED25519)`.
pub fn parse_fingerprint(line: &str) -> Option<KeyFingerprint> {
    let line = line.trim();
    let (bits, rest) = line.split_once(' ')?;
    let bits = bits.parse().ok()?;
    let rest = rest.trim();
    let (hash, rest) = rest.split_once(' ').unwrap_or((rest, ""));
    if hash.is_empty() {
        return None;
    }
    let rest = rest.trim();
    let (comment, kind) = match (rest.rfind('('), rest.strip_suffix(')')) {
        (Some(open), Some(_)) => (
            rest[..open].trim().to_string(),
            rest[open + 1..rest.len() - 1].trim().to_string(),
        ),
        _ => (rest.to_string(), String::new()),
    };
    Some(KeyFingerprint {
        kind,
        bits,
        hash: hash.to_string(),
        comment,
    })
}

impl KeyFingerprint {
    /// RSA under 2048 bit, any DSA, ECDSA under 256 bit.
    pub fn is_weak(&self) -> bool {
        match self.kind.to_ascii_uppercase().as_str() {
            "RSA" => self.bits < 2048,
            "DSA" => true,
            "ECDSA" => self.bits < 256,
            _ => false,
        }
    }
}

/// Fingerprints loaded in the agent (`ssh-add -l`). `None` when no agent is
/// reachable; empty when it holds no keys. Lists only; never adds or reads keys.
pub fn agent_fingerprints() -> Option<Vec<String>> {
    let output = std::process::Command::new("ssh-add")
        .arg("-l")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    match output.status.code() {
        Some(0) => Some(
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .filter_map(parse_fingerprint)
                .map(|f| f.hash)
                .collect(),
        ),
        // 1: the agent has no identities.
        Some(1) => Some(Vec::new()),
        _ => None,
    }
}

/// `ssh-keygen -l -f <key>.pub` for the private key at `key_path`.
/// Only the `.pub` file is passed to `ssh-keygen`; the private key is never
/// opened. `None` when there is no `.pub` or it cannot be read.
pub fn public_key_fingerprint(key_path: &str, home: Option<&Path>) -> Option<KeyFingerprint> {
    let pub_path = pub_path_for(&expand_key_path(key_path, home));
    if !std::fs::metadata(&pub_path)
        .map(|m| m.is_file())
        .unwrap_or(false)
    {
        return None;
    }
    let output = std::process::Command::new("ssh-keygen")
        .arg("-l")
        .arg("-f")
        .arg(&pub_path)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(parse_fingerprint)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(test: &str) -> (PathBuf, PathBuf) {
        let conf_home = crate::test_support::unique_temp_dir(test);
        let ssh = conf_home.join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        (conf_home, ssh)
    }

    #[test]
    fn lists_private_keys_with_or_without_pub_and_skips_non_keys() {
        let (conf_home, ssh) = setup("lists_private_keys_with_or_without_pub_and_skips_non_keys");
        for f in [
            "id_ed25519",
            "id_ed25519.pub",
            "work.pub",
            "config",
            "config.original.backup",
            "known_hosts",
            "known_hosts.old",
            "google_compute_known_hosts",
            "authorized_keys",
            "legacy_key",
            "backup_key",
            "server.pem",
            "b_key",
            "b_key.pub",
        ] {
            std::fs::write(ssh.join(f), "x").unwrap();
        }
        std::fs::create_dir(ssh.join("agent")).unwrap();
        std::fs::create_dir(ssh.join("dir")).unwrap();
        std::fs::write(ssh.join("dir.pub"), "x").unwrap();

        let got = identity_file_candidates(&ssh, Some(&conf_home));
        assert_eq!(
            got.iter()
                .map(|k| (k.path.as_str(), k.has_pub))
                .collect::<Vec<_>>(),
            vec![
                ("~/.ssh/b_key", true),
                ("~/.ssh/id_ed25519", true),
                ("~/.ssh/backup_key", false),
                ("~/.ssh/legacy_key", false),
                ("~/.ssh/server.pem", false),
            ]
        );
        assert!(identity_file_candidates(&conf_home.join("missing"), Some(&conf_home)).is_empty());
        assert!(key_path_is_file("~/.ssh/legacy_key", Some(&conf_home)));
        assert!(!key_path_is_file("le", Some(&conf_home)));
        assert!(!key_path_is_file("~/.ssh/missing", Some(&conf_home)));
        let _ = std::fs::remove_dir_all(&conf_home);
    }

    #[test]
    fn generate_ed25519_writes_key_pair_and_refuses_overwrite() {
        let (conf_home, ssh) = setup("generate_ed25519_writes_key_pair_and_refuses_overwrite");
        let path = ssh.join("new_ed25519");
        generate_ed25519_key(&path, "test@sshhelm", "", false).unwrap();
        assert!(path.is_file());
        assert!(ssh.join("new_ed25519.pub").is_file());
        let pub_text = std::fs::read_to_string(ssh.join("new_ed25519.pub")).unwrap();
        assert!(pub_text.starts_with("ssh-ed25519 "), "{pub_text}");
        assert!(pub_text.ends_with(" test@sshhelm\n"), "{pub_text}");
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        // The private file is never opened by listing.
        let listed = identity_file_candidates(&ssh, Some(&conf_home));
        assert_eq!(listed, vec![KeyCandidate::new("~/.ssh/new_ed25519", true)]);
        let err = generate_ed25519_key(&path, "x", "", false).unwrap_err();
        assert!(err.contains("already exists"), "{err}");
        generate_ed25519_key(&path, "x", "", true).unwrap();
        assert!(
            resolve_identity_token("new_ed25519", &listed, Some(&conf_home))
                == Some("~/.ssh/new_ed25519".into())
        );
        assert!(resolve_identity_token("fl", &[], Some(&conf_home)).is_none());
        let _ = std::fs::remove_dir_all(&conf_home);
    }

    #[test]
    fn generate_ed25519_with_passphrase_opens_only_with_it() {
        let (conf_home, ssh) = setup("generate_ed25519_with_passphrase_opens_only_with_it");
        let path = ssh.join("enc_ed25519");
        generate_ed25519_key(&path, "enc@sshhelm", "correct horse", false).unwrap();
        let derive_pub = |pass: &str| {
            std::process::Command::new("ssh-keygen")
                .args(["-y", "-P", pass, "-f"])
                .arg(&path)
                .stderr(std::process::Stdio::null())
                .output()
                .unwrap()
        };
        let ok = derive_pub("correct horse");
        assert!(ok.status.success());
        let pub_text = std::fs::read_to_string(ssh.join("enc_ed25519.pub")).unwrap();
        let derived = String::from_utf8(ok.stdout).unwrap();
        let key_part = |s: &str| s.split_whitespace().take(2).collect::<Vec<_>>().join(" ");
        assert_eq!(key_part(&pub_text), key_part(&derived));
        assert!(!derive_pub("wrong").status.success());
        assert!(!derive_pub("").status.success());
        let _ = std::fs::remove_dir_all(&conf_home);
    }

    #[test]
    fn parses_ssh_keygen_l_lines() {
        let f = parse_fingerprint("256 SHA256:AbC+/12 me@laptop (ED25519)\n").unwrap();
        assert_eq!(
            (f.bits, f.hash.as_str(), f.comment.as_str(), f.kind.as_str()),
            (256, "SHA256:AbC+/12", "me@laptop", "ED25519")
        );
        let f = parse_fingerprint("3072 SHA256:x two words (RSA)").unwrap();
        assert_eq!((f.comment.as_str(), f.kind.as_str()), ("two words", "RSA"));
        let f = parse_fingerprint("256 SHA256:y (ECDSA)").unwrap();
        assert_eq!((f.comment.as_str(), f.kind.as_str()), ("", "ECDSA"));
        assert!(parse_fingerprint("not a key").is_none());
        let weak = |kind: &str, bits| {
            KeyFingerprint {
                kind: kind.into(),
                bits,
                hash: String::new(),
                comment: String::new(),
            }
            .is_weak()
        };
        assert!(weak("RSA", 1024) && weak("DSA", 1024) && weak("ECDSA", 224));
        assert!(!weak("RSA", 2048) && !weak("ECDSA", 256) && !weak("ED25519", 256));
        assert!(parse_fingerprint("").is_none());
    }

    #[test]
    fn fingerprint_reads_only_the_pub_file() {
        let (conf_home, ssh) = setup("fingerprint_reads_only_the_pub_file");
        let path = ssh.join("fp_ed25519");
        generate_ed25519_key(&path, "fp@sshhelm", "", false).unwrap();
        let f = public_key_fingerprint("~/.ssh/fp_ed25519", Some(&conf_home)).unwrap();
        assert_eq!((f.kind.as_str(), f.bits), ("ED25519", 256));
        assert!(f.hash.starts_with("SHA256:"), "{f:?}");
        assert_eq!(f.comment, "fp@sshhelm");
        // No `.pub`: nothing is run, the private key is left alone.
        std::fs::remove_file(ssh.join("fp_ed25519.pub")).unwrap();
        assert!(public_key_fingerprint("~/.ssh/fp_ed25519", Some(&conf_home)).is_none());
        let _ = std::fs::remove_dir_all(&conf_home);
    }

    #[test]
    fn generate_ed25519_creates_missing_ssh_dir_with_0700() {
        let conf_home = crate::test_support::unique_temp_dir("generate_creates_ssh_dir");
        std::fs::create_dir_all(&conf_home).unwrap();
        let ssh = conf_home.join(".ssh");
        assert!(!ssh.exists());
        let path = ssh.join("auto_ed25519");
        generate_ed25519_key(&path, "auto@sshhelm", "", false).unwrap();
        assert!(path.is_file());
        use std::os::unix::fs::PermissionsExt;
        let dir_mode = std::fs::metadata(&ssh).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);
        let _ = std::fs::remove_dir_all(&conf_home);
    }

    #[test]
    fn generate_ecdsa_p256_and_rsa_4096_write_openssh_pairs() {
        let (conf_home, ssh) = setup("generate_ecdsa_and_rsa");
        let ecdsa_path = ssh.join("id_ecdsa");
        generate_key(&ecdsa_path, KeyType::EcdsaP256, "ec@sshhelm", "", false).unwrap();
        let ecdsa_pub = std::fs::read_to_string(ssh.join("id_ecdsa.pub")).unwrap();
        assert!(ecdsa_pub.starts_with("ecdsa-sha2-nistp256 "), "{ecdsa_pub}");

        let rsa_path = ssh.join("id_rsa");
        generate_key(&rsa_path, KeyType::Rsa4096, "rsa@sshhelm", "", false).unwrap();
        let rsa_pub = std::fs::read_to_string(ssh.join("id_rsa.pub")).unwrap();
        assert!(rsa_pub.starts_with("ssh-rsa "), "{rsa_pub}");
        let fp = public_key_fingerprint("~/.ssh/id_rsa", Some(&conf_home)).unwrap();
        assert_eq!((fp.kind.as_str(), fp.bits), ("RSA", 4096));
        let _ = std::fs::remove_dir_all(&conf_home);
    }
}
