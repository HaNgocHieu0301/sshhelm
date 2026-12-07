# sshhelm

[![CI](https://github.com/HaNgocHieu0301/sshhelm/actions/workflows/ci.yml/badge.svg)](https://github.com/HaNgocHieu0301/sshhelm/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/HaNgocHieu0301/sshhelm)](https://github.com/HaNgocHieu0301/sshhelm/releases)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

A keyboard-driven terminal UI to browse, edit and connect to the hosts in your `~/.ssh/config`.

```
 sshhelm v0.2.0  [1] Hosts  2 Keys                      ~/.ssh/config · 4 hosts
╭ Servers · by tag ─ v ────────────────────╮╭ db-01 ───────────────────────────╮
│ ▾ db (1)                                 ││ postgres@10.0.0.2:5432           │
│▌  ● db-01    10.0.0.2      18ms   [FWD]  ││ Ping      ● up · 18ms            │
│ ▾ dev (1)                                ││ Key       ~/.ssh/id_ed25519      │
│   ● dev-box  192.168.1.5    4ms          ││ Tags      [prod] [db]            │
│ ▾ prod (2)                               ││ Forwards  [FWD] active           │
│   ● db-01    10.0.0.2      18ms   [FWD]  ││ Source    ~/.ssh/config:12       │
│   ◦ web-01   10.0.0.1    via jump        ││ Last SSH  2h ago · 14 times      │
│ ▾ Untagged (1)                           ││                                  │
│   ○ bastion  1.2.3.4       down          ││ ⚠ PROD host · asks before ssh    │
╰──────────────────────────────────────────╯╰──────────────────────────────────╯
 ⏎ ssh  a add  e edit  p pin  c copy cmd  v by file  / search  : commands  ? help
```

`sshhelm` reads your existing OpenSSH config as the single source of truth and hands every connection to your own `ssh`. It does not store passwords, never opens private keys, and never writes into files pulled in by `Include`.

---

## Highlights

| Area | What it does |
| --- | --- |
| **Fast host lookup** | Search by alias, host, user or tag (`tag:prod api`, or ordered letters like `pa1` for `prod-api-01`), then `Enter` to `ssh`. |
| **Live reachability** | Background TCP connect ping shows latency or `down`; hosts behind a `ProxyJump` are left alone until you press `g`. |
| **Safe config edits** | Add or edit hosts in a form with a live `Host` block preview. Only changed lines are rewritten, comments and order stay intact, and a backup is written before every atomic replace. |
| **2-tab workspace** | Switch between **`[1] Hosts`** and **`[2] Keys`** with `Tab`, `1`/`2`, or `K`. Clean ANSI-16 rounded UI adapts automatically to your terminal's light or dark theme. |
| **SSH key manager & generator** | Inspect every key in `~/.ssh` (type, weak-key warning, `ssh-agent` state, hosts using it). Press `g` on **Keys** (or in the host form) to generate **`ed25519`**, **`RSA 4096`**, or **`ECDSA P-256`** keys in process—auto-creating `~/.ssh` (`0700`) if missing. |
| **Production guard rails** | Hosts tagged `prod` are highlighted in red and require explicit `y` confirmation before `ssh`, edit, or port forwarding. |
| **`Include` & read-only support** | Hosts from `Include` files (globs, `~`, nested) are marked `[RO]` with their source file and line; press `o` to open in your editor. |
| **Command palette & help** | `:` opens every action in one filtered list; `?` shows context-aware shortcuts. |

---

## Install

**Requirements:** macOS or Linux with the OpenSSH client (`ssh`, `ssh-keygen`, `ssh-add`) on your `PATH`. Building from source requires **Rust 1.97** or newer.

```sh
# From crates.io
cargo install sshhelm

# From source
git clone https://github.com/HaNgocHieu0301/sshhelm
cd sshhelm
cargo install --path .
```

Prebuilt binaries for macOS (`x86_64` / `arm64`) and Linux (`x86_64` / `arm64`) are attached to each [GitHub release](https://github.com/HaNgocHieu0301/sshhelm/releases).

---

## Quick start

```sh
sshhelm
```

### Hosts (`[1] Hosts`)

| Key | Action |
| --- | --- |
| `↑` / `↓` or `j` / `k` | Move selection |
| `Enter` | Connect via `ssh` (or fold/unfold group) |
| `Tab` / `2` / `K` | Switch to **Keys** tab |
| `/` | Search hosts (`tag:` filters by tag) |
| `a` / `e` / `d` | Add / edit / delete host |
| `t` / `p` / `v` | Edit tags / pin / toggle tag or file view |
| `g` / `f` / `x` | Ping now / port forward / stop forwards |
| `:` / `?` / `q` | Command palette / help / quit |

### Keys (`[2] Keys`)

| Key | Action |
| --- | --- |
| `Tab` / `1` / `Esc` | Return to **Hosts** tab |
| `g` | Open **Generate SSH key** modal (`ed25519`, `rsa 4096`, `ecdsa p256`) |
| `Enter` / `a` | Create a new host prefilled with the selected key |
| `y` / `s` | Copy `.pub` to clipboard / run `ssh-add` |
| `/` | Filter keys by name |

The full reference of every screen and key is in [docs/USAGE.md](docs/USAGE.md).

---

## Files

| Path | Use |
| --- | --- |
| `~/.ssh/config` | Your hosts. Added and edited hosts are written here, with a backup first. |
| `~/.config/sshhelm/metadata.json` | Tags, pins and ssh history (`$XDG_CONFIG_HOME` is honoured). |
| `~/.local/state/sshhelm/sshhelm.log` | Log (`$XDG_STATE_HOME` is honoured). |

Coming from [lazyssh](https://github.com/Adembc/lazyssh)? On first start, `sshhelm` copies your tags, pins and history from `~/.lazyssh/metadata.json` while keeping the original file intact.

---

## Contributing

Bug reports, ideas and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) for how to build, test and send changes, and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for a tour of the code. Security issues: see [SECURITY.md](SECURITY.md).

## Acknowledgements

`sshhelm` started as a Rust port of [lazyssh](https://github.com/Adembc/lazyssh) by Adembc (Apache-2.0) and has since grown its own interface and features. Thanks to the lazyssh authors, and to [ratatui](https://ratatui.rs) and [crossterm](https://github.com/crossterm-rs/crossterm).

## License

Apache-2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
