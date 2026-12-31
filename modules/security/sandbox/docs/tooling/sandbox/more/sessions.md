# Sandboxed SSH Sessions

On a box, a person gets a Linux user of their own, whose every SSH
session is in their sandbox: [A box's
users](../../../../../../compute/box/docs/services/boxes/user/README.md#add-a-user).
What their key runs is `lnk sandbox enter`, which any key's forced
command can run.

```text
restrict,pty,command="/usr/local/lib/lnk/lnk-sandbox enter --spec /etc/lnk/users/alice/alice.toml --folder /home/alice" ssh-ed25519 AAAA...
```

## Session Commands

A shell, a command, `scp` or `sftp` (the session's
`SSH_ORIGINAL_COMMAND`) all run in the sandbox the specification makes, named for
its file, with the folder the one place it writes. Its `[commands]` must
let `/bin/bash` run, which a session is.

## Session Logs and Pauses

Every session of one specification shares one log and one pause, under
the file's name, so ending a session never opens a wire that was paused.
A box user's are in `/var/lib/lnk/users/<name>/`, outside their
home. `--keep-env` takes only variables a
[specification's run](../../../../contract/client/docs/tooling/sandbox/more/contract/client.md#--spec-and---with-fd)
could be given. A session whose folder holds `~/.lnk` and that isn't a
box user's keeps its log only while it runs.

## Inspect a Session

`lnk sandbox enter --check` says what the sandbox opens, a line each,
and runs nothing; a command after `--` runs in place of the session's.

