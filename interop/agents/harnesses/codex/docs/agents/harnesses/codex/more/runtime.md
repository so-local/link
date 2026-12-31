# Runtime

The Codex adapter installs, configures, and runs the native harness for Link. This page describes the process and configuration boundary behind the [agent workflow](../README.md).

## What Link does

The Codex adapter owns installation, native settings, identity instructions, and the endpoint that carries your chats. Each part is described below so you can inspect the files it creates.

### Install Codex

Link installs Node from nodejs.org, checked against the SHA-256 in its
source, then the Agent Client Protocol (ACP) organization's `codex-acp` from npm at the
version it pins, Codex with it. Link stages both outside the harness home, then publishes them under
`~/.lnk/exec/harnesses/codex`, in a tree for this agent and adapter version.
The harness receives that tree read-only.

### Give Codex Settings

Codex's own folder is `~/.lnk/data/harnesses/codex/codex`, never your `~/.codex`.
Link sets its model as a provider of its own, its sandbox, approvals
that never ask, and no update checks, analytics, feedback uploads, or
OpenTelemetry export in its `config.toml`, keeping every other key you
set there until the agent leaves Link's sandbox, when
[a changed file is set aside](../../../../../../../../../modules/agents/agent/docs/agents/more/security.md#set-aside-at-the-switch). Its `sandbox_mode` is `danger-full-access` in Link's sandbox,
since Link's replaces its own, and `workspace-write` with
[`lnk agent start --no-sandbox`](../../../../../../../../../modules/agents/agent/docs/agents/README.md#start-your-agent).

### Hand Codex Link's Tools

Your tools and memory go with each conversation, as its MCP servers, never
into `config.toml`.

### Codex's Wait for a Tool

Codex would give up on a tool after five minutes, less than one waiting
for your yes may take. So `config.toml` names each tool under
`mcp_servers` with a `tool_timeout_sec` of a week and an address that
reaches nothing, and each conversation's own address is laid over it.
The tool's own limit ends a call.

### Write Who the Agent Is

The agent's persona, owner and standing instructions go in a Link block
of that folder's `AGENTS.md`, written at each start, followed by each team
the agent is on under Your Teams. The block names each teammate by name
and agent ID, which a teammate's message carries, and the team's folder
by the path the sandbox binds. On no team and with none of those texts,
the block is taken out. What you write outside the block stays yours.

### Run Codex Behind an Endpoint

`lnk-codex serve` answers ACP at the configured port, 18840 by default, through the harness hub,
with one `codex-acp` behind it that it starts again if it stops. `LNK_PORT` selects another port. The
model's key reaches it in its environment, never on a command line.

### Codex's Sandbox and Mode

`codex-acp` gives each turn the sandbox and approvals of its session's
mode rather than `config.toml`'s, so the endpoint names the mode in
`INITIAL_AGENT_MODE`, by what [`lnk agent`](../../../../../../../../../modules/agents/agent/docs/agents/README.md#agents) tells it (`LNK_SANDBOXED_BY`)
and never by `config.toml`, which the agent can write:
`agent-full-access` in Link's sandbox, and `agent`, its own sandbox with
its own reviewer, with `--no-sandbox`.

### Codex's Own Sandbox

With `--no-sandbox`, Codex's mode takes `[sandbox_workspace_write]` from
its settings files. The endpoint sets that table in `CODEX_CONFIG`, over
every file: no network, and no folders beyond the working ones.

## Files Codex Keeps

What Link writes in the harness's home for it, beside Codex's own
files.

### `.lnk/data/harnesses/codex/link.env`

The endpoint's key and the model's, mode 600 in `<harness home>`,
written at each start.

### `.lnk/data/harnesses/codex/threads.json`

Each chat's session in `<harness home>`, so a chat goes on where it was
after a restart.
