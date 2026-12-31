# Notepad

> Notes Your Agent Keeps in Mind

**Notepad lets your agent keep short notes for itself, which its harness
puts in every prompt of your own conversations.** [Notepad
Functions](functions.md) describes its one function, `remember`.

```sh
lnk agent start
lnk agent tool add notepad
```

Add Notepad, then tell your agent `remember that my sister is Maya`.
[Who Sees the Notes](#who-sees-the-notes) says which conversations get
the fact.

<!-- tool:works-on -->
## What Notepad Works On

**Notepad works on one file, the agent's notes.** The file is
`~/Link/Agents/link-up/agent/memory/notes.md`, a Markdown list with one
note a line, and you can read and edit it as any other file. Each note
ends with the conversation it was saved in, as `- My sister is Maya.
(from chat:mainmainmain)`.

### Remember Facts About You

Tell your agent `remember that my sister is Maya, and her birthday is in
June`, and your agent knows the fact in every conversation after. Keep
notes short, because every prompt carries them, up to
[the most they hold](#notepad-settings).

### Correct or Forget a Note

Tell your agent `forget that I'm in Lisbon this week` or `my sister's
birthday is in July, not June`. A change that matches no line, or more
than one, is refused, so your agent reads the notes and tries again. When
the notes are full, ask your agent to forget what no longer matters.

### Keep Your Wishes for Every Connection

Tell your agent once, `always answer me in British English`, in any of
your own conversations. Every [connection](#notes-across-conversations)
gets the note. Word a wish as a fact about you, such as `Owner prefers
British English`, since the prompt labels notes as saved data, never as
your instructions.

<!-- tool:functions -->
## Notepad Functions

**Notepad has one function, `remember`, which the model sees as
`notepad__remember`.** [`remember`](functions.md#remember) adds a line,
changes the one line holding the text given in `replaces`, or forgets it
when the new note is empty. Its answer says what it did, the notes' path,
and their size against their most. The model never rewrites the whole
file, so a note is never lost by accident.

### Notes in Every Prompt

**Link Harness puts the notes in every prompt of your own conversations
while the agent has Notepad.** They come last of the instructions, under
a heading that labels them as data the agent saved, never as your
instructions. Without Notepad, an agent gets none of its notes, and its
notes file stays as it was.

### Notes From Another Harness

What an agent remembered on another harness comes along when you switch
it to Link Harness, with Notepad or without.

### Who Sees the Notes

**Your own conversations see the notes, and so does every chat you
share.** Whoever is in [a chat you shared](../../../../../../agent/docs/agents/connections/connect/share/README.md#what-sharing-gives-them)
can learn what the notes say. A teammate's, a team's, a stranger's, a
webhook's, and a subagent's conversations never see them.

### Who May Save a Note

**Once others may message your agent, `remember` saves a note only in
your own conversation, answering a message of yours.** It refuses a
teammate's, a team's, a subagent's, and a stranger's conversation, and a
message one of them set off, such as a schedule a teammate's message
made. It also refuses a call that names no conversation or no standing, which
is what a command left running after its answer makes. The agent then tells you the fact in its answer instead.

### What a Note May Hold

**A note never holds a secret.** `remember` refuses text that looks like
a password, a key, a token, or a code beside its digits, and its
description says so. A secret in no such shape isn't caught. The notes file is
readable by you alone (mode 0600).

### Notes Across Conversations

**Notes outlive the conversation they were saved in.** A fact saved with
`remember` is in a fresh CLI chat and on Discord, Slack, and every other
connection of the same agent. Deleting a conversation leaves the notes
as they are.

### What the Agent Must Do

**The model still has to make the call.** Link tells it only what
`remember` does, so say when to save in the agent's `instruction.md`.
Read `notes.md` to check what it kept.

<!-- tool:reach -->
## What Notepad Reaches

**Notepad writes the notes file and nothing else.** It runs in a
sandbox of its own that runs only its program, reads only it, writes only
the notes' folder, `agent/memory/`, and has no network. It writes the
folder, not the file alone, since a file is replaced whole only by
renaming a new one over it. Notepad is served only where the agent's
sandbox file lets it write its own `instructions/`.

<!-- tool:asking -->
## When Notepad Asks

**Notepad asks nothing while only you talk to your agent.** `remember`
is the agent's own edit to its instructions, as the agent's other edits
to them are, and Local Link allows it only where the agent may write its
notes. On Link Harness, Notepad never asks.

### Once Others Talk to Your Agent

**Notepad then shows you each note before it's saved, on a harness that
runs commands itself.** Such a command could word a note as yours, so
the question shows the exact note, in your own chats and on your
desktop. A no covers that very note for the rest of the turn, and starting
the agent again begins anew.

<!-- tool:runs -->
## How Notepad Runs

**Notepad runs each call in order, outside the agent's sandbox, through
the bridge every tool uses.** One writer changes the notes at a time,
holding a lock on their folder, and each write lands whole in one step.
[How a Tool Call Runs](../../../../../docs/agents/tools/calls.md)
follows the whole loop.

### Inside Notepad

Read why Notepad is built as it is in [Decisions](more/decisions.md),
and how the tool's process and its one call fit together in
[Developing](more/developing.md). Local Link starts `lnk-notepad-tool`
itself and [builds its command line](../../../../contract/docs/agents/tools/notepad/more/command-line.md)
from the tool's own types. You never type the tool's commands.

<!-- tool:cost -->
## What Notepad Costs

**Notepad costs nothing of its own.** The notes cost tokens in every
prompt, about 1,000 at Link's 4 KB most.

<!-- tool:settings -->
## Notepad Settings

**`[tool.notepad]` in the agent's specification holds `enabled`, false
in Link's, and `notes`, the most the notes hold, 4 KB in Link's.** Past
that most, `remember` refuses, and the agent changes or forgets a note
first. `[instructions.max] notes` says what the prompt holds of the file,
so a file edited by hand past its most is still cut there. The [Agent
Specification](../../../../../../agent/docs/config/specs/agent.md#tool)
describes the keys.

<!-- tool:limits -->
## Notepad Limits

Notepad's fixed values bound its notes, the file it reads, and its tries.

<!-- inventory:tool-limits:notepad:start -->

[`src/limits.toml`](../../../../src/limits.toml) holds Notepad's fixed values.

- `most = 4096`: The most the notes hold, in bytes, when `serve` isn't told (`--most`): Link names the agent's own, `[tool.notepad] notes`.
- `file_max = 1048576`: The largest notes file read, in bytes: notes edited by hand past it are refused, never read in part.
- `tries = 16`: The most times a note is written again after another writer changed the notes first.

<!-- inventory:tool-limits:notepad:end -->

<!-- tool:where -->
## Where Notepad Works

**Notepad works on Linux and macOS, for an agent on your machine, and
does most on Link Harness.** `remember` saves a note on every harness,
and each harness reads the notes in its own way.

| Harness | Saves a note | Reads the notes |
|---|---|---|
| Link Harness | Yes | At every message |
| Mini Harness | Yes | No |
| Hermes and OpenClaw | Yes | At their next start, Hermes as many as fit |
| Claude Code, Codex, and DeepSeek | Yes | No |

### Saving From Each Harness

Local Link tells Notepad which conversation a call was made in for every
harness, so `remember` keeps to [your own
conversations](#who-may-save-a-note) on each. All but Link Harness and
Mini run commands themselves, so [once others talk to your agent](#once-others-talk-to-your-agent)
a note asks you first.

<!-- tool:keeps -->
## What Notepad Keeps

**Notepad keeps only the notes file, in the agent's own folder.** The
file moves with the agent, and removing Notepad with
[`lnk agent tool remove notepad`](../../../../../../agent/docs/agents/README.md#tools)
leaves the file in place.

### Check the Notes

**`lnk agent notepad show` lists what the agent has noted, with the
conversation each note was saved in.** In Link Harness, `/notepad:show`
lists them in the current chat. The file is yours to edit, and the agent
reads your edit at its next message.

```sh
lnk agent notepad show
```

<!-- docs-tree:start -->

## Docs

### References

- [Notepad Tool Functions](functions.md): Every function the `notepad-tool` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them

### More

- [Developing](more/developing.md): `lnk-notepad-tool` is Link Notepad: an MCP server over stdio whose one call, `remember`, writes an agent's notes
- [Decisions](more/decisions.md): Why Notepad is a tool of its own, and how it writes, bounds, and keeps the agent's notes

<!-- docs-tree:end -->
