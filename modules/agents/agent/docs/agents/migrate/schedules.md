# Native Schedules

**Keep your agent's schedules when you [migrate the agent](README.md) to Local Link.**
You agree to each schedule first.

## Agree to Each One

OpenClaw and Hermes schedules become entries in the agent's own
specification once you agree to them. `migrate` shows each job with its
timing, its destination and its whole message, and asks, since each one
sends your agent that message in your name. With no terminal, or with
`--yes`, it brings none and says so: run `lnk agent migrate --from <harness>`
again in a terminal, and it offers those your agent doesn't have. It names every job that cannot be
carried, with its reason.

## Review Schedules That Changed

A schedule you change between the plan and its step isn't brought in.
`migrate` names it, and the original install still has it.

## Scheduler Turned On

An agent's [scheduler tool](../../../../tools/scheduler-tool/docs/agents/tools/scheduler/README.md) is off until its specification turns it on.
Bringing a schedule in turns it on and says so, or the job would never run.
The agent can use the tool too, and the question says so before you answer:
it can start subagents and set one-time messages without asking you, while a
recurring schedule it makes asks first. `lnk agent tool remove scheduler`
turns the tool off, and your schedules with it.
A start warns where a specification has schedules and the tool is off.

## What a Carried Schedule Keeps

Cron schedules retain their explicit time zones. Intervals retain their phase
rather than restarting the interval when you switch harnesses.
Malformed native state is refused rather than treated as an empty list,
and unsupported execution options, destinations, and timing appear as
named omissions.

## Bring a Schedule Later

A schedule you didn't agree to stays in the harness's own copy under Local
Link, which fires nothing from it. `lnk agent harness set link`, in a
terminal and without `--yes`, asks about it again.

## Keep One Firing Owner

Import is one way. Local Link records each native identity before
clearing only the managed copy's cron source, then activates its own
scheduler. The original installation keeps its jobs, so keep its service
stopped while the managed agent runs. The complete native records remain
in the managed home's `.lnk/schedule-imports/` archive after handoff.
