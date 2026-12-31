# How a Move Works

**A move copies most of your agent first, then pauses the agent to switch.**
This page covers the two phases, what changes while your agent is away, and
hosted agents. [Move Your Agent](README.md) has the commands.

## Keep Your Agent Answering During a Move

A move copies most state while the agent runs, then pauses the agent for the switch.

### Copy While the Agent Runs

The agent's files and its memory's index go to the new machine while the agent runs
as before. To a box or this computer, what the harness knows goes too.
The move shows how many files and bytes it has copied. An index memory
keeps writing as it's copied goes in the switch instead.

### Switch to the New Machine

The agent pauses. Its connections stop reading, and the agent finishes the
turn it's in, for a minute at most. What changed since the copy goes next,
with the agent's settings, connections, scheduled jobs, and the day's count.
A schedule that ran its one time or was cancelled stays over.
Then the agent starts on the new machine. The move reports the switch duration, which depends on the changed state,
destination startup, and network.

### Don't Start a Paused Agent

A start typed on a box while the agent is paused there ends the pause,
so an agent whose move was lost is never stuck. During a move that's
going on, it leaves the agent running in both places. The move then says
its copy on the box couldn't be removed and why. The next `lnk agent
move` or `lnk agent start` of the agent here stops that copy and removes
it.

### Move an Agent Running in a Terminal

An agent running in a terminal (`lnk agent start --foreground`) moves the
same way: the pause stops it there, as `lnk agent stop` would, and it
starts on the new machine in the background. A move that fails after
the pause starts it again here in the background.

### Move Through Each Place's Storage

Conversations, their tool restrictions, and memory's notes move through each
place's storage contract. The receiving machine uses the places it supports,
and the agent's storage requests stay in its specification for the next move.
Local Link streams Home with bounded buffers, including a large individual file.

### Send a Message During the Switch

A message sent during the switch, on a connection Local Link carries for the agent,
follows that connection's retention and reconnect limits. The agent answers it
where the agent resumes, when the platform can deliver it. A
harness that reads a connection itself takes what comes there as it
always does.

#### Answers and Messages That Wait

An answer not sent yet moves with the agent and is sent from where it
answers next; a message a cloud held for it is given there. A cloud that
hosts agents keeps both until the agent is on a computer or box of yours.
A held message from another machine is given as a chat member's, never as yours.

### Chat During the Switch

`lnk agent chat send` and `lnk agent chat send --team` follow the agent. A
message sent while the agent is paused for the switch, or that the cloud it's
moving to or from refuses for now, waits for up to ten minutes. Local Link sends it again where the
agent is once the agent lands, or at the time the cloud said it may be sent again. Nothing was taken until then,
so the agent answers once, seconds later, wherever the agent ran.

## What Changes While Your Agent Is Away

An agent that comes back brings most of what happened on the other machine, and
keeps what only this computer may decide.

### Settings Changed While Away

An agent comes back with the settings changed while it was away, and the
move names each one. What could open this computer stays as it was when
the agent left: whether it has Link MCP, which chats and people may
message it, which tools a stranger may have it use, whether it makes
recurring schedules without asking, which program its browser starts,
and what a question you leave unanswered becomes. A
connection made while it was away is left out, and
[`lnk agent connect`](../../../../connections/docs/agents/connections/README.md#connect-an-app) makes it here.

#### Agents New to This Computer

An agent that never ran here brings its connections, each named with who
it lets message the agent, and has Link MCP off.

### Messages Scheduled While Away

An agent comes back with the messages scheduled for it. The move says
each one made or changed while it was away: when it's sent, what it says,
and where its answer goes. An answer that would go to a chat the agent
wasn't in when it left comes to you instead. The move names a teammate it
goes to, its model, and its tools.

### Goals That Come Back

The move says each goal the agent is still working toward, in every
conversation of a chat. `/goal --clear` ends one in the conversation the
chat is on, and [`/chat:resume`](../../../../harnesses/link/docs/agents/harnesses/link/commands/chats.md#resume-an-earlier-one) lists the others.

### Harness-Only State

A harness's own home comes back from a box or another machine as it was
there. The move doesn't list what's in that home, such as hooks, plugins, and MCP
servers the harness keeps for itself. They run again with the agent, in
the agent's sandbox, and reach only what the agent may reach.

### Service Your Agent Acts As

An agent keeps the service it acts as, the principal your secrets are
given to. An agent coming back acts as the service it left with. An agent new to this computer whose cloud keeps its service
gets a new service here as it arrives, before anything of the agent is
kept.

### What Your Agent Learned on Other Harnesses

What the agent learned on [harnesses it used before](../harnesses/use/README.md#what-comes-along)
goes too, so it remembers the same there. When an agent comes back without it, this
computer puts back what the agent left with, for as long as its files are kept.

### Folders the Agent Works In

If an agent worked in one folder of its Home, the rest of that Home stays on
this computer while the agent is away, and is put back when the agent returns.
An agent you gave a folder on the box outside its Home works in its Home here,
until you name a folder with `lnk agent start --run.files`.

## Choose the Size of the Box

`move` makes a box at the cloud's default size. For another size, such as a
small machine for an agent that runs no programs, make the box first. Give an
agent on Hermes 4 GB of memory and a disk of 40 GB (`--machine.disk.min 40GB`),
where Hermes takes about 10 minutes to install. A smaller box is slower, and
its disk can fill up.

```sh
lnk box create gcp --name gcp-1 --machine.gcp.size e2-small
lnk agent move --cloud gcp --agent main
```

## Keys and Setup Lines on a Box

This computer notes each box
[the keys went to](../../../../../security/secret/docs/config/secrets/README.md#copies-elsewhere),
for [`lnk secret delete`](../../../../../security/secret/docs/config/secrets/README.md#an-agent-that-leaves).
A box's own setup and the agent's start there show their lines only when they
fail.

## Back from a Box, Nothing Stays There

Moved back here with `--here`, the agent leaves no note on the box, so
the box's own `lnk agent list` no longer lists it. The bridges and
shared tools on the box end once no agent there is left to use them.

## Move from Your Image with the Buckets

The agent's
[buckets](../../../../../storage/storage/docs/services/storage/README.md#back-up-an-owners-folder) go
with an agent that moves to a new box made from
[your image](../../../../../compute/box/docs/services/boxes/README.md#save-a-box-as-an-image), so
[`lnk storage push`](../../../../../storage/storage/docs/services/storage/README.md#back-up-a-folder) of its files works there. A move with `--image`
starts that new box even where you have a box already.

## Agent Protocol

The [Agent Protocol](../../../../harnesses/portability/contract/docs/agents/harnesses/more/agent-protocol.md)
explains how Local Link controls the harness and carries supported state.
A machine move also transfers workspace files, shared collections,
and the native paths the harness's adapter declares. The destination installs
and configures the same harness, which can resume native history
without importing it from another harness. The [comparison](../../../../../../interop/agents/harnesses/docs/agents/harnesses/adapters/compare.md#native-history)
distinguishes native-data moves from conversation transfer.

## Hosted Agents

A cloud that hosts agents takes a move through the account's adapter, and keeps
your agent's folders reachable while the agent is there.

### Hosted Files and Chat

While your agent is hosted, push new local files to its Home, pull its files back to
this computer, and chat through the same account. Bring the agent back after
those operations. Once the agent returns, its Home is local again. The
files you pull stay the hosted agent's: `lnk agent list` shows the agent
once, where it's hosted, never a second agent here. Deleting the hosted
agent deletes that copy too, as its question says first.

```sh
lnk storage push ~/Link/Agents/main/home/taxes
lnk storage pull ~/Link/Agents/main/home
lnk agent chat send --agent main
lnk agent move here --agent main
```

### Move in Two Phases

A hosted move goes in the same two phases, through the account's adapter.
The cloud may refuse a move, and the move then says why and when the
next one is allowed. `lnk agent list` shows the agents each such account
hosts.

### Reach the Hosted Folders

While your agent is hosted, its Home, instructions and skills are there
too. [`lnk storage push`](../../../../../storage/storage/docs/services/storage/README.md#back-up-a-folder)
and `pull` reach them from its folder here, `~/Link/Agents/main`, laid
out as on a machine: `home/`, `agent/instructions/` and `agent/skills/`.
Each file goes through the same adapter, as one of storage's file
actions the account checks as yours, and only what differs moves. The
account keeps text files alone, so a push refuses a file that isn't
text by name.

### Deliver Messages Held During the Pause

Messages that came while the agent was paused are handed to the agent
where it went, only from the senders its connection is paired with. Local Link keeps them with
the agent's settings, only yours to read, until the agent is given each one. An agent
moved with `--no-start` answers them when it starts. A message the agent is never
given there (a connection Local Link doesn't carry for the agent) is shown to you
whole, in the move or in `lnk agent deliver`.

### Deliver Only to the New Generation

Each held message names the move whose switch made the agent's new
generation, and the agent records the move it arrived by. `lnk agent
deliver` gives a message only to that generation; one held for another
move, such as a copy the move left or a later move's, is shown and never
kept. Deleting the agent takes these held messages too, since the file is
named by the agent: left behind, it would be given to a new agent of the
same name.

### Chat with a Hosted Agent

`lnk agent chat send --agent main` talks to the hosted agent through the same
adapter, on the same `link` threads, and shows the answer as it comes. An
answer nobody waited for (one you stopped waiting for) stays in
the conversation there and isn't handed to your next chat. An account
whose adapter doesn't carry chats says so.

### Find the Adapter Reference

[Adding a cloud](../../../../../../docs/more/developing/modules.md#adding-a-cloud) lists
what such an adapter answers, and [Accounts That Host
Agents](../../../contract/place/docs/agents/more/interface/contract/hosting.md) each command.
