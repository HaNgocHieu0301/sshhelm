# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.2.0] - 2026-12-08

### Added

- Two-tab navigation bar (`[1] Hosts` | `2 Keys`) in the header with `Tab`, `1`/`2`, and `K` switching.
- Standalone **Generate SSH key** modal on the Keys screen (`g`) supporting `ed25519`, `RSA 4096`, and `ECDSA P-256` with automatic filename suffix syncing.
- Automatic `~/.ssh` directory creation (`0700`) when generating a key on a fresh machine, key-name prefill from typed tokens, and multi-key append in the host form.

### Changed

- Rethemed the TUI with unified ANSI-16 semantic style tokens, rounded borders (`BorderType::Rounded`), consistent `▏` text cursors, and `[RO]` / `[FWD]` text badges replacing structural emojis.
- Responsive pane split ratios (`38/62` with the host form open, `55/45` on narrow terminals).
- Decluttered the server list (removed group ping count badges, replaced `REVERSED` row highlight with `▌` accent bar + bold), details pane (`user@host[:port]` header, empty fields hidden), and Keys screen (dynamic key name column width).

## [0.1.0]

First public release.

### Added

- Two-pane server tree grouped by tag or by config file, with pinned hosts first and a details pane.
- Search by alias, host, user or tag (`tag:`), several words, and letters in order as a fallback.
- Background ping with latency on every host; hosts behind a jump host are skipped.
- Add and edit hosts in a form with a live preview of the `Host` block; minimal, atomic writes with backups.
- Read-only hosts from `Include` files, shown with their source; `o` opens the file in your editor.
- Confirmation before ssh, edit and port forwarding on hosts tagged `prod`.
- Keys screen: type, weak-key warning, agent state, hosts using each key; generate ed25519 keys (in process, so the passphrase never appears in a command line); new host from a key.
- Command palette (`:`), help (`?`), port forwarding (`f`), popup with ssh's error when a connection fails.
- First-run copy of tags, pins and history from lazyssh (`~/.lazyssh/metadata.json`).

[Unreleased]: https://github.com/HaNgocHieu0301/sshhelm/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/HaNgocHieu0301/sshhelm/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/HaNgocHieu0301/sshhelm/releases/tag/v0.1.0
