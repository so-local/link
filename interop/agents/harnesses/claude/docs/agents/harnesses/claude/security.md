# Security

What `lnk-claude` installs and runs, beyond [what Link's sandbox
guarantees every harness](../../../../../../../../modules/agents/agent/docs/agents/more/security.md).

## What the Adapter Installs

Node from nodejs.org, checked against the SHA-256 in its source, and
`@agentclientprotocol/claude-agent-acp` from npm at its pinned
version. npm resolves that package's own dependencies, Claude Code's
among them, when it installs: they aren't pinned by Link.

## What the Adapter Runs

[adapter endpoint](more/runtime.md), and behind it one `claude-agent-acp` on that
Node, in Link's sandbox. Claude Code there runs any command its model
asks for, without asking: the sandbox bounds what that reaches.

## Secrets Claude Code Uses

The model's key and the endpoint's are in `.lnk/data/harnesses/claude/link.env`,
mode 600, and the model's reaches Claude Code in its environment, never
on a command line. With the key held by Link's proxy, the file holds a
placeholder.

## Saved session routing

The hub refuses unreadable or invalid session bindings before starting the
native process. One native session cannot be assigned to several chats,
and refused resume preserves the original binding. These are routing and
recovery checks. The binding file lives in the harness's writable home
and supplies no trusted execution authority or isolation between native
sessions.

### Foreground ownership

The hub serializes foreground opens, loads and prompts across saved
sessions. This prevents overlapping requests through that endpoint;
it does not settle native background commands or children, enforce
per-invocation grants, or add owner approvals to the adapter's current
permission policy.

## What Claude Code Sends Anthropic

The model's requests, to the address Link gives it. Its updates and its
other traffic to Anthropic, telemetry and error reports among it, are
off in its settings.
