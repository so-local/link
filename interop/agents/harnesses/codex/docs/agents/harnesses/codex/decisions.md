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

## Why Does Link's Sandbox Replace Codex's?

Because Link guards every harness the same way, so an agent is as safe
on Codex as on any other harness, and one sandbox at a time is all a
machine can run. A Mac's Seatbelt sandbox can't start inside another, so
Codex's own sandbox can't run inside Link's. Link turns Codex's off and
runs it in Link's, the sandbox Link builds and tests for every harness,
which bounds its home, the files folder, and the network through Link's
proxy. With [`lnk agent start --no-sandbox`](../../../../../../../../modules/agents/agent/docs/agents/README.md#start-your-agent), Link's sandbox is off, so
Codex's own comes back on for every command it runs.

## Why Does Codex Never Ask?

Because nobody is there to approve at a prompt, and a sandbox, not a
prompt, is what bounds it. `codex-acp` sets each turn's sandbox and
approvals from its session's mode, whatever `config.toml` says, so Link
starts every session in the mode its sandbox needs. In Link's sandbox
that is full access, never asking. In its own sandbox no mode pairs the
sandbox with never asking, and Link answers yes to every ask, so Link
picks the mode whose asks go to Codex's own reviewer instead, which
keeps the sandbox the boundary.

## Why Does Codex Get a Separate Folder?

Because `~/.codex` is yours. Codex's settings, sessions and
`AGENTS.md` for the agent are in `~/.lnk/data/harnesses/codex/codex`, so nothing
Link writes reaches the Codex you run yourself, and removing the agent
removes only what's Link's.

## Why an API key only?

Because an API key is a credential Link's secrets and proxy can hold for
it. Signing in with a ChatGPT plan keeps a login in Codex's own files
instead, which Link doesn't carry. Such a login sends no prompt: Codex's
model provider is Link's address, with its own key.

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
