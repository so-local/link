# Agent Bridge

What `lnk agent` runs beside an agent's harness to carry its
connections and serve Link's tools, as the [connection
contract](../../../../../connections/contract/docs/agents/connections/more/protocol/README.md)
types them.

## Owner Questions

The bridge delivers each question your agent asks you, and `lnk agent
question list` reads and answers them: [Owner Questions](questions/README.md).

### The Question Tool

The `question` namespace asks you and waits for your answer. Each question is kept in the agent's own [question files](../../../../../../../packages/interactions/docs/more/libraries/interactions/questions.md), and a call that its harness names asks once.

### Retained Result Delivery

Opted-in source turns retain a host result receipt until the bridge confirms delivery. The bridge keeps pending answers under its protected `owed/pending` directory, preserving the original destination across restarts and a move. Kept answers are all written there before the first is sent. A parent accepts a stable delivery identity into its transcript once, even while it is paused; resumption processes the retained input. Parent acknowledgement does not wait for its next model response. Conversation and task-record deletion remove queued deliveries before their completion receipt.

#### Sent Once

A pending answer is marked sent as soon as its destination has it. If the harness can't take the confirmation then, only the confirmation is tried again, never the message. A bridge that dies between the send and the mark may send that one answer twice, and so may a move that copies the pending answers between them.

#### Receipts of Another Harness

On a harness that keeps no receipts, an answer another harness gave a receipt for is sent like any other.

### Answers Waiting to Go

An answer owed to a place and to its conversation's chat is one file, so a crash keeps both or neither, and each is struck off as it goes. What the harness keeps of a reply the bridge still waits for is left to that reply. A file there that can't be read is put aside once, its name ending in `.unreadable`, and named in the agent's log, and the others still go. Each file's name starts with a digest of its conversation's, so deleting a conversation takes those put aside too.

## Changed Instructions and Skills

The bridge tells you in chat when a file of your agent's `instructions/` or
`skills/` is added, changed, or removed, whatever wrote it. The message is
Local Link's own, so the agent can't hold it back. It names each file and
never its text. An edit you make by hand is told too, but not what your
own `lnk agent skill add` or `lnk agent skill remove` did.

### How It Looks

The bridge compares the files every half minute and as it starts. Changes
after one message are gathered for five minutes. A folder too large or too
deep to compare, or a file that can't be read, is said as such. A store off
this machine is looked at as the bridge starts and then hourly. What the
bridge last told you is kept in `~/.lnk/safe/agents/<agent>/own-files.json`,
where no harness reaches.

### A Harness's Own Files

A harness other than Link Harness also keeps instructions and skills in its
own home. The bridge compares those too, where the harness's adapter says
they are. A harness can add such files itself, and you're told of them. Link's
own copy of a skill there isn't told apart from the skill.

## Run and file

A start defines the agent's run, file, code and scheduler providers under
their existing confinement. Its harness receives namespace MCP servers:
`task` combines runs and schedules, `file` combines file operations and
code lookups, and `agent` sends messages to teammates. Namespace servers
check each provider's current approval policy before forwarding.

### A sandbox per call

Each serves outside every sandbox and runs each call as `lnk sandbox
run` with flags made from the agent's sandbox file, a new sandbox per
call: Home and the own folder's `instructions/`, `skills/` and
`chats/` read and its `[files] write` written (`lnk-file-tool
apply --agent`: a path's first part naming one of those three is in the
own folder).

### `run` and `file`

For `run`, its network is as `[internet]` and `[tools]` say, `read =
["~"]` as `--files.read ~`, and only its `[commands]`; `run`'s `--timeout` is
the specification's `[tool.run] timeout` less a tenth (2 s at least, half at most), and `--output` its
`output`. For `file`, no network and only `lnk-file-tool apply`, which
reads the call on its stdin.

## The scheduler's runner

`lnk agent bridge` runs the agent's scheduler's runner (`lnk-scheduler-tool
run`) beside its connections, again each time it stops, and ends it as
it stops carrying the agent. Where one bridge carries every agent in a
time zone, one runner serves them all (`run --agents`).

### How it ends

It's asked with its stdin closed and a SIGTERM, on which the runner ends
in order (its firings ended, its mark on its store let go), killed past
10 seconds, and waited for. A runner ends by itself, too, once the
process that started it is gone, and on Linux is sent a SIGTERM then.

### Telling the owner

A runner down for 10 minutes and 10 tries is told to the agent's owner
once, in the first direct chat of theirs that takes it, or else held for
their next `lnk agent chat`, and once more when it has run for a minute
again. `~/.lnk/safe/agents/<agent>/schedules-down` marks that they were
told, so a bridge started again never repeats it. The mark is changed
first, so where it can't be, as on a full disk, they aren't told.

### Schedules nobody would hear

Before a schedule's message reaches the harness, the bridge asks the
connection its answer goes to whether it would send there, by a `send`
with no text, which reaches no service. Where it wouldn't, or the
connection is gone, the bridge answers `held`, and the runner keeps the job
with no try spent. A file for each in
`~/.lnk/safe/agents/<agent>/schedules-held` marks that the owner was told,
until it runs. A file there ending in `.failed` marks the same of a webhook
whose post failed, or a schedule given up on, until one works.

#### Told again when a held schedule changes or goes

The mark names the schedule and the revision it was told for, so one whose
definition changed, its destination among it, is told afresh. When the
agent next publishes its set, a mark for one of its own schedules the set
no longer has is forgotten, so a later schedule of the same name is told
again rather than silenced by the old mark; a subagent's or an imported
native schedule's mark is left.

### `link_agent::kept`

The one way the harness keeps a program running, its runners' and
memory's model server's alike. A start in a terminal stops it once its
harness ends.

### With `driver = "cron"`

Where the specification's `[tool.scheduler] driver` is `cron`, `lnk agent start`
has the machine's calendar start it once a minute,
`lnk-scheduler-tool cron install --label <agent id>` with the same
flags, keeping `cron uninstall`'s command in
`~/.lnk/safe/agents/<agent>/scheduler-cron.json` for `lnk agent stop`.

### `lnk-run-tool sweep`

Where the agent has `run`, `lnk-run-tool sweep` runs once as it starts:
background commands lost while it was down are marked, and each one's
end not yet told is sent through the way in.

### Proving each firing

The runner and `run` prove each firing as their own agent alone (`--as
<agent id>`), with its key from the keyring, read at each firing.

### Its flags

The scheduler's tool is `scheduler-<agent id>`, its runner and tool
given the agent's specification's `[tool.scheduler]` as flags
(`link_scheduler_tool_contract`, which any machine running an agent's
scheduler gives it the same way): `--per-day`, `--subagents`, `--hops`,
`--late`, `--time-zone`, and the runner's `--timeout`, from `firing`.

### On a team

For an agent on a team, its ID, teams and teammates (`--agent-id`, `--team-id
<name>=<id>`, `--teammate <team>/<name>=<agent id>`), and the runner each
teammate's way in here (`--way-in-of <agent id>=<socket>`).

### With `ask`

With `ask`, its `task`, `schedule`, `send` and `cancel` aren't allowed
when it's defined, so each asks first, in [`lnk sandbox question list`](../../../../../../security/sandbox/docs/tooling/sandbox/tools/questions/README.md#answer-what-a-sandbox-asks).

## Questions on your chats

The agent's bridge delivers agent questions, sandbox reviews and webhook consent on your direct chats. A separate response code targets each immutable request. Code alone confirms a singleton yes/no question. A permission yes waits for fresh source checks and application, while an ordinary yes returns information without authorizing execution.

### Shown as It's Written

Each question arrives as a code block, and so does any text in its outcome that isn't Link's own. No chat then reads a link's title, emphasis or an escape in it as formatting, so every character of what you allow is on your screen. A character that shows nothing itself is written as its code, such as `\u{200b}`, and a long run of blanks as its count, such as `[200 spaces]`.

### What Comes First

A question starts with what's asked and its arguments, then the question and the time left, then who asks and the rest. Who asks is one line, which names the chat only where it isn't this one. What Link sets on a call is left out unless it changes what your yes allows, such as [whom it answers](../../../../../../security/sandbox/docs/tooling/sandbox/tools/README.md#metadata-in-a-question). An agent's reason is marked as its own words.

### Addresses That Look Like Others

An address with letters of more than one alphabet is pointed out under the arguments, on either side of an `@` too. The first five are named and the rest counted. A name written whole in another alphabet, ending included, isn't pointed out.

### Several Messages

A question longer than one message says in each, outside the code block, which part it is, such as "Part 2 of 3, continued", and whether its last line goes on in the next ("continues mid-line"). The last one says how many parts to read first. It alone holds the code, and it's sent only once every part before it is in the chat, so nobody can say yes to a question they were sent only some of. What an agent wrote stays inside the block.

### Too Long for a Chat

A question over 256 KiB, more than a hundred messages on some chats, isn't shown there. You're told once what it asks, its size and the time left, and `lnk agent question list` shows it whole and takes your answer. On the chat you can only refuse it, with `no` and its code, or dismiss one that isn't yes or no with `cancel` and its code. You're told how it ended.

### Sent Again

Questions that hold an operation back are sent first, even one asked while others are being sent. A chat that can't be reached is tried again after longer and longer waits, up to 15 seconds for those and five minutes for the rest. One that may take several messages waits up to five minutes too, and goes on from the first message that didn't arrive. A bridge that starts again sends it from its first. No wait is over an eighth of the time left to answer, or 15 seconds where that's longer.

### Where it asks

Where a turn of yours is under way, it asks on that connection's direct
chats, even for a turn in a group. With no turn of yours, as for a
webhook's question or a schedule's turn, it asks on every connected
connection, and once one answers, the others are told how. Each
connection's module says which chats are yours (`lnk-<connection> owner`).

### Asking in a terminal

A question of a chat you have open in `lnk agent chat` is asked there
alone. One in a chat that isn't open, as after a reminder set there or a
script's `lnk agent chat send`, is asked there and on every connected
connection. With no chat to ask on, a question waits for your next `lnk
agent chat`, with the command that answers it.

### Answering

A reply is caught where every message to the agent passes, before the
harness, so the agent never sees it. In `lnk agent chat`, a question
shows while its turn runs, and typing its code answers it there; any
other line waits for the turn to end. Text, choices and set clarification use the shared code-prefixed grammar. `[connections] ask_wait` supplies the default deadline, with typed interaction opinions for information fallbacks. Permission expiry always leaves access denied. A partial submitted set stays partial and never acquires later automatic answers.

## `lnk agent bridge`

Hidden. Carries the connections of the agent `--agent` names as
`~/.lnk/safe/agents/<agent>/bridge.json` says (`{"endpoint", "key", "proof",
"connections", "from", "recover", "tools", "parts"}`, written by `lnk agent
start`), a `lnk-<connection> bridge` for each, started again when one
stops. With [`sleep`](#sleep) there too, it's the agent's front door. Read by the agent's bridge service (`link.bridge.<agent id>`,
`lnk-bridge-<agent id>.service`).

## `lnk agent bridges <dir>`

Hidden. Where `~/.lnk/safe/agents/policy.toml` says `shared_bridge = true`, carries every
agent recorded in `<dir>/agents/<agent id>.json` as `lnk agent bridge`
would, each from its own `bridge.json`, each agent carried again on its
own when its `bridge.json` or record changes. With no agent recorded for
20 seconds, it ends.

### Each record

`~/.lnk/safe/agents/bridges`, `{"name", "runner", "foreground", "sleep"?}`,
written by `lnk agent start` in place of the agent's bridge service, and
removed by its stop.

### Its runners

It runs one `lnk-scheduler-tool run --agents <file> --time-zone <zone>` a
time zone for the agents' runners (each record's `runner`, `<program>
run <flags>`), `<file>` (`<dir>/runners/<hash of the zone>.json`)
listing each agent's flags.

### `sleep`

An agent's `bridge.json`, or its record where one bridge carries every
agent, has `sleep` (`{"agent", "access", "port", "net", "after_ms",
"run", "conversations", "job", "handoff", "shared"?}`) when its `[run]
idle_after` lets it stop. The bridge listens on its endpoint's `port`,
always without `handoff` (Linux, behind its proxy, which then doesn't
serve it), passing each connection to `<net>/in.sock` (its port as two
bytes, big-endian, then the bytes both ways).

### `handoff`

With `handoff`, its harness listens there itself, so the bridge listens
only while it's asleep, letting go of the port at the first connection
and passing it on once the harness listens.

### Waking it

It starts its `job` first when it's asleep (`{"service": {"label",
"unit"}}`, `link_service::resume`: launchd's `bootstrap` or
`systemctl --user start`; or `{"terminal": "<socket>"}`, a line `wake`,
answered `ok`), and the harness its owner's agents share (`shared`) if
none runs. Never one that's paused. One whose `access` (a digest of what
its access is made from) no longer matches is
[started anew](#starting-it-anew) instead.
`link_connection_contract` tries a refused connection to an
agent again for 5 seconds, for one handed its port as it wakes.

### Starting it anew

`lnk-boot-<agent id>.service` does it, or a `lnk agent start` of its
own. A start that fails keeps why in `~/.lnk/safe/agents/<agent>/unstarted`, and is
tried again after 30 seconds, twice as long each time up to 30 minutes,
or at a message that comes 5 seconds or more after it failed. A message
that comes while it's started anew isn't passed on: the bridge that start
stops tells its sender to send it again. Messages that wait on a start
that fails share its failure.

### Putting it to sleep

It stops it the same way (`pause`, `sleep`) after `after_ms` with
nothing through or connected, no answer still coming through it, no
`turn.json` in `chats`, no lock held in `run`, no command left
running under its process (`pid`, answered `ok <pid>`) but the helpers
its harness kept as it started and what's kept apart from it, and no
message its harness says it works on (`HEAD /_link/turns`, answered in
`Link-Turns`), marking it
`~/.lnk/safe/agents/bridges/asleep/<agent id>`.

#### An answer still coming

It's read from each connection's HTTP/1.1 framing: an ask unanswered, or
an answer's body not all through, or what it can't frame, until the
connection ends.

### Where it runs

Run by its own service (`link.bridges`, `lnk-bridges.service`) where
Link's services run, else in a session of its own, which an agent
started in the foreground starts again when it's gone.
