# Claude Code Guide

Run Claude Code with an Anthropic API key or a compatible local model, then connect it to your chats. Link supplies a dedicated settings folder and an Agent Client Protocol (ACP) endpoint for each agent.

```sh
lnk agent start --model.default anthropic/claude-sonnet-5-5
lnk agent harness set claude
lnk agent connect telegram
```

## Use a model

It uses the model your agent has: an Anthropic model with your API key,
or a model on your computer whose runtime answers Anthropic's API, as
Ollama does. It takes no model from another hosted provider.

## Talk to Claude Code

It speaks no connection itself, so Link carries Telegram, Slack, Discord
and Signal to it, as it does for Link Harness. Each chat is a Claude
Code session of its own, behind an endpoint of this adapter's.

## What Link does

Link gives claude its own runtime settings and carries each chat through the adapter endpoint. The [runtime reference](more/runtime.md) explains installation, native configuration, and the process lifecycle.

## Create a Fresh Agent

Create a separate agent when you want Claude Code's native tools and
coding behavior managed by Link. This installs a managed runtime and
does not adopt your existing standalone sessions. [Harness Adapters](../../../../../docs/agents/harnesses/adapters/README.md)
explains the difference between fresh creation, control, and transfer.

```sh
lnk agent create work --harness claude
```

## Join a Team

Put a Claude Code agent on a team with a Link Harness agent, so the Link agent
hands it work and brings the answer back to your chat. The Link agent
sends it a message with its scheduler, and Claude Code's answer comes back in
that message's call. Claude Code reads its team in Link's block of its
`CLAUDE.md`: its own name, each teammate's name and agent ID, and the team's
folder by its path on disk. [Create a Team](../../../../../../../../modules/agents/agent/docs/agents/team/README.md) explains teams.

```sh
lnk agent create writer --harness claude
lnk agent team create research --with scout --with writer --lead scout --write .
```

## Switch to and from Claude Code

[`lnk agent harness set claude`](../../../../../../../../modules/agents/agent/docs/agents/harnesses/use/README.md#switch-in-one-command) switches an agent to it, and another `lnk agent
harness set` back. It carries no conversations over the Agent State Protocol (ASP), so a switch names
its conversations as left behind, in Link's folder as they were.

### Existing Installations

Claude Code is not a source for [`lnk agent migrate`](../../../../../../../../modules/agents/agent/docs/agents/README.md#migrate-your-agent).
Your standalone `~/.claude` remains separate from this managed home.
Link supplies the agent's instructions and granted tools, while
native conversation and memory transfer between harnesses is unsupported.

### Machine Moves

[`lnk agent move`](../../../../../../../../modules/agents/agent/docs/agents/move/README.md#move-your-agent-to-the-cloud)
copies the adapter-declared native home and the agent's shared files.
That existing file-transfer path is distinct from portable import
into another harness. It does not reconstruct external coding resources
such as worktrees or native checkpoints outside the declared state.
The [Agent Protocol](../../../../../../../../modules/agents/harnesses/portability/contract/docs/agents/harnesses/more/agent-protocol.md)
explains these boundaries.

## Inspect Adapter Records

Keep Claude Code’s saved session bindings with its native conversation
data when diagnosing a failed resume. The [adapter records](more/runtime.md#files-claude-code-keeps)
identify that binding and its private credential file.

## More About Claude Code

Read [Decisions](decisions.md) for the claude adapter’s design, [Security](security.md) for its execution and credential limits, and [Troubleshooting](troubleshooting.md) for recovery. Compare its model and state support with [other harnesses](../../../../../docs/agents/harnesses/adapters/compare.md).

## Work on the Adapter

[Developing](more/developing.md) gives the claude adapter’s local build checks and license. [Troubleshooting](troubleshooting.md) helps recover its running process.
