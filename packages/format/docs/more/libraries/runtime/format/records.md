# Failure Records

A bug record keeps a command's failure and the information needed to report it.

## Destination Preparation

A machine can supply a preparation function for its record destination.
The formatter calls it only when writing a bug record, and leaves the
record unwritten if preparation fails. Selecting output and reporting a
user error do not prepare that destination.

## Recorded Failure

A failure writes its record to `~/.lnk/data/logs`: which `lnk`, the
platform, the command as typed, when, and the report with its trace, as
private JSON. Only a report that is Link's own fault writes one: a
panic, a report made a bug, or an error no command wrote a report or a
next step for. Its last lines name the record and ask the person to report it,
after a context line of the version, platform, command and the place in
the code that made it. A machine keeps its newest 20 records, and
one that can't be written never fails the command.

## Panics Elsewhere in a Command

A panic that doesn't end the command, on another thread or in a task a
runtime caught, is said on standard error with its thread, its place and
its message, and writes no record. It takes the form the process logs
in: an error in a daemon's log or an agent's, else a block. A panic on
another thread is said at once, and where the command then raises it
again, the command's report names its place too.

### What Each One Says

A place in a dependency is its crate's folder and file, never the build
machine's. The message is scrubbed as an issue's text is, and one that
looks like it holds a secret shows as `<left out>`.

### On the Command's Own Thread

A panic on the command's own thread may still end the command, so it's
held up to two seconds (`PANIC_UNWINDS_WITHIN`), and said sooner when
the command ends. Ctrl-C says it too in a command that counts its steps or
undoes its work when stopped. In any other, Ctrl-C ends the process at
once, as the system does, and a panic still held then is never said.

## Sandboxed Helpers

Every part of a sandboxed command, inside its walls or outside, uses a
machine without a record destination, since the `HOME` it runs with can
be an agent's. It prints its errors, and leaves the owner's records and
inner-report folders alone.

## Into an Issue

A record also keeps its issue: the bug form's fields, made as the
record is written, while its values are still typed. A name the person
chose is its kind and a number (`<agent 1>`), the same all through; a
path under home is `~/...`, anywhere else `<path>`; an address is
`<address>`.

### Text From Elsewhere

Every word is then scrubbed by pattern, a sentence adopted
from an error's text among them: the home folder, any other folder but
the system's own (`/usr`), a file's or a socket's address (`unix://<path>`),
a link, a port or an IP address beyond this machine (`tcp/<address>`), the username,
hostname, a login (`<user>@<host>`), IP and email addresses, and anything
shaped like a token, alone or as part of a path. A line from elsewhere,
the trace's steps and a tail, that still looks like a secret is left out
whole and counted.

### What Stays

What's alike on every machine stays: a model API's route that
`scrub.toml` lists (`/v1/messages`), with a model's ID after it
(`/v1/models/claude-haiku-5-5`), a system file such as `/etc/resolv.conf`, a model's ID, and a version. In
plain text, a path with a space is told by what follows it, a later folder
or a colon. With neither, only the part before the space is replaced.

### Route Queries

What a route was asked (`/v1/files?name=notes`) stands in as `<query>`,
but for the pairs `scrub.toml` lists (`beta=true`).

### Command Line

The command keeps its own words and its flags. What was typed after them
stands in as a name of its flag's kind, or as an argument:
[`lnk agent chat show <argument 1> --agent <agent 1>`](../../../../../../../modules/agents/agent/docs/agents/chat/README.md#manage-history).
A short flag is written as the long one it's short for, so `-a otter`
and `-aotter` both read `--agent <agent 1>`. A number and a switch's
word (`off`) stay, and what follows `--`, another program's own
arguments, isn't kept.

### Names After Flags

A flag says the kind it names, so an agent called `hermes` stands in
though the harness doesn't. One that names no kind (`--to`) takes a name
the failure already met, so the harness in `--to hermes` is said when
the error names it.

### Link's Own Modules

A harness, tool, connection or memory engine that Link publishes is said by
its name (`--harness hermes`), since the name is Link's; any other stands
in. A program that writes a record has no list of them, so
[`lnk issue create`](../../../../../../../core/cli/docs/tooling/issue.md#report-a-bug) puts the names back when it prints one.

### Issue Output

[`lnk issue create`](../../../../../../../core/cli/docs/tooling/issue.md#report-a-bug) prints the newest record's fields to paste, and `--open`
fills them in on the form. For each name in scope it asks the module
that diagnoses its kind for its state and adds it, scrubbed by the
types its JSON names, under the same stand-ins. A value of any kind that
isn't one of the formatter's own is a name, so a kind a module adds later
stands in too. A host's name in the state's plain text is `<address>`.
