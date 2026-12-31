# Harness Hub

> Harness Hub Keeps Conversations Connected

`link-harness-hub` serves a harness that speaks the Agent Client Protocol (ACP) over stdio to
Link's bridges, as Link Harness serves its own: ACP over a WebSocket at
the endpoint's `/acp`, opened with the agent's headers and its endpoint
key. It's a package each adapter's relay is built on, in the adapter's
own `serve`, never a process of its own.

## Native Lifecycle

Launcher resources stay alive until their native ACP child has been stopped
and reaped, even when a connection outlives its hub or initialization fails.
A gateway captured by an adapter's launcher therefore closes after its ACP
client, so native cleanup can release the client's sessions and leases.
On Unix the ACP launcher has an owned process group. Cleanup stops that
group before reaping its leader, including native clients a launcher
respawned. A naturally exited launcher retains its wait ownership until
cleanup, so its remaining descendants cannot outlive the ACP owner.

## The harness behind it

One harness runs behind the hub, started by the adapter's `Start` on
the first message and again whenever its output ends. It answers
`/health` once the harness has agreed on ACP, waiting a little for one
still starting. A permission the harness asks for is given with the
first option that allows, since Link's sandbox is what confines it.

### A harness that can't start

A start that fails, or never agrees on ACP, is tried again only after
a wait: 1 s after the first failure, doubling with each one in a row,
at most a minute. Until then `/health` and every message are refused
with the last failure's reason, so health checks can't restart a
broken harness every second. A harness that answered once and then
stopped starts again at the next message, with no wait. The hub's log says
why a start failed once, until the reason changes.

### A harness that keeps failing

A harness that ended within a minute of agreeing on ACP counts as a
failure too, and one that has run a minute clears the count. After
five in a row (`restarts.toml`) the hub stops starting it: it warns once
on its log, naming the last reason, and refuses `/health` and every
message with that reason until the agent is started again. A harness
that refuses to run past its start, such as one waiting on a migration
of its own, is then never restarted forever.

### A client that rests

Some harnesses answer from a gateway of their own, and their ACP program
only passes messages to it. An adapter says so with `Hub::with_gateway`.
Its client stays up unless the agent's specification sets `[run]
rest_after`. The hub then ends the client once nothing has used it for that
long, never while a message, an export or an import runs. The gateway runs
on and answers `/health` for the client. The next message starts the client
and takes its session up again, so its answer waits a few seconds longer.

### A gateway that stops

The hub looks after a gateway every 30 seconds (`rest.toml`), on a task of
its own that holds up no connection, health check or stop. A gateway that
stopped by itself is started again without a message, so the harness's own
schedules go on. A client still up is ended first, and both start. A message
under way in that client has until the next look to end, and then fails, so
one that hangs keeps no gateway down. A gateway found gone within a minute
and a half of its start may have run for less than a minute, and counts as a
failure. A client the hub ended for want of use never does.

### A message to a gateway that's gone

The hub also looks at the gateway as a message comes, before its client
takes the message and loses it. A gateway that's gone is started again with
its client, and then the message goes. If another message is still under way
in the client, the hub looks again a second later (`again_ms`) and then ends
it. `/health` answers for the gateway too, so it never says that all is well
while no message could be answered. Until a gateway has first opened, the
hub says that it's
[starting](../../../../../../contract/docs/agents/harnesses/more/protocol/endpoint.md#link-starting).

## Threads and sessions

A bridge names a session by its thread (`telegram:42`), as Link Harness
does; the harness makes sessions of its own. The hub keeps which
session is each thread's in a file, so a thread goes on where it was
after a restart. It uses the harness's `session/resume`, or
`session/load` when that's all it has. Explicit new and resume requests
answer only after opening and saving the native binding, even before
the first prompt. Unaddressed new sessions receive random IDs; repeating
an addressed open keeps the existing binding.

### A message sent again

A message can name its delivery, the same each time it's sent. The hub
notes it beside the sessions before it hands it to the harness, and
forgets it if the prompt fails before any tool call. A delivery still
noted was answered or may have been acted on, so the hub refuses it with
the error `-32090` and never runs it again. A harness with a gateway may go
on with a message after its client ends, so that delivery stays noted and
its sender is told that the outcome is unknown. It keeps the newest 1,000
(`sessions.toml`).

### Operation ownership

A thread's opens, loads and prompts run one at a time. Each session's
updates go back under its thread's name. Adapters using
`Hub::single_session` serialize these foreground
operations across all threads while keeping inactive bindings. Other
adapters can run different threads concurrently. Native background jobs
and children need their own runtime confinement and settlement.

### Cancellation

Cancellation reaches only a session opened in the existing live runtime.
It never starts or reconnects a process to cancel saved work. Native
cancellation remains scoped by the protocol's session ID.

## Stopping a turn

A client's `session/cancel` goes to the harness at once. So does the
owner's `/stop`, or [`/chat:stop`](../../../../../../../link/docs/agents/harnesses/link/commands/README.md#stop-an-answer), sent as a message from any client: the
hub answers the command itself, rather than hold it until the turn it
should end is over. A stop ends every message sent before it: the turn the
harness runs is cancelled, and one still getting ready, as when the harness
starts, or waiting its turn ends as cancelled and never reaches it.

### What the Owner Reads

The hub says "Asked it to stop." at once. Once those turns have ended it
says "Its turn has ended. Anything it left running in the background goes on
until [`lnk agent stop --agent <agent>`](../../../../../../../../agent/docs/agents/harnesses/use/how-it-works.md#one-running-in-a-terminal)." A harness that hasn't ended them
after 10 seconds gets "It hasn't stopped yet. `lnk agent stop --agent
<agent>` stops all of it now."

### Stops, Pauses and Deletions

A bridge tells the hub what the owner stopped, paused, archived or deleted
in a conversation (`_link/stops`), and each prompt carries the same news.
The hub ends the turn under way when its message was made before the stop,
or when the conversation is paused, archived or being deleted. A later
message's turn goes on. The answer to `_link/stops` says whether the turn
ended within 10 seconds, and whether there was none to end.

### Messages That Wait

A message waiting behind a turn is checked again as its turn comes. One
made before a stop never reaches the harness, and neither does one for a
conversation that's held. Its answer says why (`notStarted`). The hub keeps
this news in memory alone, so a hub that just started knows of no stop, and
each message brings what holds.

### What a Deletion Erases

The hub deletes the conversation's session with the harness's
`session/delete`, erases its [portable history](#portable-personal-history),
and forgets which session was the thread's, so the next message starts a new
one. A harness that offers no `session/delete` keeps the old session in its
own files, where the harness itself, an export of the agent's state, or the
agent's own tools can still read it. What the harness remembered from the
conversation, in its memory or notes, also stays.

### A Deletion Cut Short

A hub that ends halfway finishes the deletion the next time it's told. A
session the harness doesn't list any more counts as deleted.

## Failed recovery

A saved session that cannot resume returns an error and keeps its binding,
as does one whose runtime supports neither resume nor load. A later
compatible runtime can still take up the original session. A thread with no
saved binding creates a new session.

### A Session the Harness Lost

A harness can say for certain that it has no such session, with ACP's
"resource not found" or in words of its own that its adapter names
(`Hub::with_gone`). An adapter that can look for the session's own file
does, and one still there is never replaced (`Hub::with_has`). The next message then begins a new session, which gets
what the archive kept of the conversation where there's one. The person reads
one line before the answer that the harness lost its copy, and the binding
file keeps the old session's ID in `gone`. A session that never took a
message is replaced without that line.

### History Still Owed

The binding file notes that a new session is owed its history (`owed`) until
a turn that carried the history is answered. A stop or a crash before then
leaves the note, so the next message carries the history again. When the
history is longer than the model takes, the oldest messages are left out and
the person is told how many.

### Binding integrity

Only a missing binding file means no saved sessions. Unreadable or invalid
metadata refuses health checks and runtime startup until repaired. Empty
native IDs and a native session assigned to several threads are refused.
New bindings become visible in memory only after their atomic file write
succeeds, so a failed write cannot change routing for a later prompt.

## What a prompt carries

A prompt is told taken (`_link/taken`) as it's forwarded, so a
webhook's sender is answered then. When its `_meta.link` says it's from
someone other than the owner, the hub writes who into its text, a line
of its own with their name and hops, each of their lines quoted, so a
harness that reads no `_meta` still knows; a sender that isn't one is
refused before the harness sees it. The `_meta` goes on to the harness
as it came.

### Pictures and Files

A harness drops what it can't read without a word, so the hub fits each
message to the harness first. A text file goes as its text, up to 200 KB
(`fitting.toml`). A picture or voice note goes only to a harness that says it
takes one, and any other file is left out. The person reads what was left out
before the answer, and the model is told in the message.

### A command by another name

The owner's command goes to the harness by a name it offers, as its
session's latest `available_commands_update` lists them. A prompt that is one
command, an action of Link's namespaces or one of its aliases, such as [`/chat:reset`](../../../../../../../link/docs/agents/harnesses/link/commands/README.md#start-a-new-conversation) and its alias `/new`, goes as the first of the action's names the
harness offers; one it offers, or one no action has, goes as it came. The
names are those in the namespaces' modules' `actions.toml`.

### A Call That Was Cut Off

A harness that crashed may not remember that it was using a tool, and may
stop before it says so. When a log ends with a call that never ended, or with
a message that got no answer, the hub puts a line before the next message.
The line names the call if one is known, says that its outcome is unknown,
and asks the harness to check before doing it again. It comes once,
and after a command, which can't hold it, with the next message.

### A Harness That Stopped

A message whose harness stops before answering fails with words for the
person. They say that the outcome is unknown if a tool was in use, and that
the message can be sent again if none was. The words are for what the hub
sees: an error the harness gives itself is passed on as it came.

### The first command

A known command waits for its session's command list, including a list
published after `session/new` answers. If no list arrives within the
harness call timeout, the command fails before forwarding. Normal
messages do not wait for command discovery. A harness that has no commands
over ACP is never waited for, and the person is told at once that the
command did nothing (`Hub::without_commands`).

### A turn that is refused

When a turn fails, the hub asks the [model bridge](../../../../../../../../model/docs/agents/models/more/api.md#why-a-turn-failed)
whether a refusal ended it. The error's `data` then carries the refusal,
its kind and the provider's limit, beside the harness's own words. A turn
that the harness ends as answered fails the same way when no model
answered any of it. A turn that ran beside another is never told one,
since the refusal may be the other's. With no refusal known, the turn
ends as the harness says.

### A refusal told as an answer

Some harnesses send their provider's refusal as the turn's text. So a turn's
first piece of text, and the first after each call, waits until the harness
says more of its answer, asks for a tool or ends the turn. What follows is
passed on as it comes. If the turn then ends as refused, waiting words leave
the chat and its history, and go beside the refusal as the harness's own,
unless a model answered and they're known not to be the provider's. Words a
harness sends in several pieces are shown.

### What a harness says itself

A harness may say why a turn ended in words of its own, sent as its model's
answer. An adapter names how those open (`Hub::with_own_words`). They never
reach the chat or its history, and the turn fails with them, except when a
person stopped it or it reached its longest answer.

### An answer before a refusal

A model may answer and then refuse a later request of the same turn, such as
one that shortens the conversation. The chat is shown the answer, and then
that the agent can't go on. Where the answer repeats the provider's words, or
nothing says what those were, only what came before the turn's last call is
shown. Words known to be a provider's are never shown, whichever of several
turns at once it refused.

### Who is told why

Local Link writes the words. The owner's own chat hears why and what to
do, such as when a weekly limit ends. Everyone in a group, the owner too,
hears only that the agent can't answer now, and when it can. A provider's
own words go to the owner's terminal and the bridge's log, never to a
chat, cut to 300 characters and dropped whole when they hold a link.

## Agent state

The hub answers the agent state of
[Agent State Protocol (ASP)](../../../../../../agent-state-protocol/docs/agents/harnesses/more/agent-state-protocol.md) for the
harness behind it, each session named by its thread both ways. A
harness that advertises agent state answers it itself. Otherwise the
adapter's `Store` reads and writes the harness's own files, and the
sessions a store doesn't give are replayed through the harness's own
`session/list` and `session/load`, when it has them. Temporary replay
routes restore the preceding destination even when a load fails.

### The capture boundary

Describe, export and import wait up to two minutes for admitted session
operations to finish. Once queued, capture excludes later admissions
through its native calls, file operations and routing commit. A blocking
store retains that exclusion even if its waiting caller is cancelled.
This barrier covers hub foreground operations; adapters still own native
background settlement and the consistency of their own file stores.

### What comes in

An import's sessions each become a thread: under its old name when
that's a valid thread name, else a new one. All returned bindings are
validated and saved together, including swaps between existing threads;
invalid or unwritable routing publishes none of the group. Successful
restore clears the loaded-session and command caches, so the next open
takes up the restored native session. A harness with neither state source
answers that it takes none, kind by kind.

### Portable Personal History

Personal adapters opt into an append-only archive under `.lnk/data/agents/context/`,
with one log for each conversation in `conversations/`. A prompt is
synced before it's forwarded to the harness. Memory holds where each log
stands, and a conversation is read from its log when it's taken up or
exported. Imported updates remain exact, separately from native model
input. Unmapped native histories receive stable archival thread IDs that
never guess a channel, account, group or topic destination.

### Answers Only the Harness Kept

An answer only the harness kept goes in at its place, as one line holding no
more than was missing. A harness's session that can't be lined up with its
thread, as once it's compacted, is one conversation beside it, which grows in
place. A chat that returns to a harness that takes conversations in gets a new
session there, and an export leaves its earlier one out unless that holds more.

### Pieces of an Answer

A streamed piece goes to the client at once and is gathered in memory.
What was gathered is synced as one line when the harness announces a tool
call or first says that the tool runs, before a permission is given, when
the turn ends, is cancelled or fails, and when the hub is told to stop. Pieces next to each other that are text
of one message become one update with the whole text. A crash can lose the
part of an answer still being written, and never the person's message. An answer over
1 MiB (`continuity.toml`) is synced as it goes.

### A Tool That Runs Unasked

A harness that asks no permission may already run a tool when its call is
saved. A crash at that moment can leave a tool that ran and no saved call,
or a saved call with no result. A call without a result says nothing about
whether the tool did its work. A harness that asks first is given a permission
only once its call is saved, and one asked for after its turn ended is
cancelled.

### Room on Disk

A log keeps its whole conversation and is never trimmed, so its size follows
the text said. Fifty answers of 1,000 pieces each take 0.4 MB. A tool's
output and a picture sent count in full. A line holds 48 MiB, and a longer
conversation brought in takes several, written to a copy of the log that then
takes its place, so one cut off changes nothing. A prompt over a line is refused before forwarding, and a brought
conversation with one message or tool answer over a line stays out by name.

### Continuation Without Native Import

Where it can't import, or refuses a conversation, the hub retains the portable session and supplies
bounded history with the next prompt. Bindings stay. It holds current memory,
the user's turns, and recent replies and tool evidence that fit. Turns left
out or cut are said. Historical tools are data, never executed. A command goes
alone. One that controls the harness is marked run or refused
(`link.local/command` in `_meta`); any other stays a message, as does what
follows a reset where its harness answers it. A session is taken in from after
its last `/chat:reset` that ran.

### Identity and Validation

Records bind to the immutable agent, owner and adapter, and a log of
another is set aside unread, under its name and `.another-`. An import checks
every thread name before it writes the first conversation, and repeating one
that stopped midway completes it. A conversation that reuses a native record's ID
with changed content stays out by name, and the others go on. A conversation
that parted from the one kept here goes beside it.

### Context Budget

The shared selector reserves at most one quarter of the model's window,
counted conservatively as UTF-8 bytes, capped at 32 KiB. An unknown window
uses 8,192 as its input limit. The supplied record keeps its thread, archive
position and selected and omitted indices. Memory takes at most half where
the history needs the rest, and at least a quarter beside a long message.
Native limits apply to instructions, cached history and tools together.

## When a Log Breaks

What happens when a log ends early, is damaged or can't be written.

### Capture Recovery

Each capture record is one line, and a new log's folder is synced with its
first. A line cut short at the end of a log is taken off and the rest stands,
and one that lost only its line break is kept. Repeated imports of an already
retained prefix do not append it again.

### A Damaged Log

A log with a line the hub didn't write is copied beside itself, under its
name and `.damaged-`, and the person is told once on the harness's log. What
came before that line stays, and the conversation goes on from there. An
export gives every conversation that can be read and names what's missing.
A log that can't be opened, or that a newer Link wrote, isn't damaged: its
conversation is refused with the reason, and the file is left as it is.
The harness's own process can write to its logs, so one that deletes or cuts
a log loses that history.

### A Write That Fails

A prompt that can't be kept is refused before the harness has it. A turn
whose answer can't be kept is cancelled and fails with the reason, and gets
no more permissions. The next message to that conversation first cuts off
what the failed write left, so a full disk stops nothing once it has room
again.

## Its endpoint

The hub refuses a connection without the key, or naming an agent that
isn't its own, and with no key set it serves none (503), as Link
Harness does, and proves it holds the key before it's sent it, as the
[contract](../../../../../../contract/docs/agents/harnesses/more/protocol/contract.md)
asks; `Hub::serve` sets `TCP_NODELAY` on each connection it takes.

### Messages Still Open

A turn runs on when its caller leaves, so `HEAD /_link/turns` says in
`Link-Turns` how many messages the harness works on or has waiting. The
agent's bridge asks before it puts an idle agent to sleep, and a count needs
no key.

### Why it works this way

The hub's [decisions](hub/decisions.md) explain its thread mapping, native
state boundary and why it shares code inside each adapter's endpoint.

## Tools of Each Conversation

The hub gives each session Link's tools at
[addresses of its own conversation](hub/tools.md), and says on each call
whose it is. It also tells a turn's calls from those of
[work an earlier turn left running](hub/work-left-running.md).
