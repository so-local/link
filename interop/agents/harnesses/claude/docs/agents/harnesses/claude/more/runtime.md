# Runtime

The Claude Code adapter installs, configures, and runs the native harness for Link. This page describes the process and configuration boundary behind the [agent workflow](../README.md).

## What Link does

The Claude Code adapter owns installation, native settings, identity instructions, and the endpoint that carries your chats. Each part is described below so you can inspect the files it creates.

### Install Claude Code

Link installs Node from nodejs.org, checked against the SHA-256 in its
source, then the Agent Client Protocol (ACP) organization's `claude-agent-acp` from npm at the
version it pins. Link stages both outside the harness home, then publishes them under
`~/.lnk/exec/harnesses/claude`, in a tree for this agent and adapter version.
The harness receives that tree read-only.

### Give Claude Code Settings

Claude Code's own folder is `~/.lnk/data/harnesses/claude/claude`, never your
`~/.claude`. Link sets its model and address, its sandbox and its
permission mode, and no updates or telemetry in `settings.json`, keeping
every other key you set there until the agent leaves Link's sandbox, when
[a changed file is set aside](../../../../../../../../../modules/agents/agent/docs/agents/more/security.md#set-aside-at-the-switch). Your tools and memory go with each
conversation, as its MCP servers, never into `.claude.json`.

### Claude Code's Wait for a Tool

Claude Code would give up on a tool that says nothing for five minutes,
which one waiting for your yes may do. Link sets `MCP_TOOL_TIMEOUT` to a
week and `CLAUDE_CODE_MCP_TOOL_IDLE_TIMEOUT` to 0 in the `env` of
`settings.json`, so the tool's own limit ends a call.

### Claude Code's Sandbox and Mode

In Link's sandbox, Claude Code's own `sandbox` is off and its mode is
`bypassPermissions`, with `IS_SANDBOX=1` in its environment, as Link's
sandbox replaces its own. With [`lnk agent start --no-sandbox`](../../../../../../../../../modules/agents/agent/docs/agents/README.md#start-your-agent), its own
`sandbox` is on, no command leaves it because the model asks, it reaches no
host nobody listed, and its mode is `acceptEdits`. The endpoint goes by
what [`lnk agent`](../../../../../../../../../modules/agents/agent/docs/agents/README.md#agents) tells it at each start (`LNK_SANDBOXED_BY`).

### What `settings.json` Can't Change

Claude Code reads `settings.json` again whenever it changes, and the agent
can write it. So the endpoint also gives each conversation its sandbox
settings directly, which Claude Code puts above that file's, and says
whether `bypassPermissions` may be used at all. With `--no-sandbox` it may
not, whatever the file says. The other modes, and what else the file
lists, such as commands and hosts of your own you put back after the
switch, still come from the file.

### Switches Link States for Claude Code

With `--no-sandbox`, each conversation is told that files stay bounded
(`filesystem.disabled`), and that `allowAppleEvents`,
`enableWeakerNestedSandbox`, `enableWeakerNetworkIsolation`,
`network.allowAllUnixSockets`, `network.allowLocalBinding` and
`credentials.allowPlaintextInject` are off, whatever the file says. A
proxy of your own (`network.httpProxyPort` and `socksProxyPort`) would
replace the one that refuses unlisted hosts, and Claude Code has no value
for none, so Link takes both out of the file each time Claude Code starts.

### Write Who the Agent Is

The agent's persona, owner and standing instructions go in a Link block
of that folder's `CLAUDE.md`, written at each start, followed by each team
the agent is on under Your Teams. The block names each teammate by name
and agent ID, which a teammate's message carries, and the team's folder
by the path the sandbox binds. On no team and with none of those texts,
the block is taken out. What you write outside the block stays yours.

### Run Claude Code Behind an Endpoint

`lnk-claude serve` answers ACP at the configured port, 18830 by default, through the harness hub,
with one `claude-agent-acp` behind it that it starts again if it stops.
`LNK_PORT` selects another port. The model's key reaches it in its environment, never on a command line.
The hub keeps multiple saved sessions and runs their foreground opens,
loads and prompts one at a time across chats. Explicit session opens
save their native bindings before answering, including before a first prompt.

### Claude Code's Tool Search

With an Anthropic model, Claude Code leaves most tools' definitions out of
a request, Link's among them, until the model asks for one by name. A model
on this machine gets each tool whole, since it can't read what the search
sends. Link sets `ENABLE_TOOL_SEARCH` in the `env` of `settings.json` to say
which.

## Files Claude Code Keeps

What Link writes in the harness's home for it, beside Claude Code's own
files.

### `.lnk/data/harnesses/claude/link.env`

The endpoint's key and the model's, mode 600 in `<harness home>`,
written at each start.

### `.lnk/data/harnesses/claude/threads.json`

Each chat's session in `<harness home>`, so a chat goes on where it was
after a restart. A failed native resume keeps that binding and returns an
error. Unreadable or invalid bindings refuse startup rather than replacing
the saved conversations with empty ones.
