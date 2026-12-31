# Move Your Agent

> Move Your Agent Between Machines

**Move your agent to a box in your own cloud, and back.** Your agent brings its
supported conversations, memory, files, settings, and connections along.

<!-- quickstart -->

## Move Your Agent to the Cloud

A box is a computer in your own cloud account. Connect the account once, then
move. If you name an account you haven't connected, a terminal offers to run
[`lnk cloud connect`](../../../../../cloud/cloud/docs/services/cloud/README.md#connect-a-cloud-account)
and carries on. Otherwise nothing moves, and the answer names the command.

```sh
lnk cloud connect aws
lnk cloud connect gcp
lnk agent move aws
lnk agent move gcp
```

### Which Box

A cloud account's name moves your agent to your one box there. With no box
there, `move` makes one, as [`lnk box create`](../../../../../compute/box/docs/services/boxes/README.md#create-a-box)
does, showing the cost and asking first (`--yes` answers). With several boxes,
`move` lists them and you name one. `lnk agent move gcp-1` means that box, and
`lnk agent move aws` means that account. `--image` starts a new box from your
image. Name your agent with `--agent`.

```sh
lnk agent move gcp-1 --agent work
lnk agent move aws --agent work --image web-ready
```

### What a Box Costs

Your cloud bills you for the box while the box runs, and for its disk until
you delete the box. Bringing your agent back leaves the box there, so
[delete a box](../../../../../compute/box/docs/services/boxes/lifecycle/delete.md#what-deletion-does)
you no longer want.

```sh
lnk box delete gcp-1
```

### Move to Another Box

Name another box to move your agent from one box to the next, running `move`
on this computer. A destination is a box in a
cloud account, a cloud that hosts agents, or this computer.

```sh
lnk agent move aws-1 --agent work
```

### Bring Your Agent Back

Return your agent when you want to run on this computer again. An agent that worked in a folder of
yours here works there again, and the move names any
[settings changed while away](how-it-works.md#settings-changed-while-away).

```sh
lnk agent move here
```

## See What Goes with Your Agent

The agent's memory, conversations, files, settings, and connections go with
the agent. So do its keys (the model's, the fallback's, and the connections'),
sealed to the machine they go to.
The harness is installed fresh where the agent lands.

### Secrets You Added Stay Behind

A secret you gave the agent with [`lnk secret add`](../../../../../security/secret/docs/config/secrets/README.md#grant-access-to-a-secret)
never goes with it. The secret stays on the machine the agent left,
kept and still granted, so the agent has it again when it comes back.
The move names each one and the two commands that add it on the box,
[`lnk box run gcp-1 -- secret create`](../../../../../compute/box/docs/services/boxes/ssh.md#run-lnk-on-a-box) and then `secret add`. While the
agent is away, [`lnk secret list`](../../../../../security/secret/contract/docs/config/secrets/more/contract.md#listed-for-lnk-secret-list) there says the same. Deleting the agent
takes back every grant to it.

## Finish When the Agent Answers

Once the agent answers on the new machine, the machine left behind deletes its
copy and keeps the agent's files for 30 days. The result says where the agent
runs now and how many answers a connection couldn't send, since those don't
move. If the agent doesn't answer, the old machine keeps its copy, stopped.

## Chat with Your Agent on a Box

On a box, chat with your agent from this computer as you would here.
Each `lnk agent` command about an agent on a box runs there, as typed,
through [`lnk box run`](../../../../../compute/box/docs/services/boxes/ssh.md#run-lnk-on-a-box):
`chat send`, `chat list`, `chat show`, `log show`, `cron list` and the rest. The two commands
below do the same.

```sh
lnk agent chat send --message "hi"
lnk box run gcp-1 -- agent chat send --message "hi"
```

## Move Your Agent to a Cloud That Hosts Agents

AWS and Google Cloud run boxes, not agents, so this is only for a cloud you
added with a module of its own. Such a cloud runs your agent itself, with no box. The cloud bills the agent at the cloud's rates, so the move asks
first. `--yes` answers yes. With no terminal and no `--yes`, the move makes
nothing there and says to add `--yes`. From one such account to another, bring
your agent here first.

```sh
lnk agent move my-cloud
```

### Channels on a Hosted Agent

A cloud that hosts agents answers their channels itself, so an agent you reach on Telegram or Slack stops answering there as it moves. The move names each connection left behind, with the command that connects your agent there. Bring the agent back and its connections here answer again.

## Fix a Move That Goes Wrong

A move that fails, that you stop with Ctrl-C, or that ends with the agent not
answering on the new machine leaves your agent answering where the agent was, and a box `move` made for the agent is deleted with its
disk. A box you made stays. For other failures, see [Troubleshooting](troubleshooting.md).

## Look Up the Details

[How a Move Works](how-it-works.md) says what your agent does while it copies,
what changes while your agent is away, and what hosted agents can do. The
[command reference](../../more/reference/modules/agents/agent.md#lnk-agent-move) lists every flag.
[Security](security.md) says what the other machine can read, and
[Decisions](decisions.md) says why a move works this way.

<!-- docs-tree:start -->

## Docs

### Pages

- [How a Move Works](how-it-works.md): A move copies most of your agent first, then pauses the agent to switch

### More

- [Decisions](decisions.md): Why moves, cloud placement, backups and recovery preserve the agent this way
- [Security](security.md): What moves and backups protect, which credentials they carry and what recovery may restore
- [Troubleshooting](troubleshooting.md): What to do when a move doesn't go as it should, or your agent on a box has no internet

<!-- docs-tree:end -->
