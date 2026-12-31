# Export Your Agent

**Export an agent you made to one archive file.** Give the file to your friends or your community. Whoever imports the archive gets a copy of their own, with an ID of its own.

```sh
lnk agent stop --agent link-up
lnk archive export --select agent.link-up
```

## Prepare an Agent for Someone Else

An archive holds everything the agent has, its chats and Home included,
and export lists what it holds before you send it. Share an agent you
made for sharing rather than the one you talk to every day, and read its
Home and instructions for anything private first.
[Prepare an Agent](worth-sharing.md#test-as-a-stranger-would)
shows how to try it as its recipient will.

### Leave Private Files Out

To keep something private out of the archive, leave it out as you export,
by adding `--without notes/private.md` to the command above. Your files
stay as they are. `--without` takes a file or folder by its path in the
agent's folder or its Home, once for each. It leaves out whole files, not
lines. Chats and memory can quote what you left out. `--without chats` and
`--without memory` leave out every copy of them, and any `--without` leaves
out memory's index, which is made again.

## What an Archive Carries

An agent's archive carries its whole state, its two folders under
`~/Link`: its settings and sandbox file from
`~/Link/Safe/Agents/<name>/`, and its instructions, skills, chats,
memory and Home from `~/Link/Agents/<name>/`. Its secrets,
connections' tokens, installed harness and approvals stay behind, since
none of them is under `~/Link`, and so do its ID and ports, which are
this machine's records. The turn it was in the middle of stays behind too.

### Messages Scheduled in a Chat

An archive keeps the messages scheduled for an agent, so nothing of the
agent is lost. An import leaves them out and says how many there were,
so an imported agent never acts by itself. The schedules in the agent's
specification go with it, and start when the agent does.

### Chats and Files Kept in a Database

What an agent keeps through a store driver, such as `sqlite`, goes as the
files its own folder would hold, and the database itself stays here. A
chat kept in a bucket is read from the bucket. Each chat arrives as a log
of its messages, and instructions, skills, and notes arrive as files in
the new agent's folder. Two chats whose names make one folder both
arrive, one under a name with a number added. The archive that `lnk agent
delete` makes holds the same, except what a bucket keeps, which stays in the bucket, and the
delete says so.

### Files an Agent No Longer Reads

Skills, instructions, and notes stay where they were when an agent's
specification changes where it keeps them. An export looks in the agent's
folder, its database, and its bucket. The ones the agent uses arrive in
their places, and the others arrive in a folder of the agent's own named
for where they were, such as `unread-from-sqlite`. The export names what is there. The new agent reads
none of them until you move them into place.

### Chats Without This Machine's Work

A chat records which work each model request and proposed call was part
of, naming the agent's ID, its session and its attempt on this machine.
Nothing reading a chat needs that work, so export carries each such chat
as a log of its events with that work left out, and an import reads
every event as it was written. A chat kept compact goes as that log
too. The chats on this machine stay as they are, as
[`archive.carry`](../../../../../tooling/archive/contract/docs/tooling/archive/more/questions.md#archivecarry)
describes.

### Schedules Go On

An agent's schedules come with what each has done: one that ran once
stays over, one you cancelled stays cancelled, and the rest go on.

## Stopped, Here, on Link Harness

Export reads files and nothing else, so it carries an agent only when its
files are all of it. A running agent is refused, naming `lnk agent stop`,
and so is an agent on a box or a cloud, and an agent on a harness other
than Link Harness, whose own state is in that harness's home. Its refusal
names [`lnk agent harness set link`](../harnesses/use/README.md), which
brings its chats and memory to Link Harness so it can be exported. A file
in its settings folder other than `agent.toml` and `sandbox.toml` is
refused too.

<!-- docs-tree:start -->
<!-- docs-tree:end -->
