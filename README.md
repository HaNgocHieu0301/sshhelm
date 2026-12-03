# sshhelm

[![CI](https://github.com/HaNgocHieu0301/sshhelm/actions/workflows/ci.yml/badge.svg)](https://github.com/HaNgocHieu0301/sshhelm/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

A keyboard-driven terminal UI to browse, edit and connect to the hosts in your `~/.ssh/config`.

```
 sshhelm v0.1.0  ~/.ssh/config · 4 hosts                       / search  ? help
┌ Servers · by tag ─ v ────────────────┐┌ db-01 ───────────────────────────────┐
│ ▾ db (1)  ●1                         ││ Host      10.0.0.2                   │
│   ● db-01    10.0.0.2          18ms  ││ User      postgres                   │
│ ▾ dev (1)  ●1                        ││ Port      5432                       │
│   ● dev-box  192.168.1.5        4ms  ││ Ping      ● up · 18ms                │
│ ▾ prod (2)  ●1                       ││ Key       ~/.ssh/id_ed25519          │
│   ● db-01    10.0.0.2          18ms  ││ Tags      [prod] [db]                │
│   ◦ web-01   10.0.0.1    via jump    ││ Source    ~/.ssh/config:12           │
│ ▾ Untagged (1)  ○1                   ││ Last SSH  2h ago · 14 times          │
│   ○ bastion  1.2.3.4           down  ││ ⚠ PROD host · asks before ssh / edit │
└──────────────────────────────────────┘└──────────────────────────────────────┘
 ⏎ ssh  a add  e edit  p pin  c copy cmd  v by file  : commands  ? help  q quit
```

sshhelm reads your existing OpenSSH config, keeps it as the single source of truth and hands the connection to your own `ssh`. It does not store passwords, never opens private keys and never writes into files pulled in by `Include`.

## Features

- **Pick and connect fast.** Search by alias, host, user or tag (`tag:prod api`, or letters in order like `pa1` for `prod-api-01`), then `Enter` to `ssh`.
- **Live status.** Every host is pinged in the background (TCP connect) and shows its latency or `down`; hosts behind a jump host are left alone.
- **Safe edits to `~/.ssh/config`.** Add or edit a host in a form with a live preview of the `Host` block. Only changed lines are rewritten, comments and order are kept, a backup is made before every write and the file is replaced atomically.
- **Guard rails for production.** Hosts tagged `prod` are shown in red and ask before ssh, edit and port forwarding; only `y` goes ahead.
- **SSH keys in one place.** A Keys screen lists every key in `~/.ssh` with its type, a warning for weak keys, whether the agent holds it and which hosts use it. Generate an ed25519 key or create a host from a key without leaving the app.
- **Works with real-world configs.** Hosts from `Include` files (globs, `~`, nested) are listed with their source file and line; `o` opens that file in your editor.
- **Tags, pins and history** live in a separate metadata file, never in your ssh config.
- **Command palette and help.** `:` lists every action with its shortcut, `?` shows the keys for the current screen.

## Install

Requirements: macOS or Linux, the OpenSSH client (`ssh`, `ssh-keygen`, `ssh-add`) on your `PATH`.

```sh
# From crates.io
cargo install sshhelm

# From source
git clone https://github.com/HaNgocHieu0301/sshhelm
cd sshhelm
cargo install --path .
```

Prebuilt binaries for macOS and Linux are attached to each [GitHub release](https://github.com/HaNgocHieu0301/sshhelm/releases).

Building from source needs Rust 1.97 or newer.

## Quick start

```sh
sshhelm
```

| Key | Action |
| --- | --- |
| `↑`/`↓` or `j`/`k` | Move |
| `Enter` | ssh to the selected host |
| `/` | Search |
| `a` / `e` / `d` | Add / edit / delete a host |
| `t` / `p` | Edit tags / pin |
| `g` | Ping the selected host now |
| `f` | Port forwarding |
| `K` | Keys screen |
| `:` | Command palette |
| `?` | Help |
| `q` | Quit |

The full reference of every screen and key is in [docs/USAGE.md](docs/USAGE.md).

## Files

| Path | Use |
| --- | --- |
| `~/.ssh/config` | Your hosts. Added and edited hosts are written here, with a backup first. |
| `~/.config/sshhelm/metadata.json` | Tags, pins and ssh history (`$XDG_CONFIG_HOME` is honoured). |
| `~/.local/state/sshhelm/sshhelm.log` | Log (`$XDG_STATE_HOME` is honoured). |

Coming from [lazyssh](https://github.com/Adembc/lazyssh)? On first start, sshhelm copies your tags, pins and history from `~/.lazyssh/metadata.json` (the old file is kept).

## Contributing

Bug reports, ideas and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) for how to build, test and send changes, and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for a tour of the code. Security issues: see [SECURITY.md](SECURITY.md).

## Acknowledgements

sshhelm started as a Rust port of [lazyssh](https://github.com/Adembc/lazyssh) by Adembc (Apache-2.0) and has since grown its own interface and features. Thanks to the lazyssh authors, and to [ratatui](https://ratatui.rs) and [crossterm](https://github.com/crossterm-rs/crossterm).

## License

Apache-2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
