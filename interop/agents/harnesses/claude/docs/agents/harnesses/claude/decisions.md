# Decisions

Why `lnk-claude` runs Claude Code the way it does. Link's own decisions
about harnesses are on its
[Agents Decisions](../../../../../../../../modules/agents/agent/docs/agents/more/decisions.md)
page.

## How does Link talk to Claude Code?

Over the [Agent Client Protocol (ACP)](https://agentclientprotocol.com),
as it talks to every harness. Claude Code speaks it through the ACP
organization's adapter, `claude-agent-acp`, which keeps many sessions
in one process; [adapter endpoint](more/runtime.md) is its endpoint, the harness hub
relaying Link's ACP to it over stdio.

## Why Does Link's Sandbox Replace Claude Code's?

Because Link guards every harness the same way, so an agent is as safe
on Claude Code as on any other harness, and one sandbox at a time is
all a machine can run. A Mac's Seatbelt sandbox can't start inside
another, so Claude Code's own sandbox can't run inside Link's. Link
turns Claude Code's off and runs it in Link's, the sandbox Link builds
and tests for every harness, which bounds its home, the files folder,
and the network through Link's proxy. With `lnk agent start
--no-sandbox`, Link's sandbox is off, so Claude Code's own comes back on
for every command it runs.

## Why Does Claude Code Never Ask?

Because nobody is there to approve at a prompt, and a sandbox, not a
prompt, is what bounds it. In Link's sandbox Claude Code runs in its
mode that bypasses its permission prompts, which it refuses as root
unless told it runs in a sandbox, and Link tells it so. In its own
sandbox it runs in its `acceptEdits` mode, which it takes as root too:
its sandbox runs each command without asking and refuses any host
nobody listed, and Link answers yes to the rest, as it does for every
harness.

## Why Does Claude Code Get a Separate Folder?

Because `~/.claude` is yours. Claude Code's settings, sessions and
`CLAUDE.md` for the agent are in `~/.lnk/data/harnesses/claude/claude`, so nothing
Link writes reaches the Claude Code you run yourself, and removing the
agent removes only what's Link's.

## Why an API key only?

Because an API key is a credential Link's secrets and proxy can hold for
it. Signing in with a subscription keeps a login in Claude Code's own
files instead, which Link doesn't carry. Such a login still sends its
model requests to the address Link sets, where Link's proxy judges them.

## What Does the Adapter Leave to Claude Code?

Its coding work: worktrees, diffs and a repository carried from one
machine to another are Claude Code's own. Its conversations and memory
stay in its folder, carried by [`lnk agent move`](../../../../../../../../modules/agents/agent/docs/agents/move/README.md#move-your-agent-to-the-cloud) but not over the Agent State Protocol (ASP).

## Who Runs Scheduled Jobs?

Link's scheduler, as for every harness, so a schedule's message reaches
Claude Code as the schedule's and the answer goes where the schedule says.
Claude Code's own scheduled jobs are off (`CLAUDE_CODE_DISABLE_CRON=1`),
in its settings and for each conversation, since their answers would reach
no chat. You make schedules with
[`lnk agent cron create`](../../../../../../../../modules/agents/tools/scheduler-tool/docs/agents/tools/scheduler/cron/README.md#schedule-a-prompt),
and the agent makes its own with Link's scheduler.

## Why is control available before conversation transfer?

The external protocol adapter already supplies Claude Code's live sessions
and prompts. Link joins those operations to installation, configuration,
lifecycle, and the agent's granted tools. Portable conversation restoration
additionally needs a native mapping that this adapter does not
implement. The guide names this boundary, so fresh creation and control
remain useful with their delivered capabilities.
