//! Command palette (`:`): every main-screen action in one filtered list.
//!
//! Commands run through the same key handler as their shortcut, so read-only
//! and PROD checks apply exactly as when the key is pressed on the tree.

use super::state::AppState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmd {
    Ssh,
    Add,
    Edit,
    OpenSource,
    Delete,
    Pin,
    Tags,
    CopySsh,
    Ping,
    PingAll,
    ToggleAutoPing,
    ToggleView,
    Search,
    Keys,
    Refresh,
    Forward,
    StopForward,
    Help,
    Quit,
}

pub struct CmdInfo {
    pub cmd: Cmd,
    pub label: &'static str,
    /// Shortcut shown on the right; empty when the command has none.
    pub key: &'static str,
}

pub const COMMANDS: &[CmdInfo] = &[
    CmdInfo {
        cmd: Cmd::Ssh,
        label: "SSH to server",
        key: "⏎",
    },
    CmdInfo {
        cmd: Cmd::Add,
        label: "Add server",
        key: "a",
    },
    CmdInfo {
        cmd: Cmd::Edit,
        label: "Edit server",
        key: "e",
    },
    CmdInfo {
        cmd: Cmd::OpenSource,
        label: "Open source file in editor",
        key: "o",
    },
    CmdInfo {
        cmd: Cmd::Pin,
        label: "Pin / unpin server",
        key: "p",
    },
    CmdInfo {
        cmd: Cmd::CopySsh,
        label: "Copy ssh command",
        key: "c",
    },
    CmdInfo {
        cmd: Cmd::ToggleView,
        label: "Switch view (by tag / by file)",
        key: "v",
    },
    CmdInfo {
        cmd: Cmd::Ping,
        label: "Ping selected server",
        key: "g",
    },
    CmdInfo {
        cmd: Cmd::PingAll,
        label: "Ping all servers",
        key: "",
    },
    CmdInfo {
        cmd: Cmd::ToggleAutoPing,
        label: "Toggle background ping",
        key: "",
    },
    CmdInfo {
        cmd: Cmd::Tags,
        label: "Edit tags",
        key: "t",
    },
    CmdInfo {
        cmd: Cmd::Delete,
        label: "Delete server",
        key: "d",
    },
    CmdInfo {
        cmd: Cmd::Keys,
        label: "Keys",
        key: "K",
    },
    CmdInfo {
        cmd: Cmd::Search,
        label: "Search",
        key: "/",
    },
    CmdInfo {
        cmd: Cmd::Refresh,
        label: "Reload config",
        key: "r",
    },
    CmdInfo {
        cmd: Cmd::Forward,
        label: "Port forward",
        key: "f",
    },
    CmdInfo {
        cmd: Cmd::StopForward,
        label: "Stop port forwards",
        key: "x",
    },
    CmdInfo {
        cmd: Cmd::Help,
        label: "Help",
        key: "?",
    },
    CmdInfo {
        cmd: Cmd::Quit,
        label: "Quit",
        key: "q",
    },
];

/// Why a command cannot run now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Disabled {
    NoHost,
    ReadOnly,
}

impl Disabled {
    pub fn label(&self) -> &'static str {
        match self {
            Disabled::NoHost => "no host selected",
            Disabled::ReadOnly => "read-only",
        }
    }
}

fn needs_host(cmd: Cmd) -> bool {
    matches!(
        cmd,
        Cmd::Ssh
            | Cmd::Edit
            | Cmd::OpenSource
            | Cmd::Delete
            | Cmd::Pin
            | Cmd::Tags
            | Cmd::CopySsh
            | Cmd::Ping
            | Cmd::Forward
            | Cmd::StopForward
    )
}

pub fn disabled(app: &AppState, cmd: Cmd) -> Option<Disabled> {
    if !needs_host(cmd) {
        return None;
    }
    let srv = app.selected_server()?;
    if matches!(cmd, Cmd::Edit | Cmd::Delete) && srv.source.read_only {
        return Some(Disabled::ReadOnly);
    }
    None
}

/// `disabled`, with "no host" when nothing is selected.
pub fn state(app: &AppState, cmd: Cmd) -> Option<Disabled> {
    if needs_host(cmd) && app.selected_server().is_none() {
        return Some(Disabled::NoHost);
    }
    disabled(app, cmd)
}

/// Every query character appears in `label`, in order (case-insensitive);
/// or the query is exactly the shortcut.
pub fn matches(query: &str, info: &CmdInfo) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() || (!info.key.is_empty() && q == info.key) {
        return true;
    }
    let mut chars = info
        .label
        .to_lowercase()
        .chars()
        .collect::<Vec<_>>()
        .into_iter();
    q.chars()
        .filter(|c| !c.is_whitespace())
        .all(|qc| chars.any(|lc| lc == qc))
}

#[derive(Debug, Default, Clone)]
pub struct Palette {
    pub query: String,
    /// Selected row among [`Palette::items`].
    pub idx: usize,
}

impl Palette {
    pub fn items(&self) -> Vec<&'static CmdInfo> {
        COMMANDS
            .iter()
            .filter(|c| matches(&self.query, c))
            .collect()
    }

    pub fn selected(&self) -> Option<&'static CmdInfo> {
        self.items().get(self.idx).copied()
    }

    pub fn cycle(&mut self, forward: bool) {
        let n = self.items().len();
        if n == 0 {
            self.idx = 0;
        } else if forward {
            self.idx = (self.idx + 1) % n;
        } else {
            self.idx = (self.idx + n - 1) % n;
        }
    }

    pub fn push(&mut self, c: char) {
        self.query.push(c);
        self.idx = 0;
    }

    pub fn pop(&mut self) {
        self.query.pop();
        self.idx = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(q: &str) -> Vec<&'static str> {
        let p = Palette {
            query: q.into(),
            idx: 0,
        };
        p.items().iter().map(|c| c.label).collect()
    }

    #[test]
    fn filter_is_ordered_subsequence_or_exact_key() {
        assert_eq!(labels("").len(), COMMANDS.len());
        assert_eq!(labels("ping all"), vec!["Ping all servers"]);
        assert!(labels("edt").contains(&"Edit server"));
        assert!(labels("edt").contains(&"Edit tags"));
        // Exact shortcut finds the command too.
        assert!(labels("v").contains(&"Switch view (by tag / by file)"));
        assert!(labels("zzz").is_empty());
    }

    #[test]
    fn minimum_commands_are_there() {
        for want in [
            "Add server",
            "Edit server",
            "Open source file in editor",
            "Pin / unpin server",
            "Copy ssh command",
            "Switch view (by tag / by file)",
            "Help",
            "Quit",
        ] {
            assert!(COMMANDS.iter().any(|c| c.label == want), "{want}");
        }
    }
}
