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

## A move asks which agent

With several agents and none named, nothing moves. The answer lists
each agent the move could take, by the name you type for it, with the
command that moves it, and the team's own move first when they're all
one team's members, since a team moves whole. An agent already where
you asked it to go isn't listed.

## A move says the agent is in another format

[Upgrade](../../../../../../docs/more/modules/guide.md#upgrade) both machines, then move again: both ends must
speak the same format.

```sh
lnk upgrade
```

## A move is refused by where it's going

The place it's going says why it refused, and when the next move is
allowed: move again then.

## A move couldn't reach your box

The move says why, from what the box's cloud says of it and what SSH
said. A box that's stopped is started with [`lnk box start <box>`](../../../../../compute/box/docs/services/boxes/lifecycle/README.md#start-a-box). A box
that runs but whose SSH port this computer can't reach is behind a
network that blocks SSH: `LNK_BOX_SSH=tunnel` reaches it through its
cloud's tunnel over HTTPS. A box that isn't one of your boxes any more
was deleted. A box a move made for itself that it couldn't set up is
deleted before the move ends, so nothing bills.

## A move stopped in its copy

Move again: only what's missing is sent, so a copy tried again picks
up where it stopped.

## `start` says an earlier move may have started it on a box that doesn't answer

[Start the box](../../../../../compute/box/docs/services/boxes/lifecycle/README.md#start-a-box) if it is stopped, then start the agent
again, so the move is finished or taken back.

```sh
lnk box start <box>
lnk agent start
```

## A move says the agent came but didn't answer

Read its logs on the box, where it came and stopped: `lnk box run
<box> -- agent log show --agent <name>`.

## A move says the agent didn't start on your box

The report ends with the last lines the box's own failed step wrote,
such as its sandbox refusing a program, and its record holds them, so
[`lnk issue create`](../../../../../../core/cli/docs/tooling/issue.md#report-a-bug) reports them too. The agent answers here again as it
was, its settings and its identity together, and `lnk agent start`
starts it. A box made for the move is deleted.

## `move` asks for a key

The box can't reach your local model: give a hosted key, so the agent
has a model where it goes.

