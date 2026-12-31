# Runtime

The deepseek adapter installs, configures, and runs the native harness for Link. This page describes the process and configuration boundary behind the [agent workflow](../README.md).

## What Link does

Link installs it, gives it settings of its own, disables DeepSeek telemetry, module inventory and native web search and runs it behind an endpoint of its own.

### It installs it

Link installs Node from nodejs.org, checked against the SHA-256 in its
source, and then `dsh` from npm at the version it pins. `dsh`'s home,
`DSH_HOME`, is `~/.dsh` in the harness's home, as `dsh` has it on its
own.

### It gives it settings

It gives `dsh` a settings layer of its own, `~/.dsh/link.patch.yml`,
that names your model, sets your files folder as the workspace and says
[which sandbox guards it](../README.md#sandbox). What you set in `dsh`
stays: the model is a provider of its own beside yours, and your skill
folders are still scanned. MCP servers that another profile, such as
`web`, named are added to the one Link runs. The hub gives each session your tools and
memory as HTTP MCP servers. The model's key goes in `dsh`'s
own store of keys, as `LNK_MODEL_CREDENTIAL` beside your keys, never on a
command line.

### DeepSeek Telemetry and Search

Your model's requests go to your provider, and Link turns off the
session log, the module list, the telemetry and the web search that
`dsh` would send to DeepSeek.

### It runs it behind an endpoint

It runs one `dsh` behind an endpoint, defaulting to port 18820 (`LNK_PORT`
overrides it), and starts it again
if it stops. Stopped with a SIGTERM or SIGHUP, the endpoint stops `dsh`
with it and reaps its direct child during shutdown, including a
cancelled start.

### DeepSeek's Wait for a Tool

`dsh` gives up on a tool after a minute, and Node on any answer after five,
less than one waiting for its owner may take. Link's plugin has both wait a
week for a tool, so the tool's own limit ends a call.

### Its scheduled jobs

Link's scheduler runs them once you add it with
[`lnk agent tool add scheduler`](../../../../../../../../../modules/agents/agent/docs/agents/README.md#tools): each reaches DeepSeek Harness as a message
from the schedule, and its answer goes to the chat the schedule names.

### One message at a time

A chat's messages run one at a time in its Agent Client Protocol (ACP) session. The hub keeps
that session by the chat's thread and takes it up again after a
restart, so each answer stays with the conversation that requested it.

## Files it keeps

What Link writes in the harness's home for it, beside `dsh`'s own files.

### Rows in `.dsh/cordis.patch.yml`

A move out of Local Link writes the model's rows between two comment
lines of the file, and changes nothing outside them. A file that has lost
the closing line is named and left as it is, and so is a profile Local
Link can't read. In Local Link's copy of the home, the home's own file, or
the `acp` profile's, is set aside whole as `cordis.patch.yml.unread` when
it can't be read, and the move goes on without it.

### `.dsh/link.patch.yml` and `link.env`

Link's settings layer over `dsh`'s, and its endpoint's key, both mode
600 in `<harness home>`, written at each start.

### `.dsh/link-guard.mjs`

Link's plugin for `dsh`, mode 600 in `<harness home>`, written at each
start. It gives each session the sandbox that guards the agent now, one
already open as the plugin loads too, as
[Decisions](../decisions.md#why-does-link-add-a-plugin) explains.

### `.dsh/.credentials.yaml`

`dsh`'s store of keys, mode 600 in `<harness home>`, with the model's,
or its placeholder when the key is on the wire. Link adds its own key
and leaves the others.

### `.dsh/AGENTS.md`

`dsh`'s user-level instructions in `<harness home>`, which it reads at
each session's start. Link writes the agent's persona, owner and standing
instructions into a block of its own there at each start; the rest of the
file is the agent's, or what a switch to DeepSeek brought in.

### `.dsh/threads.json`

Each chat's `dsh` session in `<harness home>`, so a chat goes on where
it was after a restart.
