# Scheduler Internals

> Scheduler Contracts and Runtime Details

Inspect the scheduler’s launch contract, durable runner, and delegation
boundaries. [Developing](developing.md) traces the processes and storage,
[Drivers the Machine Wakes](drivers.md) what runs between firings,
the [contract](../../../../../contract/docs/agents/tools/scheduler/more/contract.md)
defines launch inputs, and [Decisions](decisions.md) explains why work
uses durable jobs scoped to a conversation.
[Stopped Work](stopped-work.md) explains how a job is held against what its
owner stopped, and what its firing tells the harness.

<!-- docs-tree:start -->

## Docs

### Pages

- [Stopped Work](stopped-work.md): Before a job starts, the scheduler asks what its owner stopped
- [Drivers the Machine Wakes](drivers.md): Two of the runner's drivers keep nothing running between firings: the machine an agent sleeps on wakes one, and its calendar the other

### More

- [Developing](developing.md): `lnk-scheduler-tool` is Link Scheduler: subagents and schedules for any harness that reads who a message is from
- [Scheduler Decisions](decisions.md): Why delegated tasks use the scheduler’s durable jobs, conversation scope, and cancellation rules

<!-- docs-tree:end -->
