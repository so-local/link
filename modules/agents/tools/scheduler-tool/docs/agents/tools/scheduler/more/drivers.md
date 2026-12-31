# Drivers the Machine Wakes

Two of the [runner's drivers](developing.md#its-drivers) keep nothing
running between firings: the machine an agent sleeps on wakes one, and
its calendar the other.

## Address Driver

For a machine that runs an agent only while it answers: `--driver
address --socket <socket>`, the socket the machine gives (on a machine
that packs agents, its `scheduler.sock`). `tests/scheduler/address.rs` runs it
through the program, the machine a stand-in on a Unix socket checking
each proof.

### Address Driver's Post

Whenever the jobs change, the scheduler posts when they're next due
there (`Address::post`): a bridge's call (`link_sandbox_bridge::call_at`)
proved as the agent `--as` names, with its key from the keyring
(`--keyring`, else Link's), as each firing is. Its action is `{"next":
<seconds since 1970>}`, or `{"next": null}` with none waiting,
answered `{}` or `{"error": "<why>"}`.

### When `serve` Posts

`serve` posts after each call except the read-only `list`, `read` and
`schedules`; a post that fails makes the
call an error that says the job is kept. Posts take turns on
`post.lock`, each reading the jobs once it's its turn, so the machine's
last word is the jobs' last state. A machine refusing a post (one
proved as another agent, say) fails the wake.

### When a `send` Posts

A `send` that waits for its answers posts before it waits, as well as
after. The machine runs the runner only once it's told a job is due, so
a send that posted only after its wait would wait out every answer, its
message never fired.

### One Wake

`run --driver address` is one wake: whatever woke the agent at that
time runs it once, it fires what's due through the way in, waits for
those firings to end, posts the next time, and returns. Nothing of it
runs between firings, and `run --agents` and `cron install` refuse it.

### Teammate Elsewhere

A message to a teammate on none of the machine's ways in
(`--way-in-of`) goes to the machine the same way, proved as this agent,
its action `{"firing": {"to": <the teammate's agent ID>, "firing": <the
Firing>}}`, answered `{}` once the machine has taken it to carry
wherever that agent is (`Address::send`).

### Teammate's Answer

Nothing waits for the teammate's answer, which comes back as a message
of its own: its thread is the teammate's, as a teammate's answer is on
a machine that holds both. The call that sent it reports it as coming
back later.

## Cron Driver

It's woken once a minute by the machine's calendar. Link's harness
module runs `cron install`, labelled by the agent's ID, when the
agent's specification says `[tool.scheduler] driver = "cron"`, and the bridge
then runs no runner of its own.

### `cron install` and `cron uninstall`

`cron install --label <name> <run's flags>` writes a line of the user's
crontab, ended by `# lnk-scheduler-tool <name>`, or on a Mac a
LaunchAgent (`~/Library/LaunchAgents`) whose `StartCalendarInterval` is
every minute, loaded with `launchctl` (asked nothing with
`LNK_SERVICES=off`). Installing again replaces it, and `cron uninstall
--label <name>` takes it away. A crontab is written whole, so agents that
start together take one lock to change it, and each reads it back.

### Cron Driver's Output and Paths

Its output is added to `cron.log` in the state, and its paths must be
absolute, since the calendar starts it from your home.

### Missed Minutes

The calendar only wakes it: each job fires by its own time, in the
scheduler's zone. A Mac that slept is woken once for the minutes it
missed; cron starts nothing for them, and the next minute fires the
missed jobs as `late` says.

### `LNK_CRONTAB`

`LNK_CRONTAB` names a program to stand in for `crontab`, on any
machine, as the tests do (`tests/scheduler/cron.rs`).
