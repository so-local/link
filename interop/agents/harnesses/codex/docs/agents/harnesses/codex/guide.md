# Codex Guide

Run Codex with an OpenAI or OpenRouter API key, or a compatible local Responses API runtime. Link supplies the coding agent’s settings and connects each chat to a separate Agent Client Protocol (ACP) session.

```sh
lnk agent start --model.default openai/gpt-6.1-sol
lnk agent harness set codex
lnk agent connect telegram
```

## Use a model

It uses the model your agent has: an OpenAI or OpenRouter model with
your API key, or a model on your computer whose runtime answers the
Responses API, as Ollama does. It takes no model from another hosted
provider.

## Talk to Codex

It speaks no connection itself, so Link carries Telegram, Slack, Discord
and Signal to it, as it does for Link Harness. Each chat is a Codex
session of its own, behind an endpoint of this adapter's.

## What Link does

Link gives codex its own runtime settings and carries each chat through the adapter endpoint. The [runtime reference](more/runtime.md) explains installation, native configuration, and the process lifecycle.

## Create a Fresh Agent

Start a separate managed agent to use Codex's native tools with Link's
model configuration, files, and connections. The installed agent has its
own sessions and configuration. [Harness Adapters](../../../../../docs/agents/harnesses/adapters/README.md)
separates this route from adopting an installation you already use.

```sh
lnk agent create work --harness codex
```

## Join a Team

Put a Codex agent on a team with a Link Harness agent, so the Link agent
hands it work and brings the answer back to your chat. The Link agent
sends it a message with its scheduler, and Codex's answer comes back in
that message's call. Codex reads its team in Link's block of its
`AGENTS.md`: its own name, each teammate's name and agent ID, and the team's
folder by its path on disk. [Create a Team](../../../../../../../../modules/agents/agent/docs/agents/team/README.md) explains teams.

```sh
lnk agent create writer --harness codex
lnk agent team create research --with scout --with writer --lead scout --write .
```

## Switch to and from Codex

[`lnk agent harness set codex`](../../../../../../../../modules/agents/agent/docs/agents/harnesses/use/README.md#switch-in-one-command) switches an agent to it, and another `lnk agent
harness set` back. It carries no conversations over the Agent State Protocol (ASP), so a switch names
its conversations as left behind, in Link's folder as they were.

### Existing Installations

[`lnk agent migrate`](../../../../../../../../modules/agents/agent/docs/agents/README.md#migrate-your-agent)
does not adopt a standalone Codex installation. Your personal
`~/.codex` is separate from Link's managed files. Agent instructions
and tools are configured here, but native history and memory are not
portable mappings for switching to another harness.

### Machine Moves

Codex's adapter declares its managed native folder for
[`lnk agent move`](../../../../../../../../modules/agents/agent/docs/agents/move/README.md#move-your-agent-to-the-cloud),
alongside the agent's shared files. Copying that state permits the
same runtime's data to travel, independently of foreign-history import.
Complete reconstruction of external worktrees, checkpoints, and other
coding resources outside that inventory is not provided. The
[Agent Protocol](../../../../../../../../modules/agents/harnesses/portability/contract/docs/agents/harnesses/more/agent-protocol.md)
relates native state to portable transfer.

## Inspect Adapter Records

Keep Codex’s saved session bindings with its native conversation
data when diagnosing a failed resume. The [adapter records](more/runtime.md#files-codex-keeps)
identify that binding and its private credential file.

## More About Codex

Read [Decisions](decisions.md) for the codex adapter’s design, [Security](security.md) for its execution and credential limits, and [Troubleshooting](troubleshooting.md) for recovery. Compare its model and state support with [other harnesses](../../../../../docs/agents/harnesses/adapters/compare.md).

## Work on the Adapter

[Developing](more/developing.md) gives the codex adapter’s local build checks and license. [Troubleshooting](troubleshooting.md) helps recover its running process.
