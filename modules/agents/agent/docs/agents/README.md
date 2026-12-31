# Agents

> Run Your Agent Here or in Your Cloud

**An agent is an AI that gets things done for you.** Every agent is made of the
same five parts: its state, its harness, its model, its connections, and its
tools. [What Are Agents](agent.md) explains each part and how a harness works.
Start one blank or from an archive someone shared, once
[Local Link](../../../../../README.md#install) is installed and you have a
hosted model's API key or choose a local model when asked.

<!-- quickstart -->

## Start Your Agent

Your first start creates Link Up, an agent that does anything Local
Link can do for you, and asks which model service you want, then which model. The agent keeps running in the
background. [Start Your Agent](start/README.md#start-your-agent-in-the-background) explains
the first-start choices and how to start another agent.

```sh
lnk agent start
```

## Talk to Your Agent

Open a conversation in this terminal and send your first message. You can
also name a conversation, follow up on it, or send a single message from a
script with [Terminal Chat](chat/README.md#talk-in-your-terminal).
[Connect a messaging app](../../../connections/docs/agents/connections/README.md) to text your agent from
your phone. Then [share it with a group](connections/connect/share/README.md),
or let [a service message it](connections/connect/webhook/README.md).
You can also open your agent in an editor with
[Use Your Editor](apps/README.md).
[Talk to Your Agent](chat/README.md) covers the terminal, scripts, and every
messaging app.

```sh
lnk agent chat
```

## Change How Your Agent Talks

Ask for what you want, such as "From now on, answer in one sentence", and
have your agent save it to its instructions. You can also write it
yourself in the agent's `instruction.md`.
[Link Harness](../../../harnesses/link/docs/agents/harnesses/link/README.md#edit-the-instructions-and-skills)
shows where that file is, and this command shows what your agent is told.

```sh
lnk agent show --instructions
```

## Share Your Agent

Share an agent you made with your friends and your community, and start the
agents they share, each as one archive file. Local Link's
[Readymade Agents](../../../../../agents/docs/agents/readymade/README.md), each made for one job,
are where you start: bring one in and make it yours. [Share Your Agent](share/README.md) covers making an agent worth
sharing, exporting it with
[`lnk archive export`](../../../../tooling/archive/docs/tooling/archive/README.md#export),
and importing someone else's.

```sh
curl -fLO https://github.com/so-local/link-agents/releases/latest/download/link-fitness-coach.tar.gz
lnk archive import link-fitness-coach.tar.gz
lnk agent start --agent fitness-coach
```

## Create a Team

Give several agents distinct purposes and a shared folder, then address the
team or one member. [Create a Team](team/README.md) covers creating the members,
choosing a lead, and keeping their work together when they move. A
[Team Specification](../config/specs/team.md) describes a team as a TOML file.

```sh
lnk agent team list
```

## Move Your Agent

Move your agent to a box in your own cloud account, or bring the agent back to
this computer. [Move Your Agent](move/README.md) covers connecting the cloud,
provider billing, and which files and conversations move with the agent.

```sh
lnk cloud connect aws
lnk cloud connect gcp
lnk agent move aws
lnk agent move gcp
lnk agent move here
```

## Migrate Your Agent

Move an agent between Local Link, OpenClaw, Hermes, and DeepSeek, in
either direction. [Migrate Your Agent](migrate/README.md) explains the
plan you review, the state that moves, what each place keeps, and how to
resume, undo, or clean up a migration.

```sh
lnk agent migrate
```

## Change What Your Agent Is Made Of

You can swap any part of an agent and keep the rest. [State](state/README.md)
is what your agent knows and keeps, and [More](more/README.md) covers its
settings, access, and security.

### Harnesses

A harness is the program that runs your agent. Yours starts on
[Link Harness](../../../harnesses/link/docs/agents/harnesses/link/README.md), which
lets you read and change everything your agent is told.
[Harnesses](../../../harnesses/docs/agents/harnesses/README.md) helps you choose
another, and [Switch Harnesses](harnesses/use/README.md) says what your
agent keeps.

```sh
lnk agent harness list
```

### Models

A model does the thinking. [Models](../../../model/docs/agents/models/README.md)
helps you choose between a provider's model and one on your own computer,
and [Switch Models](models/agent/README.md) changes your agent's.

```sh
lnk agent model list
```

### Tools

Tools are what your agent can do beyond talking. It can [search the web](../../../tools/web-tool/docs/agents/tools/web/README.md),
use a [browser](../../../tools/browser-tool/docs/agents/tools/browser/README.md) or your [desktop](../../../tools/desktop-tool/docs/agents/tools/desktop/README.md), work with your
[files](../../../tools/file-tool/docs/agents/tools/file/README.md), write [code](../../../tools/code-tool/docs/agents/tools/code/README.md), [run programs](../../../tools/run-tool/docs/agents/tools/run/README.md),
[remember](../../../tools/memory-tool/docs/agents/tools/memory/README.md) things, and do jobs on a [schedule](../../../tools/scheduler-tool/docs/agents/tools/scheduler/README.md). [Tools](../../../tools/docs/agents/tools/README.md)
lists them all, and [Manage Tools](tools/use/README.md) covers adding them,
their permissions, and skills.

```sh
lnk agent tool list
lnk agent tool add web
lnk agent tool remove web
```

<!-- docs-tree:start -->

## Docs

### Pages

- [What Are Agents](agent.md): An agent is a long-running computer program that can accomplish a wide variety of tasks
- [Start Your Agent](start/README.md): Your first `lnk agent start` creates Link Up, an agent that does anything Local Link can do for you
- [Talk to Your Agent](chat/README.md): Talk to your running agent in a terminal, send a message from a script, or text your agent from your phone
- [Use Your Editor](apps/README.md): Talk to your running agent from an editor or agent development environment, and watch each answer stream in
- [Share Your Agent](share/README.md): Share an agent as one file that a friend can start
- [Create a Team](team/README.md): A team splits one job between agents by purpose
- [Move Your Agent](move/README.md): Move your agent to a box in your own cloud, and back
- [Migrate Your Agent](migrate/README.md): Migration moves an agent between Local Link, Hermes, OpenClaw, and DeepSeek
- [State](state/README.md): An agent's state is the files and folders the agent has access to, and the ones that make its tools work
- [Switch Harnesses](harnesses/use/README.md): Switch the harness that runs your agent with `lnk agent harness set <harness>`
- [Switch Models](models/agent/README.md): Change what your agent thinks with, in one command
- [Share a Conversation](connections/connect/share/README.md): Let the people in a Slack channel, Telegram group, or Discord channel use your agent
- [Webhooks](connections/connect/webhook/README.md): Let GitHub, a script, or another service send your agent a message when something happens
- [Manage Tools](tools/use/README.md): Choose the tools your agent can call, and add reusable instructions for recurring work

### More

- [Decisions](connections/connect/decisions.md): Why connections pair an owner, isolate conversations and delegate delivery through a bridge
- [Security](connections/connect/security.md): How connections establish their owner, bound shared conversations and authenticate service events
- [More](more/README.md): Inspect your agent's configuration and stored files, understand its security boundaries, and integrate with its runtime interfaces

<!-- docs-tree:end -->
