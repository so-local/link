# Readymade Agents

> Start an Agent Today, Then Make It Yours

Anyone can make an agent, and anyone can share one. Local Link's readymade agents are where you start: import one, make it yours, and share what you make.

- [Starter](starter.md)
- [Coder](coder.md)
- [Researcher](researcher.md)
- [Fitness Coach](fitness-coach.md)
- [Personal Assistant](personal.md)
- [Executive Suite](executive-suite.md)

## Choose an Agent

[Starter](starter.md) answers what Local Link can do, from its manual,
and your first [`lnk agent start`](../../../../modules/agents/agent/docs/agents/README.md#start-your-agent) creates Starter for you.
[Coder](coder.md) works in one of your repositories and commits its own
reviewed changes. [Researcher](researcher.md) searches the web and
writes reports that cite every claim. [Fitness Coach](fitness-coach.md) keeps a training
and food plan with you and checks in on it each evening.
[Personal Assistant](personal.md) learns about you, keeps your lists and
reminders, and plans your day. [Executive Suite](executive-suite.md) is a
team of six executives for a seed-stage founder, led by a CEO you talk to.

| Agent | Name | Tools | Programs |
|---|---|---|---|
| Starter | `starter` | file, scheduler, and Link MCP | none |
| Coder | `coder` | run, file, scheduler, code, and Link MCP | its toolchains, Git included |
| Researcher | `researcher` | file, scheduler, and web | none |
| Fitness Coach | `fitness-coach` | file and scheduler | none |
| Personal Assistant | `personal` | file, scheduler, memory, web, and browser | none |
| Executive Suite | `ceo`, `coo`, `cfo`, `cto`, `cmo`, and `cdo` | each executive's own | Python, curl, and the CTO's toolchains |

## Bring One In

Each agent is released with Local Link as one file, `link-<name>.tar.gz`,
on the [latest release](https://github.com/so-local/link-agents/releases/latest).
`curl` downloads the one you want into this folder, and import reads it
from there. Import checks the whole
archive, asks whether to keep the agent's name, and places a new agent
here with an ID of its own. A name already taken is never overwritten,
and `--select` renames an agent without a terminal.

```sh
curl -fsSLO https://github.com/so-local/link-agents/releases/latest/download/link-fitness-coach.tar.gz
lnk archive import link-fitness-coach.tar.gz --select agent.fitness-coach=agent.my-fitness-coach
```

## Start and Chat

[`lnk agent start`](../../../../modules/agents/agent/docs/agents/README.md#start-your-agent) starts an imported agent in the background, and the
first start asks for your model provider's API key, as for any agent.
[`lnk agent chat`](../../../../modules/agents/agent/docs/agents/chat/README.md#manage-history) then opens a conversation in this terminal. A messaging
app is connected on each machine, since its bot token never travels in
an archive, as [Connect Messaging Apps](../../../../modules/agents/agent/docs/agents/connections/connect/README.md)
shows.

```sh
lnk agent start --agent coder
lnk agent chat --agent coder
```

## Models Chosen for Each Agent

Each readymade agent's model is chosen for its work. Coder's settings
set `claude-sonnet-5-5` on Anthropic, and Executive Suite's set
`gpt-6.1-sol` on OpenAI for every executive. The others keep Link's
default, `claude-haiku-5-5` on Anthropic or `gpt-6-luna` on OpenAI.
[Switch Models](../../../../modules/agents/agent/docs/agents/models/agent/README.md) covers every provider and
models on your computer.

```sh
lnk agent model set local/qwen3:8b --agent fitness-coach
```

## What Each Can Reach

Every readymade agent runs in the sandbox its archive's sandbox file
sets. Each writes only its files folder, `~/Link/Agents/<name>/home`
unless you name another, and its own instructions and skills. Each
reaches any public host through its proxy, since its model is hosted.
Only Coder and Hacker run programs, and Hacker alone reads your
whole home and your network's machines, to test the sandbox's walls. Import names what a
sandbox file opens beyond Link's own before you start the agent.

```sh
lnk agent show --agent coder --permissions
```

### Narrow or Widen the Sandbox

[`lnk agent permission remove`](../../../../modules/agents/agent/docs/tooling/sandbox/permissions/README.md#choose-what-your-agent-can-reach) takes a grant back and
[`lnk agent permission add`](../../../../modules/agents/agent/docs/tooling/sandbox/permissions/README.md#choose-what-your-agent-can-reach) gives one, with the sandbox specification's
field flags. Fitness Coach needs only its model, so its hosts can shrink to
Anthropic's API, as
[Choose What the Sandbox Can Reach](../../../../modules/security/sandbox/docs/tooling/sandbox/reach.md)
explains for every grant.

```sh
lnk agent permission remove --agent fitness-coach --internet.hosts '*'
lnk agent permission add --agent fitness-coach --internet.hosts api.anthropic.com
```

## Make an Agent Your Own

**Every agent is plain files you can change.** Instructions say how an
agent works, skills teach it a task, tools give it reach, and its
sandbox file says where it may go. Change one file and the agent
changes with it, so Fitness Coach learns your sport and Coder learns your
team's review habits. The possibilities are endless.
[Make an Agent Worth Sharing](../../../../modules/agents/agent/docs/agents/share/worth-sharing.md)
shows each change. Change one file of your agent today.

## Share What You Make

**An agent you made is one file away from anyone who wants one.**
[`lnk archive export`](../../../../modules/tooling/archive/docs/tooling/archive/README.md#export)
writes your agent as an archive, with its instructions, skills, tools,
and sandbox file, and never its secrets. Anyone imports that archive as
you imported this one, so a friend starts your agent in one command.
[Share Your Agent](../../../../modules/agents/agent/docs/agents/share/README.md)
walks through the whole path. Share the agent you made.

```sh
lnk archive export --select agent.fitness-coach
```

## How Each Agent Is Kept

An agent's folder in `agents/readymade/` holds `archive.toml` and the
folders its `[map]` lays out: `Agents/<name>/` for its instructions,
skills, and `home`, and `Safe/Agents/<name>/` for its `agent.toml` and
`sandbox.toml`. Each setting carries a comment saying why it differs
from Link's defaults.

### Team Folders

A team's archive also lays out the team: `Safe/Teams/<team>.toml` for
its file, and `Teams/<team>/shared/` for its shared folder. Executive
Suite's `archive.toml` names its team and the agents it brings, and its
team file names placeholder IDs, which import replaces with each new
agent's.

### README Beside the Archive

Each folder also holds a `README.md` beside `archive.toml`, showing the
agent's sandbox file and the commands to start it. An archive may carry
a README at its top, as the
[Archive Package](../../../../packages/archive/docs/tooling/archive/package.md)
says. The README travels in the released `.tar.gz`, and import leaves it
out, so the agent's files stay exactly what the `[map]` names.

### Licenses Beside the Archive

Each folder also holds the repository's license files, `LICENSE-MIT`
and `LICENSE-APACHE`, beside `archive.toml`. Every agent is yours to use
under either license, MIT or Apache 2.0, as you choose. The license
files travel in the released `.tar.gz`, so a copy passed along carries
its terms, and import leaves them out, as it leaves out the README. A
[repository check](../../../../tests/repository/docs/more/developing/testing/repository-checks.md#readymade-agents)
refuses a folder whose copy isn't the repository's own.

### Blank Until You Speak

Each agent's Home starts with only headings, table headers, and empty
fields, so nothing in it is an example the agent could take for yours.
Reference data a skill reads, such as the fitness coach's nutrition values, sits
beside that skill instead, and every agent saves a suggestion only once
you say yes. A
[repository check](../../../../tests/repository/docs/more/developing/testing/repository-checks.md#readymade-agents)
refuses a row, list item, or filled field in any Home.

### Packed and Imported on Every Release

The release packs each folder with
[`lnk archive export --from`](../../../../modules/tooling/archive/docs/tooling/archive/README.md#export),
which packs a folder from a checkout the same way, and Link's tests
import the same folders. `agents/scripts/pack.sh` packs every agent into
`dist/link-<name>.tar.gz` and imports each into your own `~/Link`.

## Contribute Here

**Every change people send makes these agents better.** Every skill,
instruction, and sandbox rule you send makes an agent better for
everyone who imports it. Each agent's page names a good
first change, and [How Each Agent Is Kept](#how-each-agent-is-kept)
shows the files a change touches and how every release packs and
imports them. Send us the change that made your copy better.

<!-- docs-tree:start -->

## Docs

- [Starter](starter.md): Starter is your first agent: ask what Local Link can do, and Starter answers from Local Link's manual with the command to type
- [Coder](coder.md): Coder is a readymade coding agent that explores, plans, tests, reviews, and commits its own changes in one repository
- [Researcher](researcher.md): Researcher is a readymade research agent that searches the web, reads its sources, and writes a cited report into its files folder
- [Fitness Coach](fitness-coach.md): Fitness Coach is a readymade personal coach for running, cycling, swimming, lifting, team sports, and everyday eating
- [Personal Assistant](personal.md): Personal Assistant is a readymade agent, named `personal`, that learns about you, keeps your lists and reminders, and plans your day
- [Executive Suite](executive-suite.md): Executive Suite is a readymade team of six executive agents for a seed-stage company with one founder

<!-- docs-tree:end -->
