# Stopped Work

Before a job starts, the scheduler asks what its owner stopped. The
answer comes from the agent's
[stops](../../../../../../../../../packages/interactions/docs/more/libraries/interactions/interactions/stops.md),
where every stop has a number and holds work of a lower one.

## Job Files

`schedule/jobs/<id>.json` holds a job in its `spec`, and these are the fields a stop is
told by. `number` is the number of the turn whose call made the job.
`owners` says that turn answered the owner. `made` names the call, by its
conversation and its own name there, and the job itself. It's left out
when a harness names no call, and for the owner's own command, which no
log holds. `firing` is the number of a schedule's firing
that's due, taken once as it comes due.

<!-- json: link_scheduler_tool::Job -->
```json
{"id": "aaaaaaaaaaa1", "kind": "task", "thread": "task-aaaaaaaaaaa1",
 "text": "Draft it.", "answer": {"thread": "telegram:42"},
 "number": 7, "owners": true, "standing": "owner",
 "made": {"thread": "telegram:42", "call": "12", "job": "aaaaaaaaaaa1"},
 "due": 1767225600, "created": 1767225600, "hops": 1, "tries": 0}
```

## Where the Scheduler Looks

The runner looks at the conversation the job goes to and at each one above
it: the subagent that started it, the one that started that, and the
conversation they all began in. A recurring schedule is looked at in its
own conversation, `schedule-<id>`, and one that fires once in the
conversation that made it. One number serves the whole chain, since a
chain stays within one agent. A teammate's message starts work there under
the teammate's own number.

## What Each Answer Does

Each look at a conversation gives one of these answers.

| Answer | What becomes of the job |
|---|---|
| Nothing holds it | It starts |
| Stopped | It ends unstarted, and says so |
| Paused, archived, being deleted, or lost | It waits, which is no failed try |
| A number never given | It alone is refused, and the owner's chat is told which |

## What a Firing Tells the Harness

A firing carries `number` and `made` beside its message. The bridge that
hands it to the harness adds what holds in its conversation, read at that
moment. `made` goes only with what a call made, never with
a teammate's answer. A harness that keeps a log of its own finds the call
`made.call` in the log of `made.thread`, and starts nothing whose job that
call's result doesn't name.

<!-- json: link_connection_contract::Firing -->
```json
{"thread": "task-aaaaaaaaaaa1", "from": "task:aaaaaaaaaaa1",
 "text": "Draft it.", "answer": {"thread": "telegram:42"},
 "parent": "telegram:42", "delivery": "job:aaaaaaaaaaa1:1767225600", "hops": 1,
 "standing": "owner", "number": 7,
 "made": {"thread": "telegram:42", "call": "12", "job": "aaaaaaaaaaa1"}}
```

## What the Harness May Answer

A harness may start nothing and say why, in `not_started`. `not_yet` asks
again a second later. `never_made` ends the job unstarted. `held` does as
the scheduler's own look would. None of these is a failed try, and none
spends one of the day's messages. A harness that never answers so is never
waited for.

## Numbers of Other Messages

A teammate's message and a webhook's take the agent's number as they're
received, whatever they say, and a subagent's answer goes back under the
number the subagent had. A background command's ending keeps the number of
the turn that started the command.

## Deleted Conversations

`Store::delete_tasks` ends the jobs of each conversation being deleted,
and of each whose log is already erased. It ends those made before the
deletion, with all they started, and keeps none of them. A schedule from
the agent's specification stays, since the specification still sets it.

## Two Writes

A job moves between folders before anything is written about it, and its
old copy goes last. A runner cut off in between leaves a job in
`schedule/firing/<id>.ending`. At the next start, one kept as ended or waiting again
is finished and never fires twice, and any other waits again under the same
`delivery` and number.

## Confined Providers

A sandboxed agent's scheduler is started by the hidden `lnk-agent
scheduler-serve`, given the agent's name and a snapshot of its command. The
launcher works out the program, state, caps, teams, and floor again from
the current settings, and refuses a command that differs. It gives the
provider one route, `LNK_WORK_URL`, kept in no saved definition and no
argument. The provider writes only its state and reads only its program.
