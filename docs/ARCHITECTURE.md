# Architecture

sshhelm is a single crate: a library (`src/lib.rs`) with the logic and the TUI, and a thin binary (`src/main.rs`) that parses arguments and starts it.

## Layers

```
main.rs ── cli.rs (clap) ── units/ui.rs (paths, migration, logger, start the TUI)
                                   │
                         ui::tui (event loop, state, input, render)
                                   │  Arc<dyn ServerService>
                         services.rs (ServerServiceImpl: ssh, ping, keys, forwards)
                                   │  Arc<dyn ServerRepository>
                         ssh_config_file (parse, resolve Include, write, backup, metadata)
```

- **`ports.rs`** defines the two traits the layers talk through: `ServerRepository` (read and write hosts) and `ServerService` (everything the UI asks for). The TUI only sees `ServerService`, so tests drive the whole UI with an in-memory fake.
- **`domain.rs`** holds `Server` (one `Host` block plus its metadata and source location) and `ConfigFileInfo`.

## Config files: `src/ssh_config_file/`

| Module | Role |
| --- | --- |
| `ast.rs` | Lossless model of an ssh config: every line, comment and indent is kept so a write changes only what was edited. |
| `config_io.rs` | Read the main config; write it to a temp file and rename it into place. |
| `include.rs` | Resolve `Include` (globs, `~`, `${VAR}`, nesting, loops) into a read-only view; included files are never written. |
| `crud.rs` | Add, update and delete `Host` blocks in the AST; search filtering (`filter_servers`). |
| `mapper.rs` | AST ↔ `Server`. |
| `backup.rs` | `config.original.backup` once, then timestamped `config-<millis>-sshhelm.backup` (10 newest kept). |
| `metadata_manager.rs` | Tags, pins and ssh history in `~/.config/sshhelm/metadata.json`, keyed by alias; first-run copy from older locations. |

## Services: `src/services.rs`

`ServerServiceImpl` wraps the repository and runs external tools:

- `ssh <alias>` interactively (stderr is copied so a failed connection can be shown in the UI), `ssh -N` for background port forwards.
- **Ping:** `ssh -G <alias>` gives the real `HostName`/`Port` (cached per alias until the config is reloaded); the name lookup and the TCP connect each have a timeout, and the reported latency covers the connect only.
- **Keys:** `key_files.rs` lists private keys in `~/.ssh` by file name and `stat` only; type and fingerprint come from `ssh-keygen -l` on the `.pub`, agent state from `ssh-add -l`. Private keys are never read. New ed25519 keys are generated in process with the `ssh-key` crate (OpenSSH format, encrypted when a passphrase is given, private file created `0600`), so the passphrase never shows up in another process's arguments.

## TUI: `src/ui/tui/`

- **`mod.rs`**: terminal setup and the event loop. A frame is drawn when a key arrives, a background result is applied, the status line changes, or once a second.
- **`state.rs`**: `AppState`, the single mutable state. It keeps every host of the last load (`all_servers`); search and sort filter that list in memory, and the disk is read again only on reload (`r`), after a write or after the editor closes.
- **`input/`**: one handler per `ScreenMode` (main list, search, form, modals, palette, help, Keys). A handler returns the next mode and an `Effect` (quit, or suspend the TUI to run ssh / an editor).
- **`render/`**: pure drawing from `AppState`. `popup.rs` sizes dialogs to their content and keeps their key hints visible.
- **`background.rs`, `ping.rs`**: work on helper threads (reload, port forwards, ping sweeps) reported back through a channel (`BgMsg`). The Keys screen reads fingerprints the same way, with a cache keyed by the `.pub` modification time.
- **`theme.rs`**: only the 16 ANSI colours, so the terminal theme decides the shades (a test rejects RGB / 256-colour values).

The tree of groups (`ui/tree.rs`), the add / edit form (`ui/server_form.rs`) and field validation (`ui/validation.rs`) are plain logic with their own unit tests.

## Tests

- Unit tests next to the code; TUI tests in `src/ui/tui/*_tests.rs` use the in-memory `FakeService` from `snapshot_tests.rs`.
- `tests/fixtures/tui/main_flow*.snap`: the screen after each step of a scripted session, at 120×40 and 80×24. Regenerate after an intended UI change with `UPDATE_SNAPSHOTS=1 cargo test --lib snapshot` and review the diff.
- `tests/*.rs`: integration tests on temp directories (config writes, `Include`, Quick Add), CLI cases (`tests/app-cases/`, via `trycmd`) and parity cases inherited from lazyssh (`tests/fixtures/ui-port/`).

No test reads or writes the real `~/.ssh` or `~/.config`.
