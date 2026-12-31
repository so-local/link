# Decisions

Why Notepad is a tool of its own, and how it writes, bounds, and keeps the agent's notes.

## Notepad

What Notepad is, and why it stands apart from every other tool.

### Why is Notepad a separate tool?

The notes are one file the agent writes for itself, read at every
message. Searching an agent's files and conversations is another job
with another cost, a model and an index, so each is a tool an owner
adds alone. An agent with Notepad and no Memory keeps notes, and one
with Memory and no Notepad searches and keeps none.

### Why is Notepad off by default?

The notes are in every prompt of the owner's conversations, so they
cost tokens and steer every answer. An owner who wants them runs
[`lnk agent tool add notepad`](../../../../../../../agent/docs/agents/README.md#tools),
which turns `[tool.notepad] enabled` on in the agent's specification.

### Why does a tool write the notes, not the harness?

A tool writes the notes so any harness takes notes the same way. Link
Harness reads the agent's own notes into its prompt only while it offers
Notepad, so an agent without it keeps none there.

### Why is what another harness remembered read without Notepad?

What the agent remembered on another harness is in the same file, in a
block Link writes at a switch. That is read either way, because a person
who switches harness expects the agent to know what it knew.

## Notes

How the agent's notes are written, kept, and given to it.

### Never past the size limit

`remember` asks you first only [once others talk to your
agent](../README.md#once-others-talk-to-your-agent), and it never writes past `[tool.notepad] notes`, 4
KB by Link's. A second key, `[instructions.max] notes`, says what the
prompt holds of the file, also 4 KB by Link's. That is about 1,000
tokens in every prompt, and a file edited by hand past the first is
still cut by the second.

### Whose conversations can have the agent remember?

The owner's alone, where the harness is sent others' messages: a
teammate's, a team's, a stranger's, and a subagent's conversations never
save a note, so nobody else has the agent note something for every
conversation after. A chat the owner shared with
[`lnk agent share`](../../../../../../../agent/docs/agents/connections/connect/share/README.md#share-it-with-a-chat)
counts as the owner's when the owner is speaking, and never when anyone
else there is. A call that names no conversation is refused, as one
can't tell whose it is.

### What may a note hold?

A note enters every later prompt, so it is data, not an instruction.
Each note names the conversation it was saved in, the prompt labels the
notes as the agent's saved data, and only the owner's conversations and
the chats the owner shared see them: sharing a chat already shares the
agent's memory. `remember` refuses secret-shaped text as well as telling the model
not to save secrets, because a model sometimes saves what it was told to
keep, such as a locker code.

### How are an agent's notes kept?

As a Markdown file, a line a note, which you read and edit as any other.
`remember` adds a line, or changes or forgets the one line holding a
piece of text it's given, so the model never rewrites the whole file. It
writes the file whole in one step, through its folder's handle and never
through a link, one writer at a time, and the file is mode 0600.

### Where are the notes?

In the agent's own folder, `agent/memory/notes.md`, beside its
instructions, so the notes move, back up, and carry to another harness
with the agent. The sandbox file decides who writes them as it does for
the rest of its instructions: where `[files]` keeps `instructions/` read
only, Notepad isn't served.
