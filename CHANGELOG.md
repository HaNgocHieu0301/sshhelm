# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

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

[Unreleased]: https://github.com/HaNgocHieu0301/sshhelm/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/HaNgocHieu0301/sshhelm/releases/tag/v0.1.0
