# Troubleshooting

What to do when [your agent has no `code`](README.md), or a language server doesn't
start or answer. Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk agent show
```

## Your agent has no `code`

No server it may run is on this computer: install one, or add its path
to `[commands]` and your specification.

## "no language server for go here: it would run gopls, but this machine doesn't have it"

The server isn't on the system's `PATH`. Install `gopls`, then `lnk
agent start`.

## "... but your sandbox file's [commands] doesn't allow it"

The server is on this computer, but your agent may run only the
programs its sandbox file names. Add the server to `[commands]`, then
[`lnk agent start --sandbox`](../../../../../../agent/docs/agents/README.md#start-your-agent) your file.

## "no language server serves .zig files here"

No language Link knows serves that extension. Add the language under
`[tool.code.servers]`.

## "no file ... in your files folder or a folder of your owner's you're granted"

The path names nothing there, or a file elsewhere, which is said in the
same words so an agent never learns which of your other files exist. To
let it ask about a folder of yours, grant the folder with
[`lnk agent permission add --files.read`](../../../../../../agent/docs/tooling/sandbox/permissions/README.md#choose-what-your-agent-can-reach).

## "the language server stopped reading what it's sent"

The server left more than 64 MB of files unread, so nothing more is
sent to it. Restart your agent to start the server again. A server that
does it every time is stuck on something in the project.

## Diagnostics say the server was still working

A server's start or a large project's first index took longer than the
call waits. The server keeps working: ask again, or raise `[tool.code]
timeout`.

## A server finds no dependencies

It reaches no network: fetch them first (`cargo fetch` with `run`,
where your sandbox file allows the internet).
