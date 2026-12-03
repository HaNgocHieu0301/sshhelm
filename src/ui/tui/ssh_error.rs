//! What to show after an interactive ssh ends.
//!
//! Exit code 255 is ssh's own failure (cannot connect, auth refused, host key
//! changed…): a red popup with its last stderr lines. Any other non-zero code
//! is the last remote command failing, which is a normal session: one status
//! line only. Code 0 shows nothing.

use crate::ports::SshExit;

/// Data of the "Can't connect" popup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshErrorInfo {
    pub alias: String,
    pub code: i32,
    /// stderr lines, identical ones merged, with how many times each appeared.
    pub lines: Vec<(String, usize)>,
    /// Extra ssh arguments (port forward + ssh), so `r` retries the same thing.
    pub args: Option<Vec<String>>,
}

impl SshErrorInfo {
    /// `line ×3` for a merged line.
    pub fn display_lines(&self) -> Vec<String> {
        self.lines
            .iter()
            .map(|(l, n)| {
                if *n > 1 {
                    format!("{l} ×{n}")
                } else {
                    l.clone()
                }
            })
            .collect()
    }

    /// Text put on the clipboard by `c`.
    pub fn clipboard_text(&self) -> String {
        let mut out = format!("Can't connect to {} (ssh exit {})", self.alias, self.code);
        for l in self.display_lines() {
            out.push('\n');
            out.push_str(&l);
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SshVerdict {
    /// Exit 0: nothing to show.
    Ok,
    /// Exit 255: popup.
    ConnectError(SshErrorInfo),
    /// Other non-zero exit or killed by a signal: one status line.
    Status(String),
}

/// Ssh's own "could not connect" exit code.
pub const SSH_FAILED: i32 = 255;

pub fn classify(alias: &str, args: Option<Vec<String>>, exit: &SshExit) -> SshVerdict {
    match exit.code {
        Some(0) => SshVerdict::Ok,
        Some(SSH_FAILED) => SshVerdict::ConnectError(SshErrorInfo {
            alias: alias.to_string(),
            code: SSH_FAILED,
            lines: collapse(&exit.stderr_tail),
            args,
        }),
        Some(code) => {
            SshVerdict::Status(format!("ssh {alias}: session ended with exit code {code}"))
        }
        None => SshVerdict::Status(format!("ssh {alias}: ended by a signal")),
    }
}

/// Merges identical lines (first appearance order) and counts them.
pub fn collapse(lines: &[String]) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for l in lines {
        match out.iter_mut().find(|(seen, _)| seen == l) {
            Some((_, n)) => *n += 1,
            None => out.push((l.clone(), 1)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exit(code: Option<i32>, lines: &[&str]) -> SshExit {
        SshExit {
            code,
            stderr_tail: lines.iter().map(|s| s.to_string()).collect(),
        }
    }

    const UNREACHABLE: &str = "ssh: connect to host 192.168.1.200 port 22: Network is unreachable";

    #[test]
    fn exit_codes_are_classified() {
        assert_eq!(classify("lab", None, &exit(Some(0), &[])), SshVerdict::Ok);
        let SshVerdict::ConnectError(info) = classify(
            "lab",
            None,
            &exit(Some(255), &[UNREACHABLE, UNREACHABLE, UNREACHABLE]),
        ) else {
            panic!("255 must open the popup");
        };
        assert_eq!(info.alias, "lab");
        assert_eq!(info.display_lines(), vec![format!("{UNREACHABLE} ×3")]);
        assert_eq!(
            classify("lab", None, &exit(Some(1), &["oops"])),
            SshVerdict::Status("ssh lab: session ended with exit code 1".into())
        );
        assert!(matches!(
            classify("lab", None, &exit(None, &[])),
            SshVerdict::Status(_)
        ));
    }

    #[test]
    fn collapse_keeps_order_and_counts() {
        let lines: Vec<String> = ["a", "b", "a", "c", "a"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(
            collapse(&lines),
            vec![("a".into(), 3), ("b".into(), 1), ("c".into(), 1)]
        );
    }
}
