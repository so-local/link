# Move a Team

Move a team and its shared folder to a cloud that hosts teams or to one of your boxes, or bring the complete team back to this computer.

## Move a Team to a Cloud That Hosts Agents

A cloud that hosts teams can move a team and its shared folder together:

```sh
lnk agent team move design my-cloud
lnk agent team move design@my-cloud here
```

### Its Copy and Switch

Run the first command on the machine holding all the team's own members.
The copy runs while they answer. The switch pauses every member, prepares
each member and the shared folder, then activates the complete team. A
failed preparation leaves the source authoritative. A message sent to a
member from the switch until the move is done waits, and its member
answers it once, where it landed.

### One Member Alone

A member, the lead too, moves alone only where its team's guarantees
hold: its ID and place on the roster, the team's one folder where it
stays, and the team's conversation. Before anything moves, the machine
running the move and the cloud ask each team kept there whether the
destination reaches its folder and conversation. A destination that
can't is refused with the whole team's command, such as
`lnk agent team move research <cloud>`, and nothing is paused.

### What Reaches a Team

A team kept on a machine is reached only there, so its members move
only with it. A team a cloud keeps reaches a member on a machine or box
through what that cloud's `agent-team list` names for it. Its folder
service keeps the folder, and its team relay keeps the conversation. A
copy of that team's file on a machine is never taken for a team kept
there. Another cloud that hosts agents runs neither for it, so a move
there is refused.

### The Team Goes Along

A move to a machine or box takes each such team with the agent, as the
machine running the move reads it from its cloud. The destination
writes the team's file to `~/Link/Safe/Teams/` and records its relay
and folder service in `~/.lnk/safe/agents/places/cloud-teams.toml`. Its runner
and files bridge there reach the team through them, and its grants come
from that file. A cloud that doesn't answer for a team recorded here
refuses the move, unless the agent goes to that cloud.

### Grants Derived Again

A member arriving where its team is kept keeps its place, and its grant
of the team's folder is derived again there from the team's current
file. An outside member gets what its roster entry grants. An own
member's grant is never taken from what the machine it came from says,
and the move says how to give it again with `lnk agent team add`.
Coming back, it gets again what this machine granted it when it left,
which the note of where it went keeps.

### Coming to a Machine Whole

`lnk agent team move <team>@<cloud> here` writes the team's file and
puts its shared folder in place before its members arrive, so each
member's grant is derived from that file. The cloud lists a team that's
moving out no more, so a member starting here reaches the team's folder
here, never through the cloud's folder service.

### Coming to a Machine

A team coming to a machine must contain only that account's agents. Remove
outside members first. The receiving machine chooses its own shared-folder
path under `~/Link/Teams/<team>/`; it never trusts a remote absolute path.

### Its Folder There

[`lnk storage push`](../../../../../storage/storage/docs/services/storage/guide.md#back-up) and [`lnk storage pull`](../../../../../storage/storage/docs/services/storage/guide.md#get-files-back) reach a hosted team's folder through
its hosting adapter, using its local `~/Link/Teams/<team>/shared` folder.
The cloud keeps a folder backup with `lnk agent team backup design --cloud my-cloud`
and restores it with `lnk agent team restore design --cloud my-cloud`.

### Who Reads Its Files

Anyone who can talk to a member can receive the shared files it reads;
an outside member's owner can read those conversations.

## Move a Team to Your Box

`lnk agent team move` takes a team to a box of yours when the cloud
account you name hosts no teams. Every member, the team's file and its
shared folder go to that one box. The box runs Local Link as this
computer does, so the team works there as a team kept on a machine:
members talk to each other on the box and share one folder.

```sh
lnk agent team move company --cloud gcp
lnk agent team move company --on gcp-1
lnk agent team move company --here
```

### Which Box Holds the Team

A cloud account's name picks your one box there, makes one when there's
none, and lists them when there are several, as
[Which Box](../move/README.md#which-box) says for one agent. `--on`
names the box. The box may hold other agents too. The box costs what
your cloud charges, and nothing else is billed.

### Before Anything Moves

The move checks the whole team before it pauses a member or makes a box.
Each refusal names its cause, and nothing changes.

- **Only your own members move.** An outside member refuses the move.
  Remove it first with `lnk agent team remove`.
- **A member moves with one team.** A member that's also on another team
  kept here refuses the move, naming that team. On the box it would lose
  that team's conversation and folder, which stay here.
- **One move at a time.** A team that's moving, or already on a box,
  refuses another move there.
- **Its folder is where Local Link keeps it.** A team whose shared folder
  you put outside `~/Link/Teams/<team>` refuses the move, so a folder you
  chose never moves aside or lands at another path.
- **Names stay unique on the box.** An agent or team of the same name
  already on the box refuses the move.

### Its Copy and Switch

The copy runs while every member answers. Each member's state goes as
[one agent's move](../move/README.md#keep-your-agent-answering-during-a-move)
sends it, and the shared folder goes beside them. Then every member
pauses. The team's file and folder land on the box first, so each
member's folder grant is derived there from that file. Each member
switches and starts. The team is on the box only once every member
answers there.

### What the Team Move Says

The move reads as one counted progress: a step that gets the box ready,
one that copies the team, and one for each member. What each step runs
on the box, a package manager's lines among it, shows only when the step
fails. The result names the box, its cloud and every member, once. Its
Next talks to the team there and brings it back. The move back ends the
same way, with a Next that moves the team to its box again. A team kept
here already refuses `--here`, saying so.

### Recover from a Failed Team Move

A step can fail, or the move can be stopped with Ctrl-C. Each leaves the
whole team answering here: members already switched are taken back, the
team's file and folder are removed from the box, and every member
resumes here. A box the move made is deleted with its disk. A box you
made stays.

### Recover from a Team Move Cut Off

A team move keeps one journal for the whole team, beside each member's.
A move cut off before it could say so (`lnk` killed, this computer off)
is finished or taken back for every member together. The next
`lnk agent team move` of the team, or `lnk agent start` of any member,
finishes it when every member answers on the box, and otherwise takes
the whole team back. One member is never finished alone.

### Its Memory Goes Along

The team's memory, when it's on, travels with the shared folder and is
defined on the box as it is here, so the team remembers what it
remembered here.

## Keep a Team on Your Box

While the team is on its box, this computer keeps word of it, reaches it,
and keeps it whole, until the team comes back.

### What This Computer Keeps

While the team is away, this computer keeps a record of it in
`~/.lnk/safe/agents/places/box-teams.toml`, which [Team Move Files](../state/team-moves.md) describes: the team's ID and name, the
box, each member, and the team's file as it left. The team's file here
is removed, so no command here acts on a stale copy. Each member leaves
the note one moved agent leaves.

### Its Folder Here Kept Apart

The shared folder here moves out of `~/Link/Teams` to
`~/.lnk/data/agents/move/team-<team>-<date>`, kept 30 days as a moved agent's
files are, so nobody edits a copy the team no longer reads.

### See the Team on Its Box

`lnk agent team list` lists the team with the box that holds it, and
`lnk agent list` lists each member on that box. Both ask the box. A box
that doesn't answer is listed from this computer's record and notes,
marked as not answering.

### Chat with the Team on Its Box

`lnk agent chat send --team company` here reaches the team's lead on the
box, through [`lnk box run`](../../../../../compute/box/docs/services/boxes/ssh.md#run-lnk-on-a-box), and prints its answer. A message sent during
the switch waits, as
[Chat During the Switch](../move/README.md#chat-during-the-switch) says.

```sh
lnk agent chat send --team company --message "What's our runway?"
```

A box that's stopped refuses the message, names [`lnk box start gcp-1`](../../../../../compute/box/docs/services/boxes/lifecycle/README.md#start-a-box)
and sends nothing, since starting the box bills.

### Change the Team on Its Box

On the box the team is a team kept there. Change it there through
`lnk box run`, as with any command on a box. Here,
`lnk agent team show`, `start` and `stop` go to the box. Commands that
change the team here (`add`, `remove`, `delete` and `memory`) are
refused and name the same command run on the box. A member alone never
moves. `lnk agent move here --agent ceo` is refused and names
`lnk agent team move company --here`. No new team here takes the name of
a team on a box.

```sh
lnk box run gcp-1 -- agent team add company --member analyst
```

The team comes back as the box holds it, a member added or a setting
changed there included. A member that isn't your own agent refuses the
way back before anything pauses.

### Box Stopped and Started

Stopping the box stops the team with it. Starting the box starts every
member again, as any agent on a box starts, and the team carries on.

### Bring the Team Back

`lnk agent team move company --here` brings the team back from its box.
The copy runs while every member answers there. Then every member
pauses, the team's file as the box holds it and the folder land here
first, and each member switches and starts here with the folder grant
this computer gave it when it left. Once every member answers here, the
box removes its copies and this computer's record goes. A failure leaves
the team answering on the box.
