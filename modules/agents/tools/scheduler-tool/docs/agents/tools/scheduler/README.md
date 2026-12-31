# Scheduler

> Scheduler Sends Subagents and Timed Messages

**Scheduler lets your agent start subagents, message itself on a schedule, and message its team.** Ask your agent for a briefing at six, a check every hour, or three searches at
once, and [Scheduler Tool Functions](functions.md) shows every function the scheduler's program
serves.

```sh
lnk agent start
lnk agent tool add scheduler
```

Start your agent and add the scheduler tool, which every readymade agent comes with on. Each start
then gives the agent its scheduler.

<!-- tool:works-on -->
## What Scheduler Works On

Scheduler works on subagents, schedules, and messages to teammates. Each conversation sees and
cancels only the work the conversation made, and [`lnk agent task list --all`](task/README.md) shows
every conversation's work from your terminal.

### Schedule a Daily Check In

Ask `Check in with me every weekday at 6 in the evening about my training`. Your agent schedules the
prompt and answers in your chat at each time. Tell your agent your time zone once, so the check
keeps your clock. A recurring schedule [asks you first](#recurring-schedules-ask-first). [Fitness
Coach](../../../../../../../../agents/docs/agents/readymade/fitness-coach.md) is a readymade agent
that already checks in.

```sh
lnk agent create fitness-coach --from fitness-coach
```

### Set a Reminder or a Quiet Watch

Ask `Remind me on Telegram at 2:30 on the 28th to send the invoice`, and the reminder fires once. Or
ask `Check the forecast every morning at 7 and tell me only if it will rain`, and a dry morning
sends nothing. Ask `What do I have scheduled?` to see your jobs, and ask your agent to cancel any
one.

### Delegate Work to Subagents

Ask `Research these three suppliers at once and compare them`. Each subagent works in a conversation
of its own, and your agent answers when all are in. Ask for simple parts to run on a cheaper model
alias. Every subagent [costs a model turn](#what-scheduler-costs).

### Plan Work in Steps

Ask `Plan the change, then build it, then review it, in that order`. Your agent starts all three,
and [each step waits](#steps-after-others) for the one before. Cancelling the first step cancels the
whole chain.

### Hand Work to a Team

Ask one member `Have scout find sources and checker verify them, then give me a summary`. The member
passes the work on and answers once the answers are in. Make the [team](#message-the-team) first
from agents you already have.

```sh
lnk agent team create research --with scout --with writer --with checker
```

<!-- tool:functions -->
## Scheduler Functions

The scheduler's program serves calls of its own, and Link Harness offers them in the shapes models
are trained on: `task__agent`, `task__send`, `task__list`, `task__read`, and `task__stop` for
subagents, as an Agent tool's, and `cron__create`, `cron__delete`, and `cron__list` for schedules,
as CronCreate, CronDelete, and CronList.

### Delegate a Task

[`task`](functions.md#task), offered as `task__agent`, starts a subagent with a `prompt` and a short
`description`, and the subagent's answer comes back to the conversation that started it.
[`message`](functions.md#message) sends a subagent more to do.

### Subagent Details

A subagent's tools, model, steps, and stopping follow rules of their own.

#### Subagent Model and Tools

A subagent is a new conversation that begins now with the `prompt` it's given, and it sees nothing
else of the conversation it came from. It has the same tools, or fewer when `task__agent` names a
list. It runs on the model `task__agent` names, a model or an alias of the specification's
`[model.aliases]`, else on the model its conversation runs on. Your agent can start three subagents,
say so, and answer when all three are in.

#### Steps After Others

`after` is a list of IDs of this conversation's subagents or messages to teammates. The subagent
starts once each of them answered, so a coordinator can plan design, then build, then review. A step
that failed, was stopped or was cancelled cancels what waits on it, and what waits on that. A
subagent's own subagents are its children, and cancelling the subagent cancels them.

#### Messages to a Subagent

A subagent has a task ID as soon as it's made. `task__send` sends a `message` to a subagent this
conversation started by that ID, and its answer comes back here too. A subagent that was cancelled
takes no more messages. `task__read` returns one job whole.

#### Stop a Subagent

A subagent already at work isn't stopped mid-turn by `task__stop`. The turn runs to its end and its
answer still comes, but nothing the subagent started fires again. A subagent that already answered
can be cancelled too, which takes the schedules and subagents it left waiting with it. Your own
[stop](../../../../../../agent/docs/agents/README.md#agents) of a conversation reaches every
subagent under that conversation that hasn't started.

### Schedule a Prompt

[`schedule`](functions.md#schedule), offered as `cron__create`, sends your agent a `prompt` on each
match of its `cron`, or once with `recurring = false`. Its `answer` names where the answer goes:
this chat, a connected service, or nowhere. [`schedules`](functions.md#schedules) and
[`unschedule`](functions.md#unschedule) list and delete schedules alone.

### Schedule Details

A schedule's expression, clock, answer, and scope follow rules of their own.

#### Schedule Expressions

A `cron` is a standard five-field expression, as `0 6 * * 1-5` for six on weekdays. A schedule
recurs on every match until `cron__delete` deletes it. With `recurring = false` the schedule fires
once at the next match and is gone, so a reminder pins its minute, hour, day of the month, and
month, as `30 14 28 2 *` does. Each firing gives your agent the prompt in a conversation of its own,
which sees nothing else of the one that made the schedule. In a `cron`, a day field starting with
`*`, such as `*/2`, narrows the other day field rather than adding to it, as in Vixie cron.

##### Other Intervals

An interval five fields can't keep evenly is `@every` and a number of minutes, hours, days, or
weeks, as `@every 7m`, `@every 2d`, or `@every 3w`. Such a schedule fires that long after it was
made, then that long after each time it was due. In Link Harness, `/cron:create 7m <message>` and
`/loop` write the right form for you.

#### Where an Answer Goes

`answer` names a connected service, such as `telegram`, `discord`, `slack`, or `signal`, or `cli`.
The owner receives the answer in their direct chat there, and a CLI answer waits for an active or
newly opened CLI chat. `here` keeps the current chat and `nowhere` keeps the result private. A
service the agent isn't connected to is refused when the schedule is made, naming where an answer
may go, and the model is offered only those names. The agent's `agent__send` sends at once when no
timer is needed.

##### Teammate's Answer

A teammate's answer to a message from another agent goes back to the agent that sent it, in the call
that sent it while the call waits. When the teammate's turn ends with no answer, the asker is told
instead, "`<teammate>` finished without an answer; ask again or check its files.", naming the
teammate by its agent ID, so it never waits on silence. The notice goes only where an answer would
have gone to an asking agent, and only for a teammate on this machine: a schedule's empty answer
sends nothing, and a teammate on another machine answers with a message of its own.

##### Teammate That Couldn't Answer

When the teammate's model refuses its key, its account can't pay, or its model is gone, the asker is
told at once, with what fixes it, so it can tell its owner. A stopped turn comes back with what it
said until then and says so. Another failure is told at once too, points to the teammate's own log,
and is tried again. A provider's words never go to a teammate, and another owner's is told only that
the agent can't answer.

##### Teammate That Isn't Running

A message to a teammate that's stopped, or stops before it answers, says so within seconds, with the
command its owner starts it with: [`lnk agent start --agent
<name>`](../../../../../../agent/docs/agents/README.md#start-your-agent). The message waits up to a
day for that, and the answer then comes back as a message. A teammate gone to a box or a cloud is
said to be there, and another owner's only to be theirs to start. A teammate that's asleep is woken
by the message.

#### Schedule Time Zone

A `cron` is read on the agent's clock, this machine's time zone unless `[tool.scheduler] zone` names
one. The agent is told its zone, and sees each schedule's next time with its offset.

#### Schedule's Own Zone

A schedule may name a `zone` of its own, an IANA name such as `Europe/Lisbon`, and fires on that
clock, summer time included. An owner's agent passes the owner's zone, so a check in at 08:00 stays
at 08:00 on their clock. A zone this machine has no rules for is refused by name.

#### Daylight Saving

A schedule at a fixed time of day keeps to Vixie cron's rule when the clocks change. A time the
clocks skip, such as 02:30 the night they go forward, fires once, at the moment they jump. A time
they repeat, such as 01:30 the night they go back, fires the first time only. A schedule with `*` in
its minute or hour, such as `*/15 * * * *`, fires by the clock as it reads, so the repeated hour
runs twice.

#### How Often a Schedule Repeats

A recurring schedule fires no more often than `[tool.scheduler] interval`, five minutes in Link's. A
schedule sent once repeats nothing, so the interval never holds it. A `cron` that fires more often,
such as `* * * * *`, is refused when it's made, and nothing is scheduled.

#### Schedules in Other Conversations

A schedule a subagent makes answers the conversation that started the subagent, and goes with the
subagent when it's cancelled, as does what that schedule's turns make. A teammate's conversation, or
a schedule's own, has no chat to answer in, so a schedule made there names its `answer`, and one
that doesn't is refused. A call that names no conversation, as a command left running after its
answer makes, can't make a schedule, which would have no chat to fire in. You make one with [`lnk
agent cron create`](cron/README.md). A schedule is made in the chat that asks for it, as [`lnk agent
chat`](../../../../../../agent/docs/agents/chat/README.md#manage-history) names one.

#### Schedules Alone

`cron__list` and `cron__delete` see schedules alone, as CronList and CronDelete do. They are the
`schedules` and `unschedule` calls, which list no subagent or message and refuse to delete one. A
deleted schedule is gone with what waited on it. A cancelled subagent, in contrast, is still shown
as ended by `task__list`. When Run is also on, `task__list` and `task__stop` take `kind =
"schedule"` to select scheduler jobs.

#### Occurrence Controls

Each firing of a recurring schedule, and of one a specification plans, runs in its own conversation,
and its answer goes where the schedule says. One made to fire once, such as a reminder, fires in the
chat that made it. A specification's schedule that names no chat and no service is the agent's own:
each firing starts a new chat of the owner's, which [`lnk agent chat
list`](../../../../../../agent/docs/agents/chat/README.md#chats-and-messages) lists, and a retry
goes on in it.

#### Retries and Pauses

A retry keeps the firing's identity and its place among your stops. Pausing a schedule holds the
next firing until you resume. A firing at work finishes. Changing a specification's schedule cancels
what the earlier revision left waiting.

### List, Read, or Cancel

[`list`](functions.md#list) shows this conversation's schedules, subagents, and how those that ended
did, [`read`](functions.md#read) gives one job whole, and [`cancel`](functions.md#cancel) cancels
one with its children and what waits on it.

#### Owner's Schedules in Every Chat

The owner's schedules, those made in their chats and those the agent's specification plans, are
listed, read and deleted from every chat of theirs. A deleted one the specification plans stays
written there, and no longer fires. A member's or a stranger's chat sees only its own jobs, and the
owner's never lists theirs. The list's `elsewhere` says what it didn't look in, and [`lnk agent cron
list`](cron/README.md#list-or-delete-schedules) lists every chat's. On an agent that takes shared
chats or is on a team, a call stands no higher than a member's, so its owner's chat lists that
chat's alone.

### Message the Team

[`send`](functions.md#send), offered as `agent__send`, messages a teammate by its name, or every
member by the team's name. The call waits for each answer and gives it back, so a person who asks a
team's lead something a teammate knows gets it in the lead's reply, or why it comes later.

#### Answered by the Reply

A teammate answers a message by its reply in that turn, which goes back by itself. A `send` back to
the teammate whose message the turn answers is refused, saying to put the answer in the reply, so
the two never talk back and forth in each other's conversations while the asker waits.

#### How Long a Call Waits

The call waits as long as the agent's harness waits on a call to Scheduler, less a margin
(`[tool.scheduler] timeout`, or `[tools] timeout`), so the answer comes back before the harness
stops waiting. An answer later than that comes back to the conversation the message was sent from,
as a message from the teammate, never from you. Each answer of a `send` to the whole team says the
teammate's answer, why the message failed, or why it comes back later as a message.

### Scheduler Actions From a Terminal

Delegate or run work with `lnk agent task`, the shared command namespace for Run and Scheduler, in
[Task Actions](task/README.md). Schedule a prompt, and list or delete schedules, with `lnk agent
cron`, in [Cron Actions](cron/README.md). Your own commands start work as your own, never ask, and
aren't held by what you stopped before. Nothing inside a sandbox can pass itself off as you.

<!-- tool:reach -->
## What Scheduler Reaches

Scheduler reaches the agent's own jobs, kept in the agent's own folder, and what you stopped,
through a route that answers only for that agent. It messages only the members of the agent's teams,
each of whose bridges takes a message only from an agent that shares a team. A subagent gets the
tools of the turn that started it, or fewer, and the standing of the message it answers. A [confined
scheduler](more/stopped-work.md#confined-providers) reaches no internet, and makes no subagent or
message while the route that says what you stopped doesn't answer.

### Who a Message May Reach

Scheduler sends only to the members of the agent's teams, as their files say. Every message and
every answer is a hop, so two members answering each other stop at the [cap on
hops](#when-a-chain-stops). A teammate may still refuse a message, past its own cap a day, or once
its chat has had as many agents' messages as its hops since a person last spoke there. Such a
refusal is final. The message is never tried again, and your agent is told why in the conversation
it sent from, as the teammate's answer would come.

### When a Chain Stops

**A chain starts at a person's message, so their next message starts a new one.** Past the cap,
`send` refuses, and tells the agent to give its owner what it has so far. It also says that their
next message, or a higher `[tool.scheduler] hops`, lets the work go on.

<!-- tool:asking -->
## When Scheduler Asks

`list`, `read`, and `schedules` only read, and the others change jobs. `[tool.scheduler] ask = true`
makes every call that writes ask, and a question waits as long as `[connections] ask_wait` says, ten
minutes in Link's specification. Such questions appear in [`lnk sandbox question
list`](../../../../../../../security/sandbox/docs/tooling/sandbox/tools/questions/README.md#answer-what-a-sandbox-asks).
A message from a schedule or a subagent is never taken for yours, and your agent is told who's
speaking.

### Recurring Schedules Ask First

A recurring schedule runs on its own, again and again, so `cron__create` waits for you to allow it
unless it says `recurring = false`. A one off reminder never asks. `[tool.scheduler] recurring =
"allow"` lets recurring schedules through, and [Decisions](more/decisions.md) says why they ask.

### Let Recurring Schedules Through

A recurring schedule can queue a question even when the agent runs in the background or you use
[`lnk agent chat send`](../../../../../../agent/docs/agents/chat/README.md#send-one-message-from-a-script). Answer
its code with [`lnk sandbox answer <code>
yes`](../../../../../../../security/sandbox/docs/tooling/sandbox/tools/questions/README.md#answer-what-a-sandbox-asks)
or `no`. The call waits, and an expired or refused question creates no schedule. To allow future
recurring schedules for an agent, keep that in its specification with the command below.

```sh
lnk agent start --agent hacker --tool.scheduler.recurring allow
```

#### Agents With Recurring Schedules Allowed

Only you, or an agent with [Link MCP](../../../../../mcp/docs/agents/tools/mcp/README.md), let its
schedules through. Fitness Coach, Hacker, Newsroom's editor, Personal Assistant, and Personal
Finance set `recurring = "allow"` in the specifications their archives hold, and
`--tool.scheduler.recurring ask` makes theirs ask again.

<!-- tool:runs -->
## How Scheduler Runs

Each call answers at once, and the work it starts runs later: the agent's bridge fires each job when
it's due, and a subagent's or a schedule's answer comes back as a new message. A firing past 30
minutes is given up. [How a Tool Call
Runs](../../../../../docs/agents/tools/calls.md#work-that-outlives-a-turn) follows that work.

### Failed Firings

A restart loses no job. A failed firing is tried again one, two, four, eight, and sixteen minutes
later, and then given up, as is one a restart cuts off each time. One the bridge refuses is never
tried again. A recurring schedule goes on at its next time, and a subagent's or a teammate's message
is kept as failed, but [one to a stopped teammate waits](#teammate-that-isnt-running).

#### When a Run Is Given Up

The conversation that sent a subagent's or a teammate's message that failed is told why, as a
message from it. It's told too once the answer is later than `[tool.scheduler] firing`. An answer
that comes after that still goes back.

#### When a Schedule Is Given Up

You're told where its answer would have gone, or in one of your direct chats where that's nowhere
you'd read it. A schedule that gives no answer within `[tool.scheduler] firing` is given up too. One
that repeats tells you of another failure only once it has worked again.

#### Answers That Can't Be Sent

An answer whose chat can't be reached is kept, and sent once it can be. If the bridge ends just
after, you may still be told that firing isn't known to have finished.

#### Firings Cut Off Midway

A firing cut off once your agent may have acted, as by a crash after a tool call, never runs again,
so nothing is paid twice. It says so where its answer goes, a subagent's in the conversation that
started it.

### Work You Stopped

Before a job starts, Scheduler looks at what you stopped, paused, archived, or deleted, in the job's
own conversation and in each one above it. A stopped job ends without starting, and `task__list`
says why. A paused or archived one waits as it is, spends no try, and starts once you resume.
Deleting a conversation ends its jobs with it.

### Schedules That Wait

A schedule waits, and is looked at each hour, while this machine has no rules for its zone, which
the bridge's log says. One whose answer goes to a chat you disconnected, or to someone you no longer
let in, waits too, so nothing is spent on it. You're told of that once, in your direct chat with the
agent or at your next [`lnk agent
chat`](../../../../../../agent/docs/agents/chat/README.md#manage-history).

### When Schedules Stop Running

Where the bridge can't run an agent's schedules, it tries again each minute. After 10 minutes it
tells you once, in your direct chat with the agent or at your next [`lnk agent chat`](../../../../../../agent/docs/agents/chat/README.md#manage-history), and once more
when they run. Its log says why. A full disk keeps the message back until there's room.

### Firings Missed While Asleep

A computer asleep through a firing fires it once on waking, or skips it, as `[tool.scheduler] late`
says. A recurring job never fires once for every time it missed. `late = "skip"` skips only
schedules, so a subagent waiting on others, a message to a teammate, and its answer still fire.

### Drivers

One bridge, the background service that carries the agent's connections and starts again with your
computer, fires each job when it's due. `[tool.scheduler] driver` set to `cron` or `address` wakes
the agent [only when needed](more/drivers.md) instead, so nothing runs between firings.

### Quiet Conversation Compaction

The harness, never the model, wakes the agent once a chat on Telegram, Slack, Discord, or Signal has
been quiet for 55 minutes in Link's settings, so [the conversation
compacts](../../../../../../harnesses/link/docs/agents/harnesses/link/conversations.md#after-a-quiet-hour).
The job counts toward none of the day's messages.

<!-- tool:cost -->
## What Scheduler Costs

Scheduler costs nothing of its own, but every subagent and every firing is a turn of your agent's
model, billed as any turn is. The day's cap and the caps on subagents bound how much that work
spends.

<!-- tool:settings -->
## Scheduler Settings

`[tool.scheduler]` in the agent's specification holds `per_day`, 100 messages, `subagents`, 10 at
once, `hops`, 8 deep, `interval`, 5 minutes between a recurring schedule's firings, `firing`,
`late`, `zone`, `ask`, `recurring`, and `driver`. The [Agent
Specification](../../../../../../agent/docs/config/specs/agent.md#tool) describes each key.
`[tool.scheduler] enabled = false` turns Scheduler off, as [`lnk agent tool remove
scheduler`](../../../../../../agent/docs/agents/README.md#tools) does.

### Daily Cap

The cap counts schedules' messages and messages between teammates, in the day of the agent's time
zone. Past it, the tool says so and none of those fire: a job due once waits for the next day, and a
recurring one for its first time then. The cap bounds how many messages agents send each other. A
subagent's work and a conversation's compaction are outside it, so a busy schedule never stops
delegation. How many subagents run at once and how deep a chain goes bound them.

<!-- tool:limits -->
## Scheduler Limits

Scheduler bounds its jobs, their firings, and what it keeps of an ended job.

<!-- inventory:tool-limits:scheduler:start -->

[`src/limits.toml`](../../../../src/limits.toml) holds Scheduler's fixed values.

- A job's message.
  - `text_max = 16384`: The longest message a job sends, in bytes.
  - `listed_text_max = 200`: The most of a job's message `list` shows, in characters, then an ellipsis where it's cut: `read` gives it whole.
  - `description_max = 200`: The longest description a subagent is given, in bytes: a few words.
  - `jobs_max = 1000`: The most jobs an agent keeps waiting: one past it isn't sent.
  - `after_max = 32`: The most jobs one subagent may wait on.
  - `list_max = 100`: The most jobs `list` gives, the soonest first: the rest are counted.
- A firing.
  - `late_after_secs = 120`: How late a firing may be before it's a missed one, in seconds: the runner looks at least once a minute, so later means it wasn't running.
  - `retries = 5`: How many times a failed firing is tried again, a minute after, then two, four, eight and sixteen: half an hour, a laptop finding its network on waking. Then it's given up, and the runner says so.
  - `retry_after_secs = 60`: The wait before a failed firing's first try again, in seconds, doubled each time.
  - `ask_again_secs = 1`: The wait before a firing its harness says it can't tell yet was made is asked again, in seconds: no failed try.
  - `held_look_secs = 5`: The wait before a job its owner's stops hold is looked at again, in seconds, by a runner that stays.
  - `held_wake_secs = 300`: The same on a machine that runs the agent only while it answers, which each look wakes, in seconds.
  - `unheard_look_secs = 3600`: The wait before a job its bridge holds, since nobody would hear its answer, is asked again, in seconds: each ask wakes a machine that runs only while its agent answers.
  - `unreached_first_secs = 5`: The wait before a message to a teammate that isn't running is first asked again, in seconds, before its sender is told: one restarting is up by then.
  - `unreached_look_secs = 15`: The wait before a message to a teammate that isn't running is asked again, in seconds: no failed try, so it's had soon after a start.
  - `unreached_most_secs = 86400`: How long a message waits for a teammate that isn't running, in seconds: a day. Then it's given up, and whoever sent it is told.
  - `unknown_time_retry_secs = 3600`: How long a recurring schedule whose next time can't be worked out (its zone isn't on this machine) waits before it's tried again, in seconds.
- An ended job.
  - `ended_keep_secs = 604800`: How long an ended job is kept, with its outcome, for the jobs that wait on it and whoever reads it, in seconds: a week, the newest `ended_max` at most.
  - `ended_max = 256`: The most ended jobs kept: past it, the longest ended go first.
  - `result_max = 524288`: The most of an ended job's answer kept, in bytes. One past it ends by saying it was cut.
- A message to a teammate.
  - `send_wait_secs = 240`: How long a message to a teammate waits for its answer, in seconds, when serve's --wait says nothing: the call gives the answer back, so the asker answers with it in the same turn. Past it, the answer comes back as a message from the teammate.
  - `send_look_ms = 200`: How often a waiting message looks whether its answer came, in milliseconds.
  - `send_settle_ms = 5000`: How long a waiting message, past its wait, still waits for an answer the runner has already taken for it to be kept, in milliseconds.
- The runner.
  - `look_every_ms = 1000`: How often the runner looks whether the jobs changed, in milliseconds: a job set for now fires within this.
  - `look_at_most_secs = 60`: The longest the runner sleeps between two looks at every job, in seconds.

<!-- inventory:tool-limits:scheduler:end -->

<!-- tool:where -->
## Where Scheduler Works

Scheduler works in any harness that reads who a message is from, as Link Harness, OpenClaw, Hermes
Agent, and DeepSeek Harness do, on Linux and macOS. OpenClaw and Hermes Agent [answer one
conversation at a
time](../../../../../../../../interop/agents/harnesses/docs/agents/harnesses/adapters/compare.md#tools-that-need-the-conversation),
so a schedule or a subagent there waits its turn. Local Link turns off a harness's own scheduler so
no job fires twice.

<!-- tool:keeps -->
## What Scheduler Keeps

Scheduler keeps its jobs in the agent's data, `~/.lnk/data/agents/<agent>/schedule`, with its locks,
so a restart or a move of the agent loses nothing. No person reads them: the agent's specification
sets each schedule, and [`lnk agent`](../../../../../../agent/docs/agents/README.md#agents) commands
show them. [Agent Files](../../../../../../agent/docs/agents/state/files.md#memory-and-tools) lists
what else it keeps, and [Scheduler Internals](more/README.md) says how jobs run.

<!-- docs-tree:start -->

## Docs

### Pages

- [Task Actions](task/README.md): Use `lnk agent task` to delegate work or run a command through an agent’s enabled providers
- [Cron Actions](cron/README.md): Use `lnk agent cron` to schedule a prompt for an agent from your terminal, and to list or delete its schedules

### References

- [Scheduler Tool Functions](functions.md): Every function the `scheduler-tool` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them

### More

- [Scheduler Internals](more/README.md): Inspect the scheduler’s launch contract, durable runner, and delegation boundaries

<!-- docs-tree:end -->
