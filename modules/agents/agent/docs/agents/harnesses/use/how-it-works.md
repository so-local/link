# How a Switch Works

**A switch copies each conversation out of one harness and into the next.** This page
covers the rare cases of [switching harnesses](README.md): long chats, chats
that split in two, and switches that stop partway.

## Two Harnesses, One Protocol

The [Agent Protocol](../../../../../harnesses/portability/contract/docs/agents/harnesses/more/agent-protocol.md)
explains the common conversation and state interface behind a switch.
Local Link compares the adapters' declared capabilities, captures supported
state, and starts the chosen harness through its adapter. Messages wait
for supported history to be imported before the destination receives
them. The agent's shared files stay available on this machine.

## Carry Your Conversations

For Link Harness, Hermes, OpenClaw, and DeepSeek, `set` asks the harness
it leaves for its state over the Agent State Protocol (ASP), and keeps
the state in your agent's folder (`harnesses/<name>.json`). Once the new
harness answers, it imports the conversations that went on elsewhere
since it last ran, and each chat follows its thread there. A message
that arrives meanwhile, typed or held by a channel during the switch,
waits for them.

### What You Say During a Switch

Your agent goes on answering while `set` asks its questions and installs
the new harness. Then a turn under way ends, new messages wait, and the old
harness is read once more, so what was said meanwhile comes along. If it
came to hold something you weren't asked about, such as a new schedule,
messages go through again while `set` asks. Then the old harness stops. A
no, a failure or a crash leaves no message waiting for the switch.

### Conversations Without a Chat

A conversation the old harness held without a chat, such as a Hermes or
DeepSeek session of your own, becomes a chat on Link Harness, OpenClaw,
Hermes, or DeepSeek Harness, the same one at every switch. `lnk agent
chat list` lists it, and `lnk agent chat send --chat chat:<id>` goes on
with it. The conversation keeps its own name too, so another harness
takes it back as the same conversation.

### Chats Found Twice

A later switch can find a chat twice, once in the harness that held
it and once in the harness that took it in. Both copies come as one
chat, the version the other went on from left behind, and a version
that parted from the other comes beside it as `<chat>~<harness>`. What you
said in the other harness itself joins the chat where the two line up, and
is otherwise a chat beside it.

### Wait Out a Harness's Install

The new harness's install and start, minutes for Hermes, count against
no deadline: it has five minutes from when it first answers to take the
conversations in. A try that fails while the harness answers says its
error as it happens, each error once, and the next try follows a second
later. A failed or expired transfer refuses messages until a successful
retry, so a timeout cannot start an empty conversation. The switch then
ends in an error, though the agent runs on the new harness, and names
`lnk agent harness set <harness>` to take the conversations in again.

### Carry Non-Text State

Switching compares full Agent Client Protocol (ACP) updates, including tools, thinking, and media.
Link Harness and Hermes keep imported updates exactly for export, with separate
native records for text, completed tool calls and supported media. Neither
executes a historical tool call. Native thinking and stored media are
included in their exports. [Link Harness's import](../../../../../harnesses/link/docs/agents/harnesses/link/more/acp/README.md#imported-conversations) describes the endpoint behavior.

### Agree to Named Omissions

Session support alone promises text. Before switching, `set` names the
non-text content the destination cannot use and asks for your agreement. In a script, it
requires `--yes`. Exact source updates stay in each harness's
snapshot. Thinking without a destination's native signatures, audio and
unsupported session metadata remain archival in Link Harness.

## Switch Back and Forth

Switching back finds the harness's own state in its home. Link Harness
and Hermes import portable messages into native history. OpenClaw and
DeepSeek retain the complete portable archive and supply bounded historical
context with the next turn. This continuation keeps existing native bindings
and reports the native state it cannot restore. Mini transfers user and
assistant text.

### Bounded Continuation

Portable context keeps the user's intent and corrections, current memory
revisions, and recent replies and tool evidence that fit. It names omitted
updates and warns that historical evidence may be stale. A failed native
resume also preserves its original binding.

### Conversations Too Long to Give Whole

A conversation of any length goes on. What doesn't fit of your own
messages, the oldest, is left out, and the chat says once how many. A very
long message is given its beginning and end, so that it leaves room for the
others. The archive keeps them all. When only what your agent remembers changed, the
harness is given that alone, since it has the conversation.

### Commands and History

A command such as `/clear` goes through by itself, and any history still to
be given waits for your next message. One that asks the model something, such
as a skill's, is part of the conversation like any message, and so is its
answer. When history still waits, the chat says that it was answered without
it.

### More Notes Than Fit

What your agent remembers takes at most part of what a harness is given, so
that a chat goes on however much there is. Link's own notes go first, then
those of the harness you left last: its general ones, then its daily ones
from the newest. The chat says once when some are left out or cut, and `lnk
agent notepad show` has them whole.

### Cleared Conversations

What was said before you cleared a conversation stays in its archive, which
keeps the chat's whole record. No harness's model is given it again: not
after a switch, a restart, or a session its harness lost. Type `/clear`,
`/new` or `/reset`, whichever you know: your harness is sent the one it has.
OpenClaw answers words typed after it, as in `/new fix the invoice`, so they
begin the new conversation.

### Conversations That Diverged

When the same thread continued separately in two harnesses, Local Link keeps
both versions rather than merging their messages. The destination's version
keeps the thread's name. The version brought in goes on a thread beside
it named for the harness it came from, `chat:k7m2p9q4r8s3~hermes`, which
`lnk agent chat show` reaches. On Link Harness the version beside isn't a
chat of its own, so `lnk agent chat list` doesn't show it. OpenClaw,
Hermes, and DeepSeek Harness list it as a chat. Every harness
that takes conversations in does the same, and `set` names each such
thread.

### Conversations Already Held

The destination does not import a conversation it already holds again.
A conversation that only went on in the other harness goes on in the
destination's thread.

### Switch from a Stopped Harness

Hermes, OpenClaw, and DeepSeek can export their native files and portable
archive while stopped. Their programs read those files, so `set` first installs a harness never
started here, such as one an agent was migrated onto, as a
start would. A harness without offline export uses its last
kept copy and says so. A failed live capture refuses the switch and
retains the running source.

### One Running in a Terminal

A switch while your agent runs in another terminal asks its questions and
reads the harness's state first, then stops the agent there as
`lnk agent stop` would. The new
harness starts in the terminal that ran `set`, or as a service without
`--foreground`.

### Files in a Harness's Workspace

The files you have in the old harness's own workspace are copied into your
agent's files folder, and none there is replaced. A file that's newer in the
workspace, or that's only there in a folder both have, stays where it is, and
`set` names it for you to copy what you need.

## Keep What Your Agent Remembered

What your agent remembered in a harness reaches Link Harness as part of
its notes, `memory/notes.md`, after its own and cut to at most half of
the room they leave. Each document is whole in
`memory/portable/harnesses/`, in your agent's own folder, for you to
open.

## Imported Schedules

Local Link keeps one copy of each schedule, in the agent's specification. It
clears the harness's copy first, so no schedule fires twice. Switching back
writes no schedule into the harness.

### Repeat a Switch Safely

A repeated switch or interrupted import binds each source job to the
same stable schedule identity. The display name is not the identity: two
schedules with one name both arrive, the second with its job's name after
its own, which the question shows.
Owner edits to an imported definition survive a later native export.
Each firing has a separate occurrence reference, retained across delivery
retries, and reaches the agent as input from a schedule. A scheduled firing has no
authority to act as an owner message or answer an owner question.

#### Imports That Can't Finish

An import that can't be finished brings nothing and leaves nothing to
finish later, so it never keeps your agent from starting.

## Understand Switching Details

The trust placed in a harness, and the sandbox around the harness, are in [Security](security.md). Adapter configuration and state transfer are in [Decisions](decisions.md). Incompatible harnesses and denied requirements are in [Troubleshooting](troubleshooting.md).

## Manage the Installation

Inspect installed harnesses, change shared grants, run a sandbox diagnostic, and review what removal deletes with [Manage a Harness](harness/README.md).
