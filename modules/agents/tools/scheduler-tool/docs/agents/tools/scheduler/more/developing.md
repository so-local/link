# Developing

`lnk-scheduler-tool` is Link Scheduler: subagents and schedules for any
harness that reads who a message is from. [Link Scheduler](../README.md)
explains usage, and [scheduler decisions](decisions.md) explains the
durable-job and conversation-scope choices behind these mechanisms.

## Build and test

From the repository root, run:

```sh
cargo build -p link-scheduler-tool
cargo test -p link-scheduler-tool
```

## Its two programs

`serve --state <dir>` is the tool, an MCP server over stdio, and `run
--state <dir> --way-in <socket>` the runner. No number is the
program's own: [each comes from the agent's specification](../../../../../contract/docs/agents/tools/scheduler/more/contract.md).

### Their flags

Both take the caps (`--per-day`, `--subagents`, `--hops`, `--interval`,
`--late`), the connections a schedule's answer may go to
(`--connection`), and
the time zone its times are in (`--time-zone`, `local` or a zone's name,
which it sets as the process's `TZ` after checking the machine's zone
database has it). The runner also takes how long it waits on a firing
(`--timeout`), which Link reads from the agent's specification (`[tool.scheduler]
firing`).

### What each asks of the owner's stops

`--work store` reads them in the machine's approvals folder, and `--work
bridge` asks the route its sandbox gives.
[Stopped Work](stopped-work.md) says what each does with the answer.

### The runner as its agent

The runner, and the tool `serve` makes, act as its agent alone (`--as
<agent id>`), on a team or not, so a schedule's firings and their retries
keep one identity. Each of the runner's firings is
a bridge's call (`link_sandbox_bridge`), proved with the agent's key, read from
the machine's keyring (`--keyring <dir>`, else Link's,
`~/.lnk/safe/agents/credentials`) at each firing, since the key is made at each
start. An agent that isn't running has no key, and its firing waits to
be tried again.

### A teammate's bridge

A teammate's bridge takes a message from the runner only as this
agent's, and only into its conversation with it or a team's they
share.

### `delete`

`delete --state <dir> --as <agent id> --chat <connection>:<chat id>`
deletes the schedules made in a chat, its topics and its subagents by
anyone but the owner, and prints each one's ID on a line. `lnk agent
share remove` runs it once the chat isn't shared.

## A call's conversation

A call says which conversation it's made in, and how many messages led
to it, in its `_meta` (`link.local/thread`, `link.local/hops`), as Link
Harness sends them, never in arguments the model writes. The owner's
command line alone says `link.local/all` on a `list`, for every
conversation's jobs (`lnk agent task list --all`).

### None named

A `schedule`, `schedules` or `unschedule` call that names no
conversation, from a harness that can't or from the owner's command
line, is refused, as every call that needs a conversation is: an agent
has no chat of its own to fall back on.

### Its standing

A call also says the standing of the message its conversation is
answering (`link.local/standing`: `owner`, `member` or `stranger`),
its sender's at most what that message's firing carried. Every job
keeps it, and its firing carries it to the bridge, which tells the
harness, so a schedule, a subagent or a message to a teammate never
fires as more than the conversation that made it. A message from a teammate
stands as a member's, and a schedule from the agent's specification as its
owner's.

### Its number and its name

A call says the number of its turn (`link.local/number`) and its own name
in its conversation (`link.local/call`). A job keeps both, and a call that
says no number makes a job of the lowest, which any stop holds.
[Stopped Work](stopped-work.md#job-files) shows what is kept.

### Its floor

A call that says no standing, from a harness that sends no `_meta`,
keeps the agent's floor (`--floor`): `owner` while only its owner
messages it, `member` once a chat is shared with it or it's on a team,
as Link works it out from the agent's specification and its teams. A harness's
standing never goes above the floor, and one that isn't a standing makes
nothing.

### Its tools

A harness that keeps a conversation's tools says them too
(`link.local/tools`, their names): `task`'s `tools` must be among them,
and left out, the subagent gets them all, so a narrowed conversation's
subagent is never wider. Without `link.local/tools`, a job has no list
(the subagent gets every tool, as its harness gives them), and `task`
refuses an explicit tools list.

### The job's list

A schedule a subagent makes keeps its conversation's list too, and one
made as that schedule fires keeps the same list and parent, so neither
fires with more; another conversation's isn't kept, since a list
narrows the conversation it fires in for good. The job keeps the list
(`tools`), and its firing carries it to the
bridge, which sends it with the task (`Link-Tools`); said as anything
but a list of names, it's read as none.

### Its parent

A subagent's firing also names the conversation that started it
(`parent`, the thread its answer goes to). A harness that keeps its
work in a store of its own records the subagent as that conversation's
child from it before taking the task, as the
[harness protocol](../../../../../../../harnesses/portability/contract/docs/agents/harnesses/more/protocol/endpoint.md#parent)
says.

### Scoped to it

A call is scoped to its conversation: `list`, `read`, `cancel` and
`task`'s `after` see the jobs sent to it, the subagents it started
(`answer` its thread), and theirs, and the messages to teammates sent
from it, waiting, being fired or ended. `list` gives the soonest
100, and `cut`, how many more there are.

## Teams

An agent on a team is given its ID (`--agent-id`), its teams (`--team-id
<name>=<id>`) and their other members (`--teammate <team>/<name>=<agent
id>`), and the runner each teammate's way in (`--way-in-of <agent
id>=<socket>`).

### `send`

`send` is offered only with teammates, `to` one of their names (or
`<team>/<name>` where two teams' members share one) or a team's, a job
each (`kind` `send`, `to` the two agents' IDs). Its thread is the
teammate's `agent-<this agent's ID>` (or `team-<team ID>`), and its
`answer` the conversation it was sent from.

### Its firing and answer

The runner fires it at the teammate's way in, from `agent:<this agent's
ID>`, its answer `nowhere` there, and keeps what it's answered as a job
of its own (`kind` `reply`, from `agent:<teammate's ID>`, one hop on)
to that conversation. So delivering the answer, failed and tried again,
never sends the message twice.

### The waiting call

`send` waits for each job's answer, `serve --wait` at most (the agent
gives its harness's call timeout less a margin), so its call gives the
answer back and the model answers with it in the turn it's in. `serve`
answers each `send` on a thread of its own, so a waiting call never
holds up another conversation's calls.

### The awaited mark

Before `send` puts a job, it marks the job awaited, an empty file
`awaited/<id>` in the state folder, which only this machine needs. The call
holds the file locked, so the mark of one whose process ended counts for
nothing, and the runner keeps a `reply` job as for any other. The
runner, about to keep a `reply` job for an awaited message, takes the
mark instead and keeps none. Taking a mark is removing its file, so
exactly one of the call and the runner takes it: the call says what
came of the message by giving it back, the runner by keeping a `reply`.

### A harness that's gone

A call that can't write its answer, as its harness ended first, keeps the
`reply` job itself.

### Giving up waiting

The call looks for each job's ended outcome every `send_look_ms`. Past
its wait, it takes back the mark of each job not yet answered, whose
answer then comes back as a `reply` job. A call that finds the mark
already taken waits `send_settle_ms` at most for the outcome the runner
is keeping.

### A message put off

A `send` whose firing came to nothing and waits for another keeps why
(`delayed`): nothing listens at the teammate's way in, the connection
ended before an answer, or the way in said it failed. The call that sees
it takes its mark back and gives that back as `later`. Nothing listening
spends no try and none of the day's messages: it's fired again every
`unreached_look_secs`, for `unreached_most_secs`.

### Why a teammate is away

The agent's context provider, which knows its machine's agents, adds
whether the teammate is stopped, held or away, and the command its owner
runs (`src/absent.rs` of the agent module).

### A refusal

A way in that reads a firing and won't take it, by its terms or a cap,
answers the bridge's error envelope with `"why": "refused"`
(`link_sandbox_binding::Why::Refused`), which `link_connection_contract::fire`
keeps. The runner ends such a firing at once, failed with the refusal,
and never tries it again. For a `send`, it keeps a `reply` job saying
the refusal, from the teammate, one hop on, to the conversation the
message was sent from, so the model learns why it stopped. A `reply`
refused in turn ends there and tells no one.

## Where the jobs are kept

The jobs are kept behind a seam, `JobStore` (`src/store.rs`): put, get,
list, count, move between waiting and being fired, remove, when the
soonest is due, and the day's count, so a machine whose agent keeps its
state off it gives another. `store::Memory` keeps them in memory for
tests.

### The locks

The rest of the store (`runner.lock` and `post.lock`) stays in the
state folder on the machine. Each lock is opened in place, never
through a link put at its name (`O_NOFOLLOW`), so whoever else writes
the state folder can't point the runner or a post at a file elsewhere.
The runner holds its shared lock until its firings end. The multi-agent
test observes that lock released before checking that a removed agent's
jobs stay queued while another agent's jobs continue to fire.

### The chat a job came from

Each job keeps its `origin`, the conversation it was made in or, made by
a subagent or a schedule, the one that came from. `delete` ends by it
what a chat started once its share ends, whatever is left of the jobs in
between. It asks the host to stop a subagent at work, and asked again it
ends what a failure left.

### The file store

The store uses the shared file driver (`store::Stored`,
`link_store_contract::store::file`). `schedule/jobs/<id>.json` holds
each job, written aside and moved in place, so the tool and the runner
never see half of one, and `schedule/day.json` the day's count, the day
in its time zone.

### `firing/`

`schedule/firing/<id>.json` is a job the runner took to fire, moved
there from `schedule/jobs/` (a cancel meanwhile wins the move) and
back with its next time or its next try once the firing ends, or
removed. A job its host holds is never taken: it stays in
`schedule/jobs/` as it was. A subagent is at work while its task is in
either folder. At its start, a runner alone moves what's in `firing/`
back, each counted as a try, before it reads its definitions, so one
edited after a crash still loads.

### `ended/`

A delegation (a subagent, a message to a child or a teammate) that ends
for good is kept in `schedule/ended/<id>.json` with its `outcome`
(`{"at", "ended": "done" | "failed" | "cancelled", "answer" | "why"}`),
the store contract's `ended` place, never due. Ended jobs older than a
week, and past the 256 most recent, are forgotten. These numbers and the
tool's other limits (the longest message, the most jobs waiting and
listed, a firing's retries and lateness, and the runner's interval)
are in `src/limits.toml`, read once into `Limits`.

### `parent` and `after`

A job keeps its `parent` (the task that started it, from the conversation
it was started in) and `after` (the jobs it waits on, each its own
conversation's). The runner fires a job whose `after` all ended done,
and cancels one whose `after` failed, was cancelled or is gone.

### Cascading

A cancel or a failure cancels the jobs whose `parent` or `after` names
it, under the jobs' lock; ending one wakes the runner for those waiting
on it.

### What it counts

The 1,000 jobs that may wait are counted by their files in `schedule/jobs/`,
through the store contract. Subagents are counted by the waiting and
firing jobs’ kinds, so one that's paused still counts. A move
carries each job and the day's count through that same contract.

## Portable Definitions

The runner accepts `--definitions <file>`, a JSON object naming its
schema whose `schedules` are the canonical portable schedules published
from the agent specification after native handoff.
The resident, calendar, addressed and shared runners project them into
the existing job store. The MCP tool does not activate native imports.

### Activation Records

Each definition has a stable identity and revision. Projection records
pending and ready activation under the scheduler's definitions lock,
each record naming its schema.
Dispatch refuses a pending or corrupt activation. Repeated projection
keeps completed or cancelled jobs completed or cancelled, and a move
carries the records, so they stay so where the agent lands. A changed
definition requires a higher revision. Removing a definition cancels only
its projected jobs and preserves jobs created through the scheduler tool.

### Definitions Taken Up Elsewhere

`portable::taken_up` projects the same definitions into jobs held in
memory. A host that keeps an agent's jobs off the machine that runs it
calls `taken_up` when the agent lands there. A runner with `--store-bridge` and no
`--definitions` then fires those jobs as they are.

### Definitions That Change

A runner for many agents projects a changed file as it runs, so the
other schedules, and any firing, go on. A changed schedule being fired is
projected once that firing ends. One whose zone the machine lacks is kept
`untimed`: its `due` is when its next time is worked out again, and it
never fires then.

### Time and Occurrences

Cron expressions use each definition's explicit IANA time zone, including
clock changes, independently of the runner's default zone. Intervals use
an anchor in Unix seconds. A firing records its scheduled instant and
definition revision separately from its next retry time. Delivery keeps
that occurrence identity, while each later recurrence receives another.
The existing late-run policy still determines whether a missed firing
runs once or is skipped.

## Through the store bridge

`store::Bridge`, `--store-bridge <socket>` on `serve` and `run`: on a
machine that runs the agent only while it answers, its jobs are kept
off it, by the machine's store bridge and the driver it runs, so a
sleeping agent's jobs outlive its machine and whichever machine it's
bound to next reads them. It needs `--as`.

### Its calls

Each call is one of the store contract's job operations, which its [store drivers](../../../../../../../stores/contract/docs/agents/more/stores/protocol.md#store-drivers-lnk-name) serve: `job_put`, `job_get`, `job_list`, `job_count`, `job_shift`, `job_remove`, `job_next`, `job_day`, `job_set_day` and `job_mark`,
proved as the agent `--as` names with its key from the keyring
(`--keyring`, else Link's), read at each call, as each firing is.

### A job in the store

A job is its JSON, kept whole, its place and when it's due, so the
store answers when the soonest is due without reading one, and moves a
job between waiting and being fired whole, of two moves of one job one
made, on any machines. The mark the runner watches is the store's,
moved by each change to the waiting jobs.

### A call that fails

A call that fails is said on stderr and read as none (no job, none
listed, a move not made), as an unreadable file is in the folder. When
the jobs are next due, which the machine is told, is an error instead,
so a post never says none for a store it couldn't read.

### The next machine

`--state` keeps only the machine's locks, so the first runner on the
next machine, alone on its `runner.lock`, moves back what the last was
firing when the agent slept.

### `tests/scheduler/bridge.rs`

It runs the store bridge against
`link_store_contract::store::serve_bridge` over `lnk-sqlite-store`, built in
the workspace: the jobs firing as in the folder, a second machine reading a
sleeping agent's, each agent's its own, and the tool and a wake on the
address driver through the program.

## The runner

The runner looks at every job when the soonest is due, a minute at
most, and else only at the store's change mark, once a second. While a
job due is held, its work paused, it also looks once the interaction
store changes, so a release fires within a second.

### What it reads while idle

The kernel tells it of files changed (`changes.rs`: inotify, or kqueue on
a Mac), so the agents' list and their definitions are read once they
change, and else once a minute in case a change went unseen.

### Its drivers

It fires through a driver: `WayIn`, the agent's bridge's way in (a Unix
socket, one JSON line each way, `link_connection_contract::Firing` and
`Fired`), or `InProcess`, a function, for tests and a harness running
it in its own process. The same tests run on these two and `Cron`.

### Drivers that aren't resident

`Cron` holds another driver and isn't resident (`Driver::resident`):
`run --driver cron` fires what's due, waits for those firings to end,
and stops (`wake`). `Addressed` holds another too and isn't resident
either: its wake then tells the machine when the jobs are next due
(`Driver::woken`). [Drivers the Machine Wakes](drivers.md) explains both.

### A runner for good

A runner for good (the service driver, alone or `run --agents`) ends
once a SIGTERM asks it to, as its bridge stopping it does, or once the
process that started it is gone, either looked at each second. Either
way it ends in order, the firings it waits on ended, as when it's taken
off `run --agents`' list.

### None outlives its bridge

So none outlives its agent's bridge, however that ends (stopped,
killed, its terminal closed), and the next bridge's runner is the only
one. A woken one (`cron`, `address`) fires what's due and stops anyway
(`tests/scheduler/many.rs`).

### Runners beside each other

Each holds a lock on `runner.lock` in the state while it works. The
first, alone, moves what's in `firing/` back; one started while another
still waits on a firing, as a minute's wake may, leaves that firing
alone.

## One runner for many agents

`run --agents <file> --time-zone <zone>` fires for every agent `<file>`
lists (a JSON list, each agent's flags as `run` takes them alone), each
through its own way in, all in `--time-zone`, since the zone is the
process's. Link's bridge for every agent of a machine runs one a zone
(`tests/scheduler/many.rs`).

### Its list changing

It reads the file again when it changes: an agent added starts, and
one gone, or listed with other flags, stops once its firings have
ended, holding `runner.lock` till then, so a runner after it never
fires one of them again. An agent whose `--definitions` file changed
starts again the same way.

### An agent that can't start

One whose runner fails to start is tried again a second later, then
after twice as long each time, a minute at most, and its log says why.
The others fire meanwhile. Beside the list, in a file of the same name
ending in `.health`, the runner says which agents' schedules run and
which are down since when, for the bridge to tell their owners.

### What it doesn't run

One in another zone, or with `--driver cron`, isn't run, and its log
says why. With none listed and none left firing, it ends.
