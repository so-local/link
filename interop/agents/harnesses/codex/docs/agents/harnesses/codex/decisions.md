# Decisions

Why `lnk-codex` runs Codex the way it does. Link's own decisions about
harnesses are on its
[Agents Decisions](../../../../../../../../modules/agents/agent/docs/agents/more/decisions.md)
page.

## How does Link talk to Codex?

Over the [Agent Client Protocol (ACP)](https://agentclientprotocol.com),
as it talks to every harness. Codex speaks it through the ACP
organization's adapter, `codex-acp`, which keeps many sessions in one
process; [adapter endpoint](more/runtime.md) is its endpoint, the harness hub relaying
Link's ACP to it over stdio.

## Why Does Codex Never Ask?

Because Link's sandbox guards the machine, and nobody is there to
approve at a prompt. Codex runs with its approvals set to never and its
own sandbox off, which can't nest inside Link's, inside Link's sandbox:
its home and the files folder, and the network through Link's proxy.

## Why Does Codex Get a Separate Folder?

Because `~/.codex` is yours. Codex's settings, sessions and
`AGENTS.md` for the agent are in `~/.lnk/data/harnesses/codex/codex`, so nothing
Link writes reaches the Codex you run yourself, and removing the agent
removes only what's Link's.

## Why an API key only?

Because an API key is a credential Link's secrets and proxy can hold for
it. Signing in with a ChatGPT plan keeps a login in Codex's own files
instead, which Link doesn't carry.

## What Does the Adapter Leave to Codex?

Its coding work: worktrees, diffs and a repository carried from one
machine to another are Codex's own. Its conversations stay in its
folder, carried by [`lnk agent move`](../../../../../../../../modules/agents/agent/docs/agents/move/README.md#move-your-agent-to-the-cloud) but not over the Agent State Protocol (ASP).

## Why separate creation from portability?

Codex's external protocol adapter supplies the conversation interface Link
needs to create and control a managed agent. Its native state inventory
also lets Link copy that agent's files during a machine move. Translating
native history and memory into another harness requires additional
integration beyond those operations. The current declarations and guide
expose that limit without hiding the usable control path.
