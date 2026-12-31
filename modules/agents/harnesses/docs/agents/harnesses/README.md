# Harnesses

> Harnesses That Run Your Agent

**A harness is the program that runs your agent.** It talks to the model,
keeps the conversation, and calls tools. You choose a supported harness,
and Local Link installs it, keeps it in a sandbox and up to date, and
lets you switch any time.

- [Link Harness](../../../link/docs/agents/harnesses/link/README.md)
- [Mini Harness](../../../mini/docs/agents/harnesses/more/mini/README.md)
- [Claude Code](../../../../../../interop/agents/harnesses/claude/docs/agents/harnesses/claude/README.md)
- [Codex](../../../../../../interop/agents/harnesses/codex/docs/agents/harnesses/codex/README.md)
- [DeepSeek Harness](../../../../../../interop/agents/harnesses/deepseek/docs/agents/harnesses/deepseek/README.md)
- [Hermes Agent](../../../../../../interop/agents/harnesses/hermes/docs/agents/harnesses/hermes/README.md)
- [OpenClaw](../../../../../../interop/agents/harnesses/openclaw/docs/agents/harnesses/openclaw/README.md)

<!-- quickstart -->

## Choose a Harness

Stay on [Link Harness](../../../link/docs/agents/harnesses/link/README.md) unless you have a reason to leave. It's the
default, and you can read and change everything it tells your agent. This
command lists every harness and marks the one your agent uses.

```sh
lnk agent harness list
```

### When to Pick Another

If you already use [OpenClaw](../../../../../../interop/agents/harnesses/openclaw/docs/agents/harnesses/openclaw/README.md), [Hermes Agent](../../../../../../interop/agents/harnesses/hermes/docs/agents/harnesses/hermes/README.md), or [DeepSeek Harness](../../../../../../interop/agents/harnesses/deepseek/docs/agents/harnesses/deepseek/README.md),
keep what you know and [bring your agent over](../../../../agent/docs/agents/migrate/README.md).
[Claude Code](../../../../../../interop/agents/harnesses/claude/docs/agents/harnesses/claude/README.md) and [Codex](../../../../../../interop/agents/harnesses/codex/docs/agents/harnesses/codex/README.md) are made for coding, and an agent on Link
Harness can hand them work when they're on the same team. [Mini Harness](../../../mini/docs/agents/harnesses/more/mini/README.md)
is a small one for learning how a harness works. [Compare Harnesses](../../../../../../interop/agents/harnesses/docs/agents/harnesses/adapters/compare.md)
shows which models each one runs and what it can bring along.

### If You Use Claude Code Already

An agent here is separate from the Claude Code you run yourself, and each
keeps its own settings and conversations. It needs an Anthropic API key,
which Anthropic bills by use, because Local Link
[doesn't carry a subscription's login](../../../../../../interop/agents/harnesses/claude/docs/agents/harnesses/claude/decisions.md#why-an-api-key-only).
You can use that same key with Link Harness.

## Switch Harnesses

Your agent keeps its model, files, and connections when you switch, and
Local Link installs the new harness if it needs to. [Switch Harnesses](../../../../agent/docs/agents/harnesses/use/README.md)
says what happens to your conversations and how to go back.

```sh
lnk agent harness set openclaw
```

### Try One on a New Agent

To try a harness without touching the agent you have, make a second agent
on it.

```sh
lnk agent create work --harness hermes
```

## What Local Link Does on Every Harness

Whichever you choose, Local Link installs it, keeps it up to date, and gives
it your model, files, connections, and tools. It runs the harness in a
sandbox and [asks you](../../../../agent/docs/agents/harnesses/use/harness-permissions/README.md#allow-what-a-harness-needs)
before it gets anything more. Every harness here is free, and a hosted
[model](../../../../agent/docs/agents/models/agent/README.md) bills you.

### Check the Sandbox

This command tries, from inside the sandbox, what the harness shouldn't be
able to do, and tells you if any of it works.

```sh
lnk agent harness check
```

## Add a Harness of Your Own

A harness joins Local Link through an [adapter](../../../../../../interop/agents/harnesses/docs/agents/harnesses/adapters/README.md), and you can
write one. [Harness Contracts](../../../portability/contract/docs/agents/harnesses/more/README.md) holds what an adapter has to
answer, including the [Agent Protocol](../../../portability/contract/docs/agents/harnesses/more/agent-protocol.md), the
[Harness Interface](../../../portability/contract/docs/agents/harnesses/more/protocol/README.md), and the
[Agent State Protocol](../../../portability/agent-state-protocol/docs/agents/harnesses/more/agent-state-protocol.md).
