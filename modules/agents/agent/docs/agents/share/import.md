# Import an Agent

Import an agent a friend, your community, or Local Link made, and start it as your own. Import checks every file first, gives the agent an ID of its own, and installs, connects, and starts nothing.

```sh
lnk archive import link-fitness-coach.tar.gz
lnk agent start --agent fitness-coach
```

## Choose the Agent's Name

[`lnk archive import <path>`](../../../../../tooling/archive/docs/tooling/archive/README.md#import)
checks the whole archive, then tells you the agent's name and asks
whether to rename it. It moves the agent into place under the name you
chose, as a new agent, and tells you the command that starts it.

```text
This agent is named fitness-coach. Rename it? [y/N] y
Name: my-fitness-coach
✓ Imported agent my-fitness-coach.
```

### Rename When a Name Is Taken

When one of your agents already has the name, import says so and asks
for another, so the clash is settled in the same question and your agent
is never touched. Without a terminal, a name already taken refuses the
import, and `--select agent.fitness-coach=agent.my-fitness-coach` names it instead.

## What the Sandbox File Opens

An agent's sandbox file comes with it, so it runs with what its author
granted. Import names everything that file opens, Link's own defaults
among them, such as the whole network, before you start it, and `lnk agent permission remove --agent
<name>` takes each back.

## What an Agent Needs

An agent's requirements are its model provider's API key, its
connections and Link's tools added on each machine, such as its web
tool. Import prints the setup command of each one its files say it's
missing. Its model is the one its specification names (`[model]
default`), and its provider's key is missing only when this machine holds
none, in that provider's variable such as `ANTHROPIC_API_KEY`; an agent
whose files name no model needs one chosen at its start. `lnk agent start` adds Link's web tool where the agent's
sandbox file names it, and names whatever is still missing, once.

| Requirement | Set up with |
|---|---|
| Model provider's API key | asked for by `lnk agent start` |
| Connection, such as Telegram | `lnk agent connect telegram` |
| Link's web tool its sandbox file names | added by `lnk agent start`, or `lnk agent tool add web` |
| Link's browser or desktop tool | `lnk agent tool add browser` |

## Home Outside the Archive

A Home given with `--run.files` is your folder outside `~/Link/Agents`, so it
isn't in the archive. Import says so, and the agent's Home is then its
folder in `~/Link/Agents/<name>/home` until `lnk agent start --run.files`
names another.

### Point a Repository Agent at Your Project

An agent that works in a repository, one whose specification names a
repository's instructions (`[instructions] repository`), sees only the
folder its start names. Its import ends by naming the start with
`--run.files <folder>`, so you point it at your project the first time.

<!-- docs-tree:start -->
<!-- docs-tree:end -->
