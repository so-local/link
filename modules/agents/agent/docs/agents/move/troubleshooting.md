# Troubleshooting

What to do when [a move](README.md) doesn't go as it should, or your agent on a box
has no internet. Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk agent show
```

## `start` says your agent runs on a box

Bring it back first, then start it here.

```sh
lnk agent move here --agent <name>
lnk agent start
```

### `start` says an earlier move may have started it on a box that doesn't answer

[Start the box](../../../../../compute/box/docs/services/boxes/lifecycle/README.md#start-a-box) if it is stopped, then start the agent
again, so the move is finished or taken back.

```sh
lnk box start <box>
lnk agent start
```

## A move asks which agent

With several agents and none named, nothing moves. The answer lists
each agent the move could take, by the name you type for it, with the
command that moves it, and the team's own move first when they're all
one team's members, since a team moves whole. An agent already where
you asked it to go isn't listed.

### `move` refuses a name

Local Link refuses a name that is both a box and a cloud account, and the
refusal gives both strict forms to choose from. The name after `move` is always
the place, so the agent is named with `--agent`. A name there beside `--on`,
`--cloud` or `--here` is refused, and the refusal gives the command with
`--agent <name>`.

## A move says the agent is in another format

[Upgrade](../../../../../../docs/more/modules/guide.md#upgrade) both machines, then move again: both ends must
speak the same format.

```sh
lnk upgrade
```

## A move is refused by where it's going

The place it's going says why it refused, and when the next move is
allowed: move again then.

### A move says a migration isn't finished

An agent half brought into Local Link doesn't move or back up: finish the
migration with the command it gives, or clear it with `lnk agent delete`.
An agent a move left unfinished doesn't migrate either: `lnk agent start`
ends the move first. Nor does one on another machine: bring it home first.

## A move couldn't reach your box

The move says why, from what the box's cloud says of it and what SSH
said. A box that's stopped is started with [`lnk box start <box>`](../../../../../compute/box/docs/services/boxes/lifecycle/README.md#start-a-box). A box
that runs but whose SSH port this computer can't reach is behind a
network that blocks SSH: `LNK_BOX_SSH=tunnel` reaches it through its
cloud's tunnel over HTTPS. A box that isn't one of your boxes any more
was deleted. A box a move made for itself that it couldn't set up is
deleted before the move ends, so nothing bills.

### A move says both places carry the same installation ID

The box and the place your agent runs share one Link home, or one is a
copy of the other, and nothing changed. Move to a box in a cloud account
instead.

#### Box That Uses This Computer's Home

A move needs a machine with a Link home of its own. [A box on this
computer](../../../../../compute/box/docs/services/boxes/README.md#make-a-box-on-this-computer)
has no Link home of its own: it runs commands with yours, where your agent
already is, or can't run `lnk` at all. So a move there, or an agent made
there, is refused and nothing changes. The same goes for any two
places that share one Link home, such as a box named twice or a home
that's mounted on both. Local Link tells by the installation ID in each
home, never by a name or a path.

#### Copied Home

A home you copied, or a machine cloned from its disk, keeps the ID it was
copied with, so a move between the two is refused too. A box Link makes
has an ID of its own, one made from an image included: move there.

### A box made for a move couldn't be deleted

The box still bills. The reason [`lnk box delete`](../../../../../compute/box/docs/services/boxes/lifecycle/delete.md#what-deletion-does) gave is printed above
the warning. When an agent may live only on the box, run the
`lnk agent start` it names first, then delete the box.

```sh
lnk box delete <box>
```

## A move stopped partway

Move again to the same machine: only what's missing is sent, whether the
move stopped in its copy or in its switch. A box made for the move is
deleted when it fails, so a move to a new box sends everything again. A move back to a machine the agent left in the
last 30 days sends only what changed since.

### What Stays at a Failed Move's Destination

The files copied there wait for your next try, so it sends only what's
missing. Memory's index waits with them, and it holds words from past
conversations. No key, connection, conversation of its own or setting
stays. The files and the index go once the agent moves there, or after
seven days, when an agent there next starts or moves.

### Read an Interrupted Move

A stopped move ends saying it was interrupted, naming the agent: "work's
move was interrupted (Ctrl-C, or its terminal closed)". It never blames
the step the stop cut off.

### What Ctrl-C Says

Once there's something to undo, Ctrl-C says at once where the agent stays
and which box goes. A second Ctrl-C quits and names what's left, such as
[`lnk box delete gcp-1`](../../../../../compute/box/docs/services/boxes/lifecycle/delete.md#what-deletion-does). One move runs at a time.

## A move says the agent came but didn't answer

Read its logs on the box, where it came and stopped: `lnk box run
<box> -- agent log show --agent <name>`.

### A move says the agent didn't start on your box

The report ends with the last lines the box's own failed step wrote,
such as its sandbox refusing a program, and its record holds them, so
[`lnk issue create`](../../../../../../core/cli/docs/tooling/issue.md#report-a-bug) reports them too. The agent answers here again as it
was, its settings and its identity together, and `lnk agent start`
starts it. A box made for the move is deleted. `lnk agent create work --on gcp-1` that fails on its
box does the same, as
[Why a Box's Command Failed](../../../../../compute/box/docs/services/boxes/ssh.md#why-a-boxs-command-failed)
says.

## `move` asks for a key

The box can't reach your local model: give a hosted key, so the agent
has a model where it goes.

## Recover from a Move Cut Off

A move can be cut off before it could say so (`lnk` killed, this
computer off or asleep too long). The next
`lnk agent move` or `lnk agent start` of the agent on this computer finishes
or takes back the move. It finishes the move once the agent was asked to
start where it went, or answers there. Otherwise it takes the move back
and removes the copy there.
This holds whichever way the move went, to a box or home from one, and
whatever step it was cut at, from the copy to just after it switched.
Typing the same move again finishes it, and the agent is listed on one
machine throughout.

### Agent That Had Started at the Destination

From the moment the move asks for the agent's start there, the copy there
is the newest: it may have worked since. The move is then only ever
finished, so what the agent learned there stays, though the box started
again or the agent was stopped since. An agent found stopped there is
started, or the command says it's stopped and what starts it.

### Recover from a Box That Stops Answering

Local Link removes the agent's copy on a box that stopped answering once
the box answers again. The agent may have started on a box that
doesn't answer. Then it stays stopped here, so it never answers in both places.
On a box that's gone, the agent answers here, from the copy it left.
What it did on the box since is lost, and the command that ends the move
says so.

### Start Your Agent Here Anyway

A cloud account that hosts agents says how a move that lost its answer
ended. One that deleted your agent since, or that you erased, can't say,
and this computer may hold the last copy. `lnk agent start` still
refuses, since the agent may run there, and names the way on:

```sh
lnk agent start --anyway --agent main
```

The account is asked once more, and believed when it says it has the
agent. When it can't say, the agent starts here and the move is
forgotten. The agent could then run in both places and answer the same
people twice, so delete it there if you still find it there.

### Copy That Came Home

A move home that fails after your agent's copy came keeps that copy,
stopped, until the account says the agent answers there again. Only then
is it deleted here.

## Box Your Agent Left Is Gone

Local Link removes a copy only once it knows another whole one exists.
When the box an agent was leaving is gone, a copy that arrived whole
stays, and the next start or move finishes the move there, here or on a
second box. While a box doesn't say what it has, both copies stay
stopped.

### What a Place Must Say First

A copy goes only once the place with the other one answers, in the same
command, that it has the whole agent. What an earlier command heard isn't
enough. A copy whose removal has begun never counts as whole again, so a
move cut then is only ever finished.

### Box Has Lost Your Agent

A box that answered during the move may not have the agent when it's asked
again. The copy here is then kept, stopped, and the refusal names
`lnk agent start --anyway --agent main`, which starts it here.

### Stopped Copy at the Destination

An agent that arrives where a stopped copy of it was left takes its place.
The move says where that copy and its memory are set aside for 30 days.

### Move Cut While Copying

A move cut while it was still copying leaves what came in
`~/.lnk/safe/agents/transfers/receiving` where it was going. Cut as the
agent is put in place there, it isn't whole there and won't start: `lnk
agent start` on the computer that moved it ends the move. If that computer
is lost, `lnk agent delete` where it was going removes what came.

### Box Deleted in Your Cloud

A box deleted in its cloud's console after a move finished took the
agent with it. The next command about the agent says so in one line,
"main was on your box b1, which its cloud no longer has", and names
`lnk agent restore --agent main`. The restore brings the agent back
here when `lnk agent backup` saved it to its bucket. From a bucket that
holds only its files, pushed with [`lnk storage push`](../../../../../storage/storage/docs/services/storage/README.md#back-up-a-folder), it puts them back
in `~/Link/Agents/main/home` and stops: the agent comes back only from
a backup. A push from the box leaves no record here, so the line says
both.

#### Give Up the Agent

`lnk agent delete main` gives it up instead: it deletes the agent here,
and `lnk box delete b1` then forgets the box.
