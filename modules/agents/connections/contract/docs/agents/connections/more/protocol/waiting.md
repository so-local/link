# Waiting Messages

A bridge answers messages in turn, and one that waits outlasts the
bridge. Each is answered once, or whoever sent it is told.

## Queued Messages

Every bridge puts its messages in one shared queue
(`link_connection_contract::queue`), which holds the rules. With
`groups = "never"` nobody in a group is answered. Only the owner's own
answer to an open question or command skips its turn. What waits is
limited for the owner and for members apart, in `constants.rs`.

## Who Goes First

At most `[connections] at_once` threads are answered at once, 16 by
default. The owner's messages go before members', and members' leave one
of them for the owner.

## Past a Limit

One person holds at most 20 of a shared chat's 80 places for members, so
nobody shuts the others out. A message past a limit is left out and
logged. Whoever sent it is told once, and again if another is left out
after half of their places, their chat's, and all chats' were free. The
owner's answer or command is never left out.

## When the Bridge Stops

A bridge stops when its stdin closes or it gets a signal to end
(`SIGTERM`, `SIGINT`, or `SIGHUP`). It reads no more, sends the answers
it has, and within `STOP_TELLING` (3 seconds) tells each person in each
chat once, the owner first. The agent waits as long for its bridges.
Deleting the agent, or connecting again, ends them as a pause does.

- A message the harness never got is kept, and answered once the bridge
  is back. At a pause it isn't, since another machine may answer for the
  agent next, and it's to be sent again.
- One the harness said it took is answered later where `recover` says so,
  told only at a pause.
- Any other may be half done, and is to be asked about.

## What the Bridge Keeps

A bridge keeps each message it takes in `waiting.json` of its `state`
(600), until it's answered, and tells its chat service that it was taken
only after that. The file names its schema and holds the message as its
service gave it, and the IDs of the last 256 messages taken. A damaged
file is moved aside, as `waiting.damaged-1.json` or the next free number,
and said in the log. One a newer release wrote is left as it is, and
nothing is kept until the bridge runs that release.

### `id`, `event`, and `at`

The message's own ID and the message, both as its service gave them, and
when it was taken, in seconds since 1970.

### `number`

The number the message was made under, which every message of an agent
has. A stop sent later holds it back by that number after a restart too.
Absent means it couldn't be read, and any stop holds the message.

### `tries`

How many times a bridge that read the message back began on it. Absent
means none.

### `begun`

Who has the answer once a message is handed on. `nobody_keeps` comes first.
It becomes `harness_keeps` when the harness says it took the message, where
`recover` says it keeps its answers.

### `answer`

What's to be said of the message, word for word, from when that's known
until its chat service takes it.

### `parts_sent` and `unsent`

`parts_sent` is how many of the answer's parts, from the first, the chat
service took. Absent means none was sent. `unsent` counts the `hours` it
was tried in without going, and the `last` of them, in hours since 1970.

## Answers That Can't Be Sent

An answer is kept until its chat service takes it, and so is word of a
message a bridge didn't finish. While the service can't be reached, the
bridge tries again after 5 seconds, and then up to a minute apart. The
next bridge goes on with it, and never asks the harness again. An answer
in parts goes on from the first part that wasn't sent.

### What Ends the Tries

What the service refuses is let go, and so is an answer it couldn't take
in a week of hours. An hour counts once the bridge tried in it, so an
agent that was off for days loses nothing.
A failure of the service's own, such as Telegram's 502, isn't a refusal.
Discord and Slack refuse only with a code known to be final, such as an
unknown channel, and any other is tried again. `signal-cli` refuses where a number
isn't on Signal, a group is gone, or a changed safety number isn't trusted.

### How Many Are Kept

At most `UNSENT_IN_THREAD` (10) answers of one conversation and `UNSENT`
(50) in all wait to be sent, since each is held in memory. Past that the
one first in turn is let go, a member's before the owner's, and the log
says so. The conversation is told once that some were let go.

## Who Writes the File

Disconnecting removes the file and what was moved aside, and so does
connecting another bot. [`lnk agent move`](../../../../../../../agent/docs/agents/move/README.md#move-your-agent-to-the-cloud) doesn't carry it, and says how many answers in it weren't sent. A bridge writes
only the file it wrote last, looked at and written under one lock on its
folder. One that lost the file to another bridge, or to a new connection,
keeps nothing more and hands on nothing it kept there. One that found no
file and couldn't write one, as on a full disk, keeps what comes once it
can.

## When the Bridge Is Killed

The next bridge reads the file before it takes anything new, and answers
what waited in the order it came. A message from someone who may no longer
talk to the agent is dropped then. One that was begun is never handed on
again: it's answered later where `recover` says so, and otherwise its
sender is told to ask about it. One the service gives again is known by
its ID, and dropped.

### Answers and Commands

The owner's answer to a question is known by the message it came in, so it
counts once. A command's stop is written as the command comes, and never
again by the next bridge, so it holds nothing sent since. A command that
was begun isn't done again, and the owner is told that some of it may be
done already.

### Answers Sent as the Bridge Was Killed

A bridge killed after its chat service took an answer, and before the file
said so, leaves the answer to the next bridge, which sends it again. Each
part of a long answer is noted as it's sent, so at most one part comes
twice.

### Let Go or Out of Date

A message that was begun on by three bridges, each of which ended before
handing it on, is let go, and its sender told. A stop that was asked for
doesn't count. One that waited for more than a day is handed on with when
it came, so the agent doesn't take an old yes for a new one.

## Messages in a Paused Conversation

An owner's message to a paused or archived conversation stays in the file
until its harness takes it, where the harness doesn't keep it itself. Each
bridge that starts meanwhile says again that it waits. A message that came
in a command, as with `/work queue`, waits in memory alone and is lost with
its bridge.

### Held Messages as the Agent Pauses

At a pause of the agent, nothing is kept for the next bridge. The owner is
told once in each chat that what waited there is let go, and to send it
again.

### Held Messages Being Sent

A held message goes to the harness with the next one of its chat. If the
bridge stops after that and before the harness says it took them, the
message counts as begun. The next bridge tells its sender to ask about it.

## What a Crash Can Still Lose

Telegram gives a message again until it's told it was taken, so it loses
none. Slack tries again a few times, then gives up. Discord gives a new connection nothing it missed, and
`signal-cli` tells Signal itself, so one that either had sent, and the
bridge hadn't kept yet, is lost. A message that can't be written, as on a
full disk, is answered but not kept. One already kept isn't handed on
while the disk is full, and may be answered after a restart though its
sender was told it couldn't be.
