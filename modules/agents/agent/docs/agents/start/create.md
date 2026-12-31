# Create and Delete Agents

**Create an additional agent with its own name, model, files, and connections.** Delete an agent when you no longer need the agent.

```sh
lnk agent create work
lnk agent delete work
```

## Name Your Agent

`lnk agent create work` makes an agent and starts it. Names are lowercase
letters, digits and dashes, starting with a letter, so `Dana` is taken as
`dana` and Link says so. With one agent, commands act on it, and with several
you pass `--agent <name>`. The agent `lnk agent start` makes first is
`link-up`. [List and Show Agents](show.md#list-your-agents) lists every agent
you made.

## Choose a Harness, Model and Connections

In a terminal, `create` asks which model service and model you want, the key
if the model needs one, and which of Link's tools to add. Flags answer ahead,
and the [command reference](../../more/reference/modules/agents/agent.md#lnk-agent-create) lists them all.
A hosted model's provider bills you, and a model on your computer costs no
money. Connect a messaging app once the agent exists.

```sh
lnk agent create scout --harness hermes
lnk agent create writer --model.default local/qwen3
lnk agent connect telegram --agent work
```

### Keys and Scripts

Never put a key in the command. Paste it when asked, or set
`ANTHROPIC_API_KEY`, `OPENAI_API_KEY` or `OPENROUTER_API_KEY` first. A script
has nobody to ask, so name the model in the command, as
[Start Without a Terminal](README.md#start-without-a-terminal) shows.

### Kept Apart

The sandbox keeps each agent out of the others' folders. Each agent has
[its own grants](../../tooling/sandbox/permissions/README.md#choose-what-your-agent-can-reach),
and agents on one harness share only what that harness needs.

## Start From a Readymade Agent

`lnk agent create work --from vibe-coder` makes the agent `work` from one of
Local Link's
[readymade agents](../../../../../../agents/docs/agents/readymade/README.md),
checked against the release's signed checksum list, and starts it. A name the
release doesn't hold is refused with the names it does. A team, such as
Executive Suite, comes in with [`lnk archive import`](../../../../../tooling/archive/docs/tooling/archive/README.md#import) instead.

```sh
lnk agent create work --from vibe-coder
```

## Create on a Box

`--on <box>` runs the create on your box, and its questions are asked there.
This computer keeps a note of where the agent is, so every agent command
reaches it by name from here. With `--from`, the agent is made here and then
moved. `--from` with `--cloud`, for a cloud that doesn't host agents, makes a
box there first and asks before the box is billed, unless `--yes` answers.

```sh
lnk agent create writer --on aws-1
lnk agent create work --from vibe-coder --cloud gcp
```

### Model Keys for a Box

When an exact model or `--model.service` selects a hosted service, its
available API key goes to the box on private input. Without a selected
service, the box asks the same model questions. An unattended create needs an
explicit service or exact model ID.

## Create on a Hosting Account

`lnk agent create work --on <account>` makes a blank agent on a cloud account
that hosts agents. The account bills the agent it runs, so `create` asks
first. `--yes` answers yes, and with no terminal and no `--yes` it makes
nothing. You aren't asked for a model's API key.
[Agents on a Hosting Account](hosted.md) covers creating from an archive,
connecting apps and deleting there.

## Create With an Environment

`lnk agent create work --env env.toml` sets an [environment](../../../../../compute/env/docs/services/environments/README.md)
up on this machine for the new agent, as [`lnk env setup here`](../../../../../compute/env/docs/services/environments/README.md#set-a-machine-up-without-an-image) does. It shows
what each sandbox opens, then asks. Without a terminal, pass `--yes`. The
environment is captured once, so later edits to the file change only agents
you create afterwards.

### Captured Inputs

The agent's own specification may name `env`, relative to that file. A
specification never names a sandbox file or no sandbox, which are each
start's own. Command-line paths are relative to the caller. The captured copy
is kept in `~/.lnk/safe/agents/environments/<name>.json`, and its stages run
each in its sandbox, or directly while the agent runs with `--no-sandbox`.

## Delete an Agent

`delete` asks whether to remove the agent for good, then whether to delete its
files too. `--yes` answers the first question and keeps the files. Add
`--delete-files` to remove them. An agent running in a terminal must be
stopped first, with Ctrl-C there or `lnk agent stop --agent work`.

```sh
lnk agent delete work
lnk agent delete work --yes --delete-files
```

### What Goes and What Stays

Keys, the log, and the harness's install go at once. The agent's files,
settings, chats, and memory are kept for 30 days as
`~/Link/Archive/<name>-<date>.tar.gz`, unless you add `--delete-files`. On a
harness other than Link Harness, chats and memory go for good. Buckets stay in
your clouds. A cloud account that hosts an agent
[deletes its files too](hosted.md#delete-a-hosted-agent).
[What a Delete Does](deleting.md) covers interrupted deletes, deletes on a box, and everything a delete leaves.

## Bring a Deleted Agent Back

Importing the archive of an agent on Link Harness brings the agent back, with
its files, chats and memory, as a new agent with a new ID. The archive of an
agent on another harness can't be imported.

```sh
lnk archive import ~/Link/Archive/work-2026-11-10.tar.gz
```
