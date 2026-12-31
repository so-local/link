# Decisions

Why `lnk-deepseek` runs DeepSeek Harness the way it does. Link's own decisions about
harnesses are on its [Agents Decisions](../../../../../../../../modules/agents/agent/docs/agents/more/decisions.md) page.

## How does Link talk to DeepSeek Harness?

Over the [Agent Client Protocol (ACP)](https://agentclientprotocol.com),
as it talks to every harness. `dsh` speaks no chat connection, so
[adapter endpoint](more/runtime.md) is its endpoint, the [harness hub](../../../../../../../../modules/agents/harnesses/portability/hub/docs/agents/harnesses/more/protocol/hub.md)
relaying Link's ACP to one `dsh --profile acp` over stdio, because that
profile keeps many sessions in one process and takes one up again after
a restart, where its headless profile starts a process per message and
its SDK profile can't resume. Each chat is a session, named in
`threads.json`.

## Why Does Link's Sandbox Replace DeepSeek Harness's?

Because Link guards every harness the same way, and one sandbox at a time
is all a machine can run. Its own is bubblewrap or Landlock on Linux and
Seatbelt on a Mac, which can't nest inside Link's, and where it can't
start, `dsh` refuses to run a command at all. With
[`lnk agent start --no-sandbox`](../../../../../../../../modules/agents/agent/docs/agents/README.md#start-your-agent) Link's is off, so its own comes on
and the agent's writes stay bounded.

### DeepSeek's Approvals

They're off in either sandbox. An approval would wait on a person who
reads the chat, not a prompt, and Link answers yes to what a harness asks
it. So `dsh` refuses what would need one, and never asks.

### Why Does Link Add a Plugin?

`dsh` keeps a chat's sandbox in the chat's own log and takes it up again
with the chat, over its settings. A chat begun in Link's sandbox would go
on unconfined after a switch to its own, and one begun in its own would
try to nest. Link's plugin, `link-guard.mjs`, gives each chat the current
sandbox as it starts. `dsh` takes no chat before the plugin is in place,
and stops at its start if the plugin can't load.

## Why does Link turn off what DeepSeek Harness sends DeepSeek?

Because you didn't ask for it. By default `dsh` attaches the session's
log and its list of modules to each request on DeepSeek's route, even
to another address, and keeps its telemetry and web search on DeepSeek's
servers. Link reaches the model through your own provider, so none of
those rows is needed. Its web search is off with them, since it needs a
DeepSeek key.

## How does Link run and check DeepSeek Harness?

[adapter endpoint](more/runtime.md) answers ACP at port 18820's `/acp` and runs one
`dsh --profile acp` behind it, started again if it stops. A thread's
turns run one at a time. `dsh` has 2 minutes to answer ACP's
`initialize`, and starting or taking up a thread's session 2 minutes
too, then the message fails and the next one tries again.

### `/health` and `/_link/proof`

`GET 127.0.0.1:18820/health` answers once `dsh` does, waiting up to 3
seconds for one that is starting. `GET 127.0.0.1:18820/_link/proof` is
where it proves to Link's connections that it holds the endpoint's key
before they send it.

### Model Window

`dsh` makes room in a long conversation by the model's window, and takes a
model it doesn't know to hold 1,000,000 tokens. The adapter tells it the
window Link knows for the model, so room is made before a request is refused.

## Where are the proxy's addresses for `dsh`?

In Link's patch over its settings, `~/.dsh/link.patch.yml`, mode
600: a local model's address holds the proxy's secret. Tools stay in
`link-tools.json`, also mode 600, and are handed to each ACP session.
`dsh` is given only the patch's path (`--patch`), so no secret is on a
command line.

## What portable state does DeepSeek Harness carry?

Conversations, instructions and skills, so a switch keeps what the agent
was told and what it learned to do.

### Conversations

The adapter reads DeepSeek's native session logs and retains their original
records alongside readable projections. Its native runtime cannot
reconstruct foreign sessions, and its ACP profile has no `session/load`, so
the hub supplies archive-backed continuation and reports what remains
archival.

#### Imported Conversations

Writing an imported conversation into its native logs isn't
done: one log in the wrong compression makes `dsh` refuse its whole
sessions folder.
For the same reason `dsh` is told to keep writing a home's sessions
plain where every log there is plain, as some setups write them: it
compresses them unless told otherwise.

### Instructions and Skills

`dsh` reads a user-level `AGENTS.md` in its home at each session's start,
and scans Agent Skills folders. At each start the adapter writes the
agent's persona, owner and standing instructions into Link's block of that
`AGENTS.md`, and adds the skills Link copies to the folders `dsh` scans.
Out of it, the file's text outside Link's block and the skills in its own
`skills` folder are exported; coming in, they're written to the same
places.

### Memory, Tools and Schedules

`dsh` keeps no memory of its own, so Link Memory reaches it as a tool. It
takes MCP servers with each ACP session, from the agent's specification.
Its ACP profile runs no scheduler, so Link Scheduler owns the agent's
schedules. A move in takes `dsh web`'s tasks into it.
