//! Key help (`?`): every key by context, replacing a long hint bar.

/// Scroll position of the help popup.
#[derive(Debug, Default, Clone)]
pub struct HelpState {
    pub scroll: u16,
    /// Largest useful `scroll`, set by the last render.
    pub max_scroll: std::cell::Cell<u16>,
    /// Opened from the Keys screen: closing goes back there, unchanged.
    pub keys: Option<super::keys::KeysState>,
}

/// A section title, then (keys, action) rows.
pub const SECTIONS: &[(&str, &[(&str, &str)])] = &[
    (
        "Servers",
        &[
            ("⏎", "ssh to host · fold/unfold on a group"),
            ("↑ ↓  j k", "move"),
            ("← → Space", "close / open group"),
            ("/", "search (alias, host, tag:prod)"),
            ("v", "view by tag / by file"),
            ("a", "add host (form on the right)"),
            ("e", "edit host (writable file only)"),
            ("o", "open source file in $VISUAL / $EDITOR / vi"),
            ("d", "delete host (writable file only)"),
            ("p", "pin / unpin"),
            ("t", "edit tags"),
            ("c", "copy ssh command"),
            ("g", "ping selected host"),
            ("f  x", "port forward · stop forwards"),
            ("s  S", "sort field · reverse"),
            ("r", "reload config"),
            ("K  Tab  2", "keys in ~/.ssh"),
            (":", "command palette"),
            ("?", "this help"),
            ("q", "quit"),
        ],
    ),
    (
        "Ping",
        &[
            ("●", "up, with latency (yellow from 100ms)"),
            ("○", "down"),
            ("…", "waiting for the first answer"),
            (
                "◦ via jump",
                "behind ProxyJump: not pinged in background, g pings",
            ),
        ],
    ),
    (
        "Keys  K",
        &[
            ("⏎  a", "new host with this key"),
            ("g", "generate SSH key"),
            ("y", "copy public key"),
            ("s", "ssh-add (asks the passphrase in the terminal)"),
            ("/", "filter by name"),
            ("↑ ↓  j k", "move"),
            (
                "Esc  Tab  1",
                "back to servers (Esc clears the filter first)",
            ),
            ("●  ◌", "loaded in agent · used by no host"),
            ("⚠", "weak: RSA < 2048, DSA, ECDSA < 256"),
            ("no .pub", "type and fingerprint need the .pub"),
        ],
    ),
    (
        "Add / edit form",
        &[
            ("Tab ↑ ↓ ⏎", "next / previous field"),
            ("Ctrl+S", "save"),
            ("Ctrl+A", "show / hide advanced"),
            ("Esc", "cancel"),
            ("Key: → ⏎", "open key list · type to filter"),
            ("Key: g", "generate SSH key (when not filtering)"),
            ("Key: Ctrl+U", "clear"),
        ],
    ),
    (
        "Palette  :",
        &[
            ("type", "filter commands"),
            ("↑ ↓", "choose"),
            ("⏎", "run"),
            ("Esc", "close"),
        ],
    ),
];
