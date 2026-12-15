# Scheduler

> Scheduler Sends Subagents and Timed Messages

**Your agent can start subagents, schedule messages to itself, and
message the rest of its team.** Ask your agent for a briefing at six, a
check every hour, or three searches at once, and
[Scheduler Tool Functions](functions.md) shows every function the
scheduler's program serves.

```sh
lnk agent start
lnk agent tool add scheduler
```

Start your agent and add the scheduler tool, which every readymade
agent comes with on. Each start then gives the agent its scheduler, in
any harness that reads who a message is from.
The [Scheduler Guide](guide.md) puts Scheduler to work on check-ins,
reminders, subagents, steps, and teams.

<!-- tool:works-on -->
## What Scheduler Works On

Scheduler works on three kinds of work: subagents, each a conversation
of its own that starts now; schedules, which send your agent a prompt by
a five-field `cron`; and messages to teammates on the agent's teams.
Each conversation sees and cancels only the work it made, and
[`lnk agent task list --all`](task/README.md) shows every
conversation's work from your terminal.

<!-- tool:functions -->
## Scheduler Functions

The scheduler's program serves calls of its own, and Link Harness offers
them in the shapes models are trained on: `task__agent`, `task__send`,
`task__list`, `task__read`, and `task__stop` for subagents, as an Agent
tool's, and `cron__create`, `cron__delete`, and `cron__list` for
schedules, as CronCreate, CronDelete, and CronList.

### Delegate a Task

[`task`](functions.md#task), offered as `task__agent`, starts a
subagent with a `prompt` and a short `description`, on the same tools or
fewer, and the subagent's answer comes back to the conversation that
started it. [`message`](functions.md#message) sends a retained child
more to do.

### Subagent Details

A subagent's tools, model, steps, and stopping follow rules of their own.

#### Subagent Model and Tools

A subagent is a new conversation that begins now with the `prompt` it's
given, and it sees nothing else of the conversation it came from. It has
the same tools, or fewer when `task__agent` names a list. It runs on the
model `task__agent` names, a model or an alias of the specification's
`[model.aliases]`, else on the model its conversation runs on. Your agent
can start three subagents, say so, and answer when all three are in.

#### Steps After Others

`after` is a list of IDs of this conversation's subagents or messages to
teammates. The subagent starts once each of them answered, so a
coordinator can plan design, then build, then review. A step that failed
or was cancelled cancels what waits on it, and what waits on that. A
subagent's own subagents are its children, and cancelling the subagent
cancels them.

#### Retained Children and Messages

With Link Harness, a child has a stable task ID before it starts.
`task__send` sends a `message` to an existing retained child by that ID.
The call never creates a replacement and never releases a pause or an
owner hold. `task__list` includes retained child state, and `task__read`
returns the complete job for proposal review. A paused child keeps its
original task, progress, and return destination for resumption, and a
final result keeps its destination across recovery. Confirmed delivery
releases the retained job without running the task again.

#### Stop a Subagent

A subagent already at work isn't stopped mid-turn. Without a retained
host, cancelling the subagent ends its job, its turn runs to its end, and
its answer still comes back. Link Harness admits a subagent as retained
work, and cancelling one it admitted is refused with a report that the
answer is coming. A subagent that already answered can be cancelled too,
which takes the schedules and subagents it left waiting with it. Once
cancelled, a subagent starts nothing more.

### Schedule a Prompt

[`schedule`](functions.md#schedule), offered as `cron__create`, sends
your agent a `prompt` on each match of its `cron`, or once with
`recurring = false`. Its `answer` names where the answer goes: this
chat, a connected service, or nowhere.
[`schedules`](functions.md#schedules) and [`unschedule`](functions.md#unschedule)
list and delete schedules alone.

### Schedule Details

A schedule's expression, clock, answer, and scope follow rules of their own.

#### Schedule Expressions

A `cron` is a standard five-field expression, as `0 6 * * 1-5` for six on
weekdays. A schedule recurs on every match until `cron__delete` deletes
it. With `recurring = false` the schedule fires once at the next match
and is gone, so a reminder pins its minute, hour, day of the month, and
month, as `30 14 28 2 *` does. Each firing gives your agent the prompt
in a conversation of its own, which sees nothing else of the one that
made the schedule. In a `cron`, a day field starting with `*`, such as
`*/2`, narrows the other day field rather than adding to it, as in
Vixie cron.

#### Where an Answer Goes

`answer` names a connected service, such as `telegram`, `discord`,
`slack`, or `signal`, or `cli`. The owner receives the answer in their
direct chat there, and a CLI answer waits for an active or newly opened
CLI chat. `here` keeps the current chat and `nowhere` keeps the result
private. A service the agent isn't connected to is refused when the
schedule is made, naming where an answer may go, and the model is
offered only those names. The agent's `agent__send` sends at once when
no timer is needed.

##### Teammate's Answer

A teammate's answer to a message from another agent goes back to the agent
that sent it, in the call that sent it while the call waits. When the teammate's turn ends with no answer, the asker is
told instead, "`<teammate>` finished without an answer; ask again or check
its files.", naming the teammate by its agent ID, so it never waits on
silence. The notice goes only where an answer would have gone to an asking
agent, and only for a teammate on this machine: a schedule's empty answer
sends nothing, and a teammate on another machine answers with a message of
its own.

#### Schedule Time Zone

A `cron` is read on the agent's clock, in this machine's time zone unless
`[tool.scheduler] zone` names one. The agent is told its zone and its
offset from UTC, and sees each schedule's next time on that clock with
its offset, as `2026-10-06T18:00:00+02:00`.

#### Schedule's Own Zone

A schedule may name a zone of its own with `zone`, an IANA name such as
`Europe/Lisbon`, and then fires on that zone's clock, whatever the
agent's. An owner's agent passes the owner's zone, so a check-in at 08:00
stays at 08:00 on their clock before and after summer time. A schedule's
`next` is shown in its own zone with that zone's offset at that time,
`2027-07-15T08:00:00+01:00`, and a listed schedule says its `zone`. A
zone this machine has no rules of is refused by name, and a schedule with
no `zone` follows the agent's clock as before.

#### Daylight Saving

A schedule at a fixed time of day keeps to Vixie cron's rule when the
clocks change. A time the clocks skip, such as 02:30 the night they go
forward, fires once, at the moment they jump. A time they repeat, such
as 01:30 the night they go back, fires the first time only. A schedule
with `*` in its minute or hour, such as `*/15 * * * *`, fires by the
clock as it reads, so the repeated hour runs twice.

#### How Often a Schedule Repeats

A recurring schedule fires no more often than `[tool.scheduler]
interval`, five minutes in Link's. A schedule sent once repeats nothing,
so the interval never holds it. A `cron` that fires more often, such as
`* * * * *`, is refused when it's made, and nothing is scheduled.

#### Schedules in Other Conversations

A schedule a subagent makes answers the conversation that started the
subagent, and goes with the subagent when it's cancelled. A teammate's
conversation, or a schedule's own, has no chat to answer in, so a
schedule made there names its `answer`, and one that doesn't is refused.
Some harnesses, such as Hermes, call the scheduler without naming a
conversation. Such a schedule belongs to the agent's main chat,
`link:main`, where it fires and where its answer is held for your next
[`lnk agent chat`](../../../../../../agent/docs/agents/chat/README.md#manage-history).

#### Schedules Alone

`cron__list` and `cron__delete` see schedules alone, as CronList and
CronDelete do. They are the `schedules` and `unschedule` calls, which
list no subagent or message and refuse to delete one. A deleted schedule
is gone with what waited on it. A cancelled subagent, in contrast, is
still shown as ended by `task__list`. When Run is also on, `task__list`
and `task__stop` take `kind = "schedule"` to select scheduler jobs.

#### Occurrence Controls

Each firing of a recurring schedule, and of one a specification plans,
runs in its own occurrence conversation and keeps the original answer
destination. A schedule the agent makes to fire once, such as a
reminder, fires in the conversation that made it, so its answer is in
the chat the owner asked in, which [`lnk agent chat list`](../../../../../../agent/docs/agents/harnesses/use/README.md#conversations-that-diverged) lists and `lnk
agent chat show` shows.

#### Retries, Pauses, and Revisions

Delivery retries keep that occurrence's
identity. Pausing a definition blocks later starts and lets an admitted
occurrence finish, and selecting its subtree also addresses retained
occurrences. Changing a definition revision invalidates old occurrence
approvals, and a response from one occurrence never authorizes a later
firing.

### List, Read, or Cancel

[`list`](functions.md#list) shows this conversation's schedules,
subagents, and how those that ended did, [`read`](functions.md#read)
gives one job whole, and [`cancel`](functions.md#cancel) cancels one
with its children and what waits on it. A subagent already at work
isn't stopped mid-turn.

#### Owner's Schedules in Every Chat

A schedule the owner's conversation made, such as a reminder, is the
owner's in every chat of theirs. A fresh chat lists, reads and deletes
a reminder set in another, so asking "what reminders do I have?" in any
chat finds it. A member's or a stranger's chat sees only its own jobs,
never the owner's, and the owner's chat never sees theirs. A schedule
the agent's specification plans is listed in the chat it fires in.

### Message the Team

[`send`](functions.md#send), offered as `agent__send`, messages a
teammate by its name, or every member by the team's name. The call
waits for each answer and gives it back, so the agent answers with it
in the turn it's in. A person who asks a team's lead something a
teammate knows gets the teammate's answer in the lead's reply, never a
promise to pass it on later.

#### How Long a Call Waits

The call waits as long as the agent's harness waits on a call to
Scheduler, less a margin (`[tool.scheduler] timeout`, or `[tools]
timeout`), so the answer comes back before the harness stops waiting.
An answer later than that comes back to the conversation the message
was sent from, as a message from the teammate, never from you. Each
answer of a `send` to the whole team says one of three things: the
teammate's answer, why the message failed, or that the answer comes
back later as a message.

### Scheduler Actions From a Terminal

Delegate or run work with `lnk agent task`, the shared command namespace
for Run and Scheduler, in [Task Actions](task/README.md). Schedule a
prompt, and list or delete schedules, with `lnk agent cron`, in
[Cron Actions](cron/README.md). Your own commands never ask, since
`lnk agent cron create` runs outside every sandbox and tells the
namespace so (`lnk-sandbox mcp-namespace --by owner`), which nothing
inside a sandbox can.

<!-- tool:reach -->
## What Scheduler Reaches

Scheduler reaches only the agent's own jobs, kept in the agent's own
folder, and messages only the members of the agent's teams, each of
whose bridges takes a message only from an agent that shares a team. A
subagent gets the tools of the turn that started it, or fewer, and the
standing of the message it answers.

### Who a Message May Reach

Scheduler sends only to the members of the agent's teams, as their files
say. Every message and every answer is a hop, so two members answering
each other stop at the [cap on hops](#when-a-chain-stops). A teammate may
still refuse a message, past its own cap a day, or once its chat has had
as many agents' messages as its hops since a person last spoke there.
Such a refusal is final. The message is never tried again, and your
agent is told why in the conversation it sent from, as the teammate's
answer would come.

### When a Chain Stops

**A chain starts at a person's message, so their next message starts a
new one.** Past the cap, `send` refuses, and tells the agent to give
its owner what it has so far. It also says that their next message, or
a higher `[tool.scheduler] hops`, lets the work go on.

<!-- tool:asking -->
## When Scheduler Asks

`list`, `read`, and `schedules` only read, and the others change jobs.
A recurring schedule asks you first, since its `recurring` argument is
declared to ask (`x-link-asks`), and `[tool.scheduler] recurring =
"allow"` lets those through. `[tool.scheduler] ask = true` makes every
call that writes ask, and a question waits as long as `[connections]
ask_wait` says, ten minutes in Link's specification. Such questions
appear in [`lnk sandbox question list`](../../../../../../../security/sandbox/docs/tooling/sandbox/tools/questions/README.md#answer-what-a-sandbox-asks).
A message from a schedule or a subagent is never taken for yours, and
your agent is told who's speaking.

### Recurring Schedules Ask First

A recurring schedule runs on its own, again and again, so `cron__create`
waits for you to allow it unless it says `recurring = false`. A one-off
reminder never asks. The scheduler declares its `recurring` argument as
one that asks, and Link gives the sandbox `--ask-if schedule.recurring`,
so the model calls the shape it's trained on and the asking stays the
sandbox's. [Decisions](more/decisions.md) says why.

### Let Recurring Schedules Through

An agent that runs with no one to answer, such as one on a box or one
you chat with by [`lnk agent chat send`](../../../../../../agent/docs/agents/chat/README.md#talk-to-it-here), has its recurring schedules
refused at once. The refusal names the command that lets them through,
which keeps your answer in the agent's specification.

```sh
lnk agent start --agent hacker --tool.scheduler.recurring allow
```

The agent can't write its specification, so only you let its schedules
through. Fitness Coach, Hacker, Newsroom's editor, Personal Assistant and
Personal Finance set `recurring = "allow"` in the specifications their
archives hold, and `--tool.scheduler.recurring ask` makes theirs ask
again.

<!-- tool:runs -->
## How Scheduler Runs

Each call answers at once, and the work it starts runs later: the
agent's bridge fires each job when it's due, and a subagent's or a
schedule's answer comes back as a new message. A firing that fails is
tried again a minute later, then up to five times in all, and one past
30 minutes is given up. [How a Tool Call Runs](../../../../../docs/agents/tools/calls.md#work-that-outlives-a-turn)
follows that work.

### Failed Firings

A job is kept until its firing ends, and a restart loses nothing,
though a message cut off by a restart may come twice. A failed firing,
say because the bridge isn't up yet or the model provider is
unreachable, is tried again a minute later, then two, four, eight, and
sixteen minutes later, and then given up with a line in the bridge's
log. A firing the agent's bridge refuses, by its terms or a cap, is
never tried again.

### Firings Missed While Asleep

A computer asleep through a firing fires it once on waking, or skips it,
as `[tool.scheduler] late` says. A recurring job never fires once for
every time it missed. `late = "skip"` skips only schedules, so a subagent
waiting on others, a message to a teammate, and its answer still fire.

### Drivers

One bridge, the background service that carries the agent's connections
and starts again with your computer, fires each job when it's due. With
`driver = "cron"`, the computer's calendar wakes the agent once a
minute instead, through launchd on a Mac or cron elsewhere, so nothing
runs between firings. With `driver = "address"`, a machine that runs
the agent only while it answers is told when jobs are next due and
wakes the agent then. Where `~/.lnk/safe/agents/policy.toml` says
`shared_bridge = true`, one bridge serves every agent.

### Quiet Conversation Compaction

The agent itself, never the model, sets one job for each conversation.
The job wakes the agent once the conversation has been quiet for its
connection's `compact_after`, 55 minutes in Link's for a chat on
Telegram, Slack, Discord, or Signal, so [the conversation compacts](../../../../../../harnesses/link/docs/agents/harnesses/link/conversations.md#after-a-quiet-hour).
The harness sets the job with `compact`, a call the scheduler always
allows, even with `[tool.scheduler] ask`, through its `cron` namespace,
which offers the call to no model. The job counts toward none of the
day's messages.

### Durable Jobs

[Developing](more/developing.md) traces how a job survives a turn or a
machine change and how caps apply, through the tool process, the
durable runner, job storage, and authenticated call boundaries.
[Scheduler Internals](more/README.md) connects the launch contract and
the design decisions.

<!-- tool:cost -->
## What Scheduler Costs

Scheduler costs nothing of its own, but every subagent and every firing
is a turn of your agent's model, billed as any turn is. The day's cap
and the caps on subagents bound how much that work spends.

<!-- tool:settings -->
## Scheduler Settings

`[tool.scheduler]` in the agent's specification holds `per_day`, 100
messages, `subagents`, 5 at once, `hops`, 8 deep, `interval`, 5 minutes
between a recurring schedule's firings, `firing`, `late`, `zone`,
`ask`, `recurring`, and `driver`. The [Agent Specification](../../../../../../agent/docs/config/specs/agent.md#tool)
describes each key. `[tool.scheduler] enabled = false` turns Scheduler
off, as [`lnk agent tool remove scheduler`](../../../../../../agent/docs/agents/README.md#tools)
does.

### Daily Cap

The cap counts schedules' messages and messages between teammates, in
the day of the agent's time zone. Past it, the tool says so and none of
those fire: a job due once waits for the next day, and a recurring one
for its first time then. The cap bounds how many messages agents send
each other. A subagent's work and a conversation's compaction are
outside it, so a busy schedule never stops delegation. How many
subagents run at once and how deep a chain goes bound them.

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
- An ended job.
  - `ended_keep_secs = 604800`: How long an ended job is kept, with its outcome, for the jobs that wait on it and whoever reads it, in seconds: a week, the newest `ended_max` at most.
  - `ended_max = 256`: The most ended jobs kept: past it, the longest ended go first.
  - `result_max = 16384`: The most of an ended job's answer kept, in bytes.
- A message to a teammate.
  - `send_wait_secs = 240`: How long a message to a teammate waits for its answer, in seconds, when serve's --wait says nothing: the call gives the answer back, so the asker answers with it in the same turn. Past it, the answer comes back as a message from the teammate.
  - `send_look_ms = 200`: How often a waiting message looks whether its answer came, in milliseconds.
  - `send_settle_ms = 5000`: How long a waiting message, past its wait, still waits for an answer the runner has already taken for it to be kept, in milliseconds.
- The runner.
  - `look_every_ms = 1000`: How often the runner looks whether the jobs changed, in milliseconds: a job set for now fires within this.
  - `look_at_most_secs = 60`: The longest the runner sleeps between two looks at every job, in seconds.
- A team's relay.
  - `pulls_at_a_look = 4`: The most of a relay's messages put as jobs at one look, so a full mailbox never crowds out what's due.
  - `token_margin_secs = 60`: How long before its end a kept token is made again, in seconds.

<!-- inventory:tool-limits:scheduler:end -->

<!-- tool:where -->
## Where Scheduler Works

Scheduler works in any harness that reads who a message is from, as
Link Harness, OpenClaw, Hermes Agent, and DeepSeek Harness do, on Linux
and macOS. Local Link turns off a harness's own
scheduler so no job fires twice.

<!-- tool:keeps -->
## What Scheduler Keeps

Scheduler keeps its jobs in the agent's data,
`~/.lnk/data/agents/<agent>/schedule`, with its locks, so a restart or a
move of the agent loses nothing. No person reads them: the agent's
specification sets each schedule, and [`lnk agent`](../../../../../../agent/docs/agents/README.md#agents) commands show them. [Agent Files](../../../../../../agent/docs/agents/state/files.md#memory-and-tools)
lists what else it keeps.

<!-- docs-tree:start -->

## Docs

### Pages

- [Scheduler Guide](guide.md): Scheduler lets your agent check in on a schedule, hand work to subagents, and message its team
- [Task Actions](task/README.md): Use `lnk agent task` to delegate work or run a command through an agent’s enabled providers
- [Cron Actions](cron/README.md): Use `lnk agent cron` to schedule a prompt for an agent from your terminal, and to list or delete its schedules

### References

- [Scheduler Tool Functions](functions.md): Every function the `scheduler-tool` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them

### More

- [Scheduler Internals](more/README.md): Inspect the scheduler’s launch contract, durable runner, and delegation boundaries

<!-- docs-tree:end -->
