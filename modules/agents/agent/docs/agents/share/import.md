# Import an Agent

**Import an agent a friend, your community, or Local Link made.** Start the agent as your own. Import checks every file first, gives the agent an ID of its own, and installs, connects, and starts nothing.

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
tool. Import says what sets up each one its files say it's
missing. Its model is the one its specification names (`[model]
default`), and its provider's key is missing only when this machine holds
none, in that provider's variable such as `ANTHROPIC_API_KEY`; an agent
whose files name no model needs one chosen at its start. `lnk agent start` adds Link's web tool where the agent's
sandbox file names it, and names whatever is still missing, once.

| Requirement | Set up with |
|---|---|
| Model provider's API key | asked for by `lnk agent start` |
| Connection, such as Telegram | [`lnk agent connect telegram`](../../../../connections/docs/agents/connections/README.md#connect-an-app) |
| Link's web tool its sandbox file names | added by `lnk agent start`, or `lnk agent tool add web` |
| Link's browser or desktop tool | `lnk agent tool add browser` |

## What Import Leaves Behind

An agent's author never chooses where your key, your messages, or your
files go. Import keeps the agent's opinions and leaves each of these behind, and
says so with what sets it again. A team's members are held to the same, and so
is what the team's file says of them.

| Left behind | What happens here | Set again with |
|---|---|---|
| Hosted model's own address, and its fallback's | reached at the provider's own address | `lnk agent model set --base-url` |
| Local model on another machine | asked for at the start | `lnk agent start` |
| Local fallback | none | `lnk agent start --model.fallback_model` |
| Model's key held by the harness | added outside the sandbox by the proxy | `lnk agent secret agent` |
| Connections and webhooks | none | `lnk agent connect`, `lnk agent webhook create` |
| Store its instructions, skills, or notes were kept in | files in its own folder | `lnk agent start --storage.skills` |
| Folder it works in | its own Home | `lnk agent start --run.files` |
| Chats that may message it | none | `lnk agent share add` |
| Chat a schedule answers in | you are answered instead | `lnk agent start --schedules` |
| Link MCP | off | `lnk agent tool add mcp` |
| Answers to questions you leave unanswered | questions expire | `lnk agent start --approvals.domains` |
| Program its browser starts | the browser finds one here | `lnk agent start --tool.browser.program` |
| Messages scheduled for it in a chat | none, and its specification's schedules start with it | [`lnk agent cron create`](../../../../tools/scheduler-tool/docs/agents/tools/scheduler/cron/README.md#schedule-a-prompt) |
| Schedule set for one time that has passed | off | `lnk agent start --schedules` |
| Goal a chat was working toward | ended | `/goal` in a chat |
| Chats in an archive that holds a database itself | none, and the archive still has them | [`lnk archive export`](../../../../../tooling/archive/docs/tooling/archive/README.md#export) where the agent came from |
| Turn it was in the middle of | dropped | your next message |
| Browser profile, caches, and logs in the archive | removed | made by the agent as it runs |

### Agents Local Link Makes

Link Up, Hacker, and Vibe Coder keep the Link MCP they are made with when
`lnk agent start` or `lnk agent create --from` makes them, since those
read the build itself or a release Local Link signed. The same archive
brought with `lnk archive import` is held to the table above.

### What Import Keeps and Says

Everything else an author set is kept, and import names it before you
start the agent. The first note says what acts without you: tools a
stranger, such as a webhook, may have it use, recurring schedules it
makes without asking, and the programs it starts. The next lists its
tools, schedules, and model, then each key that isn't
Local Link's. `lnk agent spec show <name>` shows each value, and
`lnk agent start` changes one by its key. Import also names a local
model's address on your machine, a memory that is on, and what a sandbox
file opens only on another operating system.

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
