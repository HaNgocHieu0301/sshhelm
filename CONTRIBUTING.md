# Contributing to sshhelm

Thanks for taking the time to help. Bug reports, ideas and pull requests are all welcome.

## Reporting bugs and asking for features

Open an issue with the templates provided. For bugs, include your OS, terminal, `sshhelm --version` and the smallest ssh config that shows the problem. Remove real host names, IP addresses and user names first.

Security problems should not go in a public issue; see [SECURITY.md](SECURITY.md).

## Development setup

You need Rust 1.97 or newer and the OpenSSH client.

```sh
git clone https://github.com/HaNgocHieu0301/sshhelm
cd sshhelm
cargo run
```

To try the app without touching your own config, point `HOME` at a scratch directory with its own `.ssh/config`:

```sh
mkdir -p /tmp/sshhelm-home/.ssh && printf 'Host demo\n  HostName 127.0.0.1\n' > /tmp/sshhelm-home/.ssh/config
HOME=/tmp/sshhelm-home cargo run
```

sshhelm then reads and writes only the scratch config. `ssh` itself still finds your real home through the system user database, so connecting and pinging from there resolve hosts against your real `~/.ssh/config`.

## Before sending a pull request

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

CI runs the same commands on Linux and macOS.

- Keep pull requests focused on one change and explain why it is needed.
- Add or update tests with the change. Tests must not read or write the real `~/.ssh` or `~/.config`: use temp directories or the in-memory `FakeService`.
- After an intended change to the screen, regenerate the TUI snapshots with `UPDATE_SNAPSHOTS=1 cargo test --lib snapshot` and check the diff in your pull request.
- The UI uses only the 16 ANSI colours from `src/ui/tui/theme.rs`.
- Update `docs/USAGE.md` when keys or behaviour change, and add a line under `Unreleased` in `CHANGELOG.md`.
- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:`…).

[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) gives a tour of the code.

## Ground rules for changes

sshhelm edits a file people depend on to reach their servers. Changes that write to `~/.ssh/config` must keep comments, order and untouched lines exactly as they are, back up the file first and replace it atomically. The app must never read private keys, store passwords or write into files pulled in by `Include`.

## License

By contributing, you agree that your contributions are licensed under the Apache License 2.0, like the rest of the project.
