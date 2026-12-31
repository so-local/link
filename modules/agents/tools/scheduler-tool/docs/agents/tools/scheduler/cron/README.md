# Cron Actions

Use `lnk agent cron` to schedule a prompt for an agent from your terminal, and to list or delete its schedules. These terminal actions use the same `cron` namespace as the agent’s scheduler tool and keep the tool's grants and limits.

## Supply a Request

Pass the action’s JSON arguments in a file with `--request <file>`, or on standard input. `--agent work` selects another agent, and `--json` requests machine-readable output. A schedule belongs to a conversation, which the JSON request names with a `thread`, such as `"thread": "telegram:123456789"`. A request that names none is refused. Its `zone`, such as `"zone": "Europe/Lisbon"`, is the time zone the cron is read in, and `next` in the list is shown in it, as [Schedule Time Zone](../README.md#schedule-time-zone) explains. Turning the scheduler on is a separate step in [Scheduler](../README.md).

## Without the Scheduler Tool

Without the scheduler tool, each `lnk agent cron` action is refused saying the tool is off, and names [`lnk agent tool add scheduler`](../../../../../../../agent/docs/agents/README.md#tools). Once added, the tool comes with the agent's next start, and until then the refusal names [`lnk agent restart`](../../../../../../../agent/docs/agents/start/README.md#stop-and-restart).

## Schedule a Prompt

`lnk agent cron create` schedules a prompt by a cron, recurring or once. In Link Harness, `/cron:create` accepts the same JSON request in the current chat, and `/loop` is its alias. Read about the cron's clock, limits, conversation ownership, and answer destinations in [Scheduler](../README.md).

## List or Delete Schedules

`lnk agent cron list` lists the agent's schedules, every chat's when its request names no `thread`, each with the chat it belongs to, and that chat's alone when it names one. Each says when it fires in `cron` (its expression, `@every` an interval, or `once`), the time zone in `zone`, and its next time on that zone's clock. `lnk agent cron delete` deletes one by its ID. In Link Harness, `/cron:list` and `/cron:delete` invoke these operations in the current chat. Read or stop a firing's work with `lnk agent task`, described in [Task Actions](../task/README.md).
