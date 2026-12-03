# Security policy

sshhelm reads and writes your ssh configuration and runs `ssh`, `ssh-keygen` and `ssh-add`, so security reports are taken seriously.

## Reporting a vulnerability

Please do not open a public issue. Report it privately through GitHub: **Security → Report a vulnerability** on the [repository page](https://github.com/HaNgocHieu0301/sshhelm/security/advisories/new).

Include what you found, how to reproduce it and the version (`sshhelm --version`). You should get an answer within a week. Once a fix is released, the advisory is published with credit to you unless you prefer otherwise.

## Supported versions

Only the latest release receives security fixes.

## What sshhelm does and does not do

- It never opens private key files; it lists them by name and file metadata only, and reads fingerprints from the `.pub` with `ssh-keygen -l`.
- It never stores passwords or passphrases. Keys are generated inside sshhelm: a passphrase typed when generating a key only encrypts the new private key (OpenSSH format, bcrypt KDF) and is never passed to another program. The private key file is created with mode `0600`.
- It writes only `~/.ssh/config` (with a backup first), the key files you ask it to generate, and its own files under `~/.config/sshhelm` and `~/.local/state/sshhelm`. Files pulled in by `Include` are never written.
- It sends no data anywhere. The only network traffic is the TCP connect used to show whether a host is up (with a name lookup when `HostName` is not an IP address), and the ssh connections and port forwards you start.
