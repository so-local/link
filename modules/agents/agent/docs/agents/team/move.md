# Move a Team

**Move a team and its shared folder to a cloud that hosts teams or to one of your boxes.** You can also bring the complete team back to this computer.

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

### When the Cloud Can't Say How It Ended

A switch can fail while the cloud can't say whether it has the team. Every
member then stays stopped here, so none answers in both places, and this
computer keeps the move. The next `lnk agent team move` of the team, or
`lnk agent start` or `lnk agent move` of a member, asks the cloud again.
The whole team answers here once the cloud says the move is over, or there
if it had switched. While the cloud can't say, nothing starts. A move cut
off at its switch (`lnk` killed, this computer off) ends the same way.

#### Team Coming Home

A team coming home stays stopped in the cloud from its switch. When the
move fails and the cloud can't say the team answers there again, what
came here is kept, stopped, and deleted only once the cloud says so.
Bringing the team here again asks first.

#### Cloud That Never Says

A cloud that deleted the team since, or whose account is gone, can never
say. A refused start then names `lnk agent start --anyway --agent
<member>`, as for [one agent](../move/troubleshooting.md#start-your-agent-here-anyway).
It starts every member that's here.

### One Member Alone

A member, the lead too, moves alone only where its team's guarantees
hold: its ID and place on the roster, the team's one folder where it
stays, and the team's conversation. Before anything moves, the machine
running the move and the cloud ask each team kept there whether the
destination reaches its folder and conversation. A destination that
can't is refused with the whole team's command, such as
`lnk agent team move research <cloud>`, and nothing is paused.

### What Reaches a Team

A team's conversation stays where the team is kept, so a member moves
alone only to that place, whoever keeps the team. A team kept on a
machine is reached only there. A team a cloud keeps names its folder
service in that cloud's `agent-team list`, which reaches the folder from
a machine or box, but nothing carries the team's conversation away from
that cloud. A member's move alone to a machine, a box or another cloud
is refused with `lnk agent team move <team>@<cloud> --here`. A copy of
that team's file on a machine is never taken for a team kept there.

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
It takes only the team you asked for, by name and ID, and replaces no
team here. A folder left under the team's name is put aside.

### Its Folder There

[`lnk storage push`](../../../../../storage/storage/docs/services/storage/README.md#back-up-a-folder) and [`lnk storage pull`](../../../../../storage/storage/docs/services/storage/README.md#restore-files) reach a hosted team's folder through
its hosting adapter, using its local `~/Link/Teams/<team>/shared` folder.
Each stream names the team by its ID, `group:<id>`. A pull refuses a
stream that names another owner.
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
- **The box has a Link home of its own.** [A box that uses this
  computer's home](../move/troubleshooting.md#box-that-uses-this-computers-home)
  refuses the move.
- **Names stay unique on the box.** An agent or team of the same name
  already on the box refuses the move.

### Its Copy and Switch

The copy runs while every member answers. Each member's state goes as
[one agent's move](../move/how-it-works.md#keep-your-agent-answering-during-a-move)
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
finishes it once the first member was asked to start where the team went,
or every member answers there, and starts those who are stopped.
Otherwise it takes the whole team back. One member is never finished
alone. What each harness needs there is asked before any member starts.

#### Copies Left on a Silent Box

If the box doesn't answer as the move is taken back, the team answers
here, and its stopped copies there are removed once the box answers. Until
then its members start as usual, and the team can't move again.

#### Box the Team Left Is Gone

When the box the team was leaving is gone, each member whose copy arrived
whole stays where it came, stopped, and the move is finished there. One
that hadn't arrived is named, with the command that restores its backup.

#### Its Folder on Either Side

The team's folder goes from one side only once the other says it has the
team. If you delete the team on one side before a cut move ends, the
folder on the other stays, and the command says so.

#### Deleting a Member

Deleting a member of a team that has just come home from a cloud finishes
that move first, and starts nobody. `lnk agent team start` starts the
others.

#### While a Member Is Busy

A team's unfinished move is ended only when no member is being moved,
migrated or deleted. Until then, starting a member or moving the team is
refused, and the message names the member that is busy.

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
[Chat During the Switch](../move/how-it-works.md#chat-during-the-switch) says.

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
changed there included, and the move says each change. Link MCP, the
tools strangers may use, a member's Home, and what a question you leave
unanswered becomes stay as this computer last had them. A member that isn't your own agent refuses
the way back before anything pauses.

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
