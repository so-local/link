# Runtime

The Claude Code adapter installs, configures, and runs the native harness for Link. This page describes the process and configuration boundary behind the [agent workflow](../guide.md).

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
`~/.claude`. Link sets its model and address, its mode that never asks
and no updates in `settings.json`, keeping every other key you set
there. Your tools and memory go with each conversation, as its MCP
servers, never into `.claude.json`.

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
