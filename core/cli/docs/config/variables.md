# Variables

**Local Link's commands read environment variables listed by `lnk variable list`.** The list gives each variable's name, the commands that read the variable, and what the variable is for. It never reads a variable's value, so it shows nothing private.

## List a Command's Variables

Alone, `lnk variable list` lists every command's variables, from the
core and this build's modules. Pass command words to narrow the list to
one command, with the variables of the program and the commands above it
included. An unknown command is refused, naming it, and `--json` gives
an array of entries with `name`, `command`, and `about`.

```sh
lnk variable list
lnk variable list agent start
```

## Before `lnk` Is Installed

The installer runs before `lnk` exists, so `lnk variable list` can't
name its variables. [Files and Variables](../more/architecture/files.md#installsh)
lists them: `LNK_VERSION`, `LNK_INSTALL_DIR`, `LNK_RELEASES_URL`, and
`LNK_INSECURE`.

## In the Manual

[`lnk man`](../../../../modules/tooling/manual/docs/tooling/manual/README.md#manual)
with `--variables` shows one topic's variables, offline, from the same
declarations as `lnk variable list`.

## Every Variable

[Variables](../../../../docs/more/reference/variables.md) lists every
variable Local Link defines, with its type and default, and the
[environment index](../../../../docs/more/reference/environment.md) also
covers libraries and tests.
