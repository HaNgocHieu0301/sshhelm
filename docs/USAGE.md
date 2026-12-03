# sshhelm reference

Every key and behaviour, screen by screen. Inside the app, `?` shows the keys for the current screen and `:` lists every command.

## Keys

**Server tree** (left pane; details of the selected host on the right)

| Key | Action |
| --- | --- |
| `↑`/`k`, `↓`/`j` | Move (wraps around) |
| `Enter` | `ssh <alias>` (hosts tagged `prod` ask first: `y` continue, `Esc`/`n` cancel); on a group: fold / unfold |
| `Space` | Fold / unfold the selected group |
| `←`/`h`, `→`/`l` | Close the group (from a host: jump to its group) / open it, then go to its first host |
| `v` | Group by tag ↔ by file (remembered). ★ Pinned is always first, Untagged last |
| `/` | Search |
| `Esc` | Clear an active search |
| `a` | Quick Add: add a host with a live preview of the `Host` block |
| `e` | Edit host in the same form (not for hosts from `Include` files; `prod` hosts ask first) |
| `o` | Open the file that defines the host in `$VISUAL` → `$EDITOR` → `vi`, at its `Host` line; config is reloaded afterwards |
| `t` | Edit tags |
| `d` | Delete server (asks first; not for hosts from `Include` files) |
| `p` | Pin / unpin |
| `s` / `S` | Change sort field / reverse sort |
| `c` | Copy the `ssh` command to the clipboard |
| `g` | Ping (TCP connect) the selected server again; its dot and latency update in place |
| `r` | Reload the list |
| `f` / `x` | Start / stop port forwarding |
| `K` | Keys screen: the keys in `~/.ssh` and the hosts using them |
| `:` | Command palette: type to filter, `↑`/`↓` choose, `Enter` run, `Esc` close. Each command shows its shortcut; edit / delete on a read-only host are shown `· read-only` and refused, `o` still works |
| `?` | Help: every key by context; `Esc`, `?` or `q` close it and you are back where you were |
| `q` | Quit |

**Ping:** after the list loads, every host is pinged in the background (TCP connect to the `HostName`/`Port` from `ssh -G`, with `-F <file>` when the app is not on `~/.ssh/config`, as for ssh and forwards, 32 at a time, rows on screen first, 1 s timeout for the name lookup and for the connect; the `HostName`/`Port` from `ssh -G` is kept until the config is reloaded), then again every 60 s. `g` waits up to 3 s. Latency is the TCP connect only. The tree shows `● 18ms` (green, yellow from 100 ms), `○ down` (red) or `…` (no answer yet). Hosts behind `ProxyJump` / `ProxyCommand` show `◦ via jump` and are not pinged in the background, because a direct connect would report them down; `g` pings them directly. A group shows how many of its hosts are online and down. `:` → *Ping all servers* pings now, *Toggle background ping* turns the 60 s sweep off and on.

**When ssh cannot connect:** ssh's error output still goes to the terminal as before, and its last 5 lines are kept. If ssh exits with code 255 (could not connect, authentication failed, host key changed…), the TUI comes back with a red `Can't connect to <alias>` box showing those lines, identical lines merged (`… Network is unreachable ×3`): `r` retry (a `prod` host still asks `y`), `c` copy the error, `Esc`/`Enter` close. Any other non-zero exit code (usually the last command run on the server) only shows one line on the status bar.

**Keys screen** (`K`, or *Keys* in the `:` palette): the left pane lists every key in `~/.ssh` (same rules as the form's Key list) as `name  TYPE  ⚠ ● N`: type and size (`ED25519`, `RSA 4096`, or `no .pub`), `⚠` for a weak key (RSA under 2048 bit, DSA, ECDSA under 256 bit), `●` when it is loaded in the agent, and how many hosts use it (`◌` for none). The right pane shows its type, SHA256 fingerprint, comment, agent state and the hosts using it. Type, fingerprint and comment come only from `ssh-keygen -l` on the `.pub`; agent state compares that fingerprint with `ssh-add -l`. Private keys are never opened, and a key with no `.pub` shows `—`.

| Key | Action |
| --- | --- |
| `↑`/`k`, `↓`/`j` | Move |
| `Enter` / `a` | New host with this key: the add form opens with Key filled and Alias guessed from the file name (`web-01_ed25519` → `web-01`; left empty for `id_ed25519` and the like, or when the alias exists); Host and User stay empty. Saving or cancelling returns to Keys on the same key |
| `g` | Generate an ed25519 key (same box as in the form) |
| `y` | Copy the public key |
| `s` | `ssh-add` the key; ssh-add asks for the passphrase in the terminal |
| `/` | Filter by name |
| `Esc` | Clear the filter, then back to the server tree |

**Search:** type to filter (alias, host, user, tags; `tag:prod` matches tags only). Several words must all match (`tag:prod api`); when nothing contains the text, aliases match letters in order (`pa1` → `prod-api-01`). The query shows on the tree's bottom border. Groups with matches open, empty ones hide. `Backspace` deletes, `Enter`/`↑`/`↓` keep the filter and go back to the tree, `Esc` clears it.

**Add / edit form:** opens in the right pane; the server tree stays on the left (`a` also shows a `+ (new host)` row). Alias, Host, User, Port, Key, Tags; type to edit, `←`/`→` move the cursor in the text (`Home`/`End`, `Delete` too). `↑`/`↓` move between fields (Key included), as do `Tab`/`Enter` and `Shift+Tab`; `Ctrl+A` show/hide the advanced options, `Ctrl+S` save, `Esc` cancel (nothing is written).

Key lists every regular file in `~/.ssh` (names and `stat` only, never the file contents), skipping `config*`, `*known_hosts*`, `authorized_keys*`, `*.pub`, `*.backup` and directories. A private key with no sibling `.pub` is listed last, marked `no .pub`. A `.pub` with no private key is not listed. Key shows `›` at its end when keys were found: on Key, `→` (or `Enter`, `Ctrl+N`) opens the list of all keys with the current one highlighted, and typing opens it filtered by what you typed (a half-typed name is not written as `IdentityFile` and is not reported as missing until you leave the field or save). A name with no `/` is `~/.ssh/<name>` when that file exists. With the list open, `↑`/`↓` choose, `Enter` replaces the value with the chosen key, `←`/`Esc` close the list. The last row is `+ Generate new key`. `g` on Key also opens it, unless you are already typing a filter (so `g` still types into names like `git-*`). `Ctrl+U` clears the focused field, Key or any other text field. The hint bar reads `Ctrl+S save · Esc cancel · Ctrl+A advanced`. Several keys: type `, ` after one.

**Generate key:** File (default `~/.ssh/<alias>_ed25519`, or `~/.ssh/id_ed25519` if Alias is empty; from the Keys screen `~/.ssh/new_ed25519`, then `_2`, `_3`… if that name is taken), Comment, and Pass. Type is always `ed25519`. The passphrase is hidden as you type, never stored, never shown again and never passed to another program (the key is generated inside sshhelm, in the same format as `ssh-keygen`); leave it empty for no passphrase. `Enter` moves File → Comment → Pass and generates on Pass; `Ctrl+S` generates from any field; `Ctrl+U` clears the field. If the file (or its `.pub`) already exists, it asks first: only `y` overwrites, `n`/`Esc` go back, `Enter` is ignored. Errors stay on the form. On success the new key is selected and the status bar offers `y copy pubkey` (copies the `.pub` only). An empty Port writes no `Port` line (ssh uses 22), also when editing. Editing a host rewrites only the lines whose value changed; other lines keep their text and indent. A new host is appended after one blank line, indented like the hosts already in the file (2 spaces in a file with none). Tags go to the metadata file, never into `~/.ssh/config`: changing only tags does not rewrite the config or make a backup.

**PROD hosts** (tag `prod`, shown in red): ssh, edit and port forwarding ask for confirmation: `y` continues, `Esc` or `n` cancels, `Enter` does nothing.

**Port forwarding:** `Tab`/`↓` and `Shift+Tab`/`↑` move between fields, `←`/`→` change the type (Local/Remote/Dynamic) or the mode (forward only / forward + SSH), `Enter` start, `Esc` cancel.

**Delete confirm:** only `d` deletes (`Enter` is ignored), `Esc`/`n`/`c` cancel. **Tag editor:** comma-separated tags, `Enter` save, `Ctrl+U` clear, `Esc` cancel.

## Files

| Path | Use |
| --- | --- |
| `~/.ssh/config` | Hosts. Added and edited hosts are written here. |
| Files pulled in by `Include` | Read only: hosts are listed with a `Source: file:line` line, never written. |
| `~/.config/sshhelm/metadata.json` | Tags, pins, last SSH time and count, keyed by alias (`$XDG_CONFIG_HOME` is honoured). Never written into `~/.ssh/config`. |
| `~/.config/sshhelm/ui-state.json` | UI choices (tag / file view), next to `metadata.json`. |
| `~/.config/lazyssh/metadata.json`, then `~/.lazyssh/metadata.json` | Metadata of earlier versions and of lazyssh (Go). On first start, when `~/.config/sshhelm/metadata.json` does not exist, the first one found is copied (not moved). |
| `~/.local/state/sshhelm/sshhelm.log` | Log (`$XDG_STATE_HOME` is honoured). |

### Backups

Before every write to `~/.ssh/config`, sshhelm keeps a one-time copy of the original as `~/.ssh/config.original.backup` and a timestamped copy `~/.ssh/config-<millis>-sshhelm.backup` (the 10 newest are kept). The new file is written to a temp file and then atomically renamed into place.
