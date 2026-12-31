# Task Actions

Use `lnk agent task` to delegate work or run a command through an agent’s enabled providers. These terminal actions use the same `task` namespace as the agent’s tools and retain each provider’s grants and limits.

## Supply a Request

Pass the action’s JSON arguments in a file with `--request <file>`, or on standard input. `--agent work` selects another agent, and `--json` requests machine-readable output. Conversation-scoped work also needs its `thread` in the JSON request, such as `"thread": "chat:k7m2p9q4r8s3"`. A terminal action has no ambient chat. Enabling a provider is a separate step in [Scheduler](../README.md) or [Run](../../../../../../run-tool/docs/agents/tools/run/README.md).

## Delegate Work

`lnk agent task agent` starts a delegated task. In Link Harness, `/task:agent` accepts the corresponding JSON request in
the current chat. Read about delegated work's limits, conversation ownership, and answer destinations in [Scheduler](../README.md). To schedule a prompt instead, use `lnk agent cron`, described in [Cron Actions](../cron/README.md).

## Run Commands

`lnk agent task run` runs a shell command and waits for the command to finish. With `run_in_background` in the request, the command starts in the background instead. Shell, filesystem, network, timeout, and background-lifetime behavior belong to [Run](../../../../../../run-tool/docs/agents/tools/run/README.md).

## Inspect or Stop Work

In Link Harness, `/task:list`, `/task:read`, and `/task:stop` invoke these
operations in the current chat. `lnk agent task list`, `lnk agent task read`, and `lnk agent task stop` inspect or stop work from the current conversation. When both providers are available, `kind = "run"` selects command work and `kind = "schedule"` selects scheduler work. A combined list can include both. Reading or stopping an ambiguous identifier requires the kind.

### With Only One of the Two

Each part of `task` goes with its own tool. With Run on and Scheduler off,
`lnk agent task run` works, the others see commands alone, and `lnk agent
task agent` is refused. With Scheduler on and Run off, `lnk agent task run`
is refused, and the others still list, read and stop commands started
before.

### Every Conversation's Work

`lnk agent task list --all` lists every conversation's scheduled work, subagents and background commands, which only your command line may ask for. So does `lnk agent task list` when its request names no conversation, as a command typed in your terminal names none.
