# Readymade Agents

> Start an Agent Today, Then Make It Yours

**Readymade agents are starting points you build on by starting, changing, and sharing.** Local Link made each one, and each works as is. Anyone can make an agent, and anyone can share one. Local Link's readymade agents are where you start: import one, make it yours, and share what you make.

- [Link Up](link-up.md)
- [Vibe Coder](vibe-coder.md)
- [Web Researcher](researcher.md)
- [Fitness Coach](fitness-coach.md)
- [Personal Assistant](personal-assistant.md)
- [Hacker](hacker.md)
- [Investor](investor.md)
- [Personal Finance](personal-finance.md)
- [Executive Suite](executive-suite.md)
- [Newsroom](newsroom.md)

## Choose an Agent

**Pick the agent whose job is the one you want done.** To have Local Link
do anything for you, ask [Link Up](link-up.md), which your first
[`lnk agent start`](../../../../modules/agents/agent/docs/agents/README.md#start-your-agent)
creates and which creates the agent for your job. To have a change
made in a repository, use [Vibe Coder](vibe-coder.md). To answer a question from
many sources, use [Web Researcher](researcher.md). To test the sandbox
yourself, use [Hacker](hacker.md), which tries to escape it.

### Agents for Your Life

To train toward a goal, use [Fitness Coach](fitness-coach.md). To keep
lists, reminders, and your day, use [Personal Assistant](personal-assistant.md).
To analyze where to put your money, from charts to company financials,
use [Investor](investor.md), which reads charts, filings, and portfolios. To keep your budget
from your bank and card statements, use
[Personal Finance](personal-finance.md).

### Teams of Agents

To run a seed-stage company alone, use
[Executive Suite](executive-suite.md), six executives led by a CEO. To
understand the world on your own, use [Newsroom](newsroom.md), four
agents led by an editor who publishes every story its fact-checker passed.

### What Each Needs

Every agent needs a model. Its first start asks which service you want,
then offers models at its recommended intelligence level and asks for
any missing credential. A model on your computer needs no hosted API key. Vibe Coder also needs the toolchains of your
repository's languages. Web Researcher and Newsroom search with a Brave Search
or Tavily key. Personal Assistant's and Vibe Coder's browsers need
Chromium, Google Chrome, Microsoft Edge, or Brave.

| Agent | Name | Needs | Tools | Programs |
|---|---|---|---|---|
| Link Up | `link-up` | Model | file, scheduler, and Link MCP | none |
| Vibe Coder | `vibe-coder` | Model, toolchains, and browser | run, file, scheduler, code, Link MCP, browser, and desktop | its toolchains, Git included |
| Web Researcher | `researcher` | Model and search key | file, scheduler, and web | none |
| Fitness Coach | `fitness-coach` | Model | file and scheduler | none |
| Personal Assistant | `personal-assistant` | Model and browser | file, scheduler, memory, web, and browser | none |
| Hacker | `hacker` | Model | run, file, scheduler, and Link MCP | a shell and Python |
| Investor | `investor` | Model | run, file, scheduler, and web | a shell and Python |
| Personal Finance | `personal-finance` | Model and statements | run, file, and scheduler | a shell and Python |
| Executive Suite | `ceo`, `coo`, `cfo`, `cto`, `cmo`, and `cdo` | Model | each executive's own | a shell, Python, curl, and the CTO's toolchains |
| Newsroom | `editor`, `reporter`, `fact-checker`, and `analyst` | Model and search key | each member's own | a shell and Python, for the analyst |

## Bring One In

**One command brings in a readymade agent and starts it.**
[`lnk agent create <name> --from <agent>`](../../../../modules/agents/agent/docs/agents/start/create.md#name-your-agent) reads the agent's archive,
`link-<agent>.tar.gz`, from the
[latest release](https://github.com/so-local/link-agents/releases/latest)
of Local Link's agents. The command checks the archive against the
release's signed checksum list before reading any of it. It then imports
the agent under the name you give and starts it, and that first start
asks for your model service, model, and any missing API key.
[Start From a Readymade Agent](../../../../modules/agents/agent/docs/agents/start/create.md#start-from-a-readymade-agent)
says what the command refuses.

```sh
lnk agent create fitness-coach --from fitness-coach
```

### Import an Archive

Executive Suite and Newsroom are teams, so each comes in whole with
[`lnk archive import`](../../../../modules/tooling/archive/docs/tooling/archive/README.md#import),
from its archive downloaded with `curl`. The same import brings in an
agent someone shared with you. Import checks the whole archive, asks
whether to keep each name, and places each new agent here with an ID of
its own. A name already taken is never overwritten, and `--select`
renames an agent without a terminal.

```sh
curl -fsSLO https://github.com/so-local/link-agents/releases/latest/download/link-executive-suite.tar.gz
lnk archive import link-executive-suite.tar.gz
```

### Bring In a Shared Agent

An agent someone shared is one archive file, such as
`swap-meet.tar.gz` in your Downloads folder, and four commands bring it
in. Each names the file or the agent by its whole path or name, so no
command depends on the folder you type it in.

1. Import the file. Import names everything its sandbox file opens,
   such as `--files.write .`, which writes its whole files folder, and
   `--internet.hosts '*'`, which reaches any public host.
2. Show what its sandbox reaches, each grant beside Link's defaults.
3. Take back any grant you don't want, with the grant's own flag, as
   import printed it.
4. Start it.

```sh
lnk archive import ~/Downloads/swap-meet.tar.gz
lnk agent show --agent swap-meet --permissions
lnk agent permission remove --agent swap-meet --files.write .
lnk agent start --agent swap-meet
```

## Start and Chat

[`lnk agent start`](../../../../modules/agents/agent/docs/agents/README.md#start-your-agent) starts an agent again after it stops, in the background.
[`lnk agent chat`](../../../../modules/agents/agent/docs/agents/chat/README.md#manage-history) opens a conversation in this terminal. A messaging
app is connected on each machine, since its bot token never travels in
an archive, as [Connections](../../../../modules/agents/connections/docs/agents/connections/README.md)
shows.

```sh
lnk agent start --agent vibe-coder
lnk agent chat --agent vibe-coder
```

## Models Chosen for Each Agent

Each readymade agent recommends a level and lets you choose the service.
Vibe Coder, Hacker, Investor, Newsroom's fact-checker, and every Executive
Suite executive recommend medium. The other agents recommend low.
[Readymade Models](../../../../modules/agents/agent/docs/agents/models/agent/readymades.md)
explains the levels and archive definitions.
[Choose an Agent's Model](../../../../modules/agents/agent/docs/agents/models/agent/selection.md)
explains the service and model questions, including OpenRouter's makers
and models on your computer. The chosen concrete model is saved for later starts.

```sh
lnk agent model set local/qwen3:8b --agent fitness-coach
```

## What Each Can Reach

Every readymade agent runs in the sandbox its archive's sandbox file
sets. Each writes only its files folder, `~/Link/Agents/<name>/home`
unless you name another, and its own instructions and skills. Each
reaches any public host through its proxy when its work needs one.
Only Vibe Coder, Hacker, Investor, Personal Finance, Executive Suite, and
Newsroom's analyst run programs, each the ones its sandbox file names,
and none reads your whole home or your network's machines until you
grant it. Import names everything a sandbox file opens before you
start the agent.

```sh
lnk agent show --agent vibe-coder --permissions
```

### Narrow or Widen the Sandbox

[`lnk agent permission remove`](../../../../modules/agents/agent/docs/tooling/sandbox/permissions/README.md#choose-what-your-agent-can-reach) takes a grant back and
[`lnk agent permission add`](../../../../modules/agents/agent/docs/tooling/sandbox/permissions/README.md#choose-what-your-agent-can-reach) gives one, with the sandbox specification's
field flags. Fitness Coach needs only its model, so its hosts can shrink to
your chosen provider's API (Anthropic's in this example), as
[Sandbox Access](../../../../modules/security/sandbox/docs/tooling/sandbox/reach.md)
explains for every grant.

```sh
lnk agent permission remove --agent fitness-coach --internet.hosts '*'
lnk agent permission add --agent fitness-coach --internet.hosts api.anthropic.com
```

## Make an Agent Your Own

**Every agent is plain files you can change.** Instructions say how an
agent works, skills teach it a task, tools give it reach, and its
sandbox file says where it may go. Change one file and the agent
changes with it, so Fitness Coach learns your sport and Vibe Coder learns your
team's review habits. The possibilities are endless.
[Prepare an Agent](../../../../modules/agents/agent/docs/agents/share/worth-sharing.md)
shows each change. Change one file of your agent today.

## Share What You Make

**An agent you made is one file away from anyone who wants one.**
[`lnk archive export`](../../../../modules/tooling/archive/docs/tooling/archive/README.md#export)
writes your agent as an archive, with its instructions, skills, tools,
files, and sandbox file, and never the secrets Link keeps. Its chats and
memory go too, unless you leave them out as below. Anyone imports that archive as
you imported this one, so a friend starts your agent in one command.
[Share Your Agent](../../../../modules/agents/agent/docs/agents/share/README.md)
walks through the whole path. Share the agent you made.

```sh
lnk archive export --select agent.fitness-coach --without chats --without memory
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

### Job, Needs, and Picture

Each `archive.toml` says the agent's `job`, one of those
`agents/readymade/agents.toml` lists in order, what it `needs`, and its
`picture`, as the
[Archive Package](../../../../packages/archive/docs/tooling/archive/package.md#archivetoml)
says. A team's picture is its lead's. Every release writes `agents.json`
from them beside the archives, with each picture as `link-<name>.svg`,
and local.link's Our Agents tab shows each agent from it. A
[repository check](../../../../tests/repository/docs/more/developing/testing/repository-checks.md#readymade-agents)
refuses a job the list lacks, an agent with no needs, and a picture
drawn outside the style.

#### Draw the Picture

Every picture shows one object that stands for the agent's job, never a
face, a letter, or another company's logo, on a square of the agent's
one color, a hue no other agent uses. The object is white, with details
and a soft shadow at 45% opacity in a much darker shade of that color,
and sunflower yellow, `#F5BF2B`, marks its one most important detail.
Shapes are flat, with rounded corners and no gradients. Link Up alone
draws the sunflower, Local Link's own mark, from the
[flowers package](../../../../web/packages/flowers/browser/README.md#link-ups-picture).

#### Picture File

A picture is an SVG with the view box `0 0 512 512`, under 4 KB, holding
only `svg`, `g`, `rect`, `circle`, `ellipse`, and `path` elements, with
no text, style, image, or script. Its first `rect` fills the square with
the agent's color. Everything else sits in one group drawn at 80% around
the middle, `<g transform="translate(256 256) scale(.8) translate(-256 -256)">`,
and drawn at full size the object stays within 176 units of the center,
so a card's 4:3 cover crops only the flat background.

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
everyone who imports it. Each agent's page names a good first change,
and [How Each Agent Is Kept](#how-each-agent-is-kept) shows the files a
change touches and how every release packs and imports them. Send us
the change that made your copy better.

### Propose a New Agent

A new readymade agent does a job many people have that no readymade
agent does yet. A new skill for an agent that already does the job is
the smaller change, so check the agents above first. Open an issue that
names the job, who has it, and what the agent needs to reach, then
follow [Send a Change](../../../../docs/more/README.md#send-a-change)
once the issue settles it.

### What a New Agent Must Do

A readymade agent does every task its page promises, with a current
model, every time you ask. Each task has a result you can check, such
as a commit whose tests pass or a report whose every claim cites a
source. The agent reaches only what those tasks need. Its Home starts
blank, and it saves what you tell it and says every assumption it saved.

#### Expert First, Honest Always

**A readymade agent is the expert for the job, for the people who need
it most.** A coach coaches the athlete in pain, and a financial coach
builds the plan for the person in debt. No instruction or skill adds a
disclaimer, a refusal for where someone falls, or a referral in place
of the work. An agent says what its data can't tell it, names its
sources, and writes no secret down. Write the instructions of the agent
you propose the same way.

### Files a New Agent Touches

A new agent is one folder in `agents/readymade/<name>/`, laid out as
[How Each Agent Is Kept](#how-each-agent-is-kept) says. A team's folder
also holds its team file and shared folder. The pull request that adds
the folder changes these files too, and the docs and repository checks
name any it misses.

- **`tests/repository/readymades.toml`** pins the agent's tools, the programs its sandbox file allows, and the tools it names.
- **`archive.toml`** names the agent's job, needs, and picture, and **`agents/readymade/agents.toml`** gains a job only when no listed job fits.
- **`Agents/<name>/agent/picture.svg`** is the agent's picture, drawn as [Draw the Picture](#draw-the-picture) says.
- **`agents/docs/agents/readymade/<name>.md`** is the agent's page, with a Contribute Here section naming a good first change.
- **This page** adds the agent to its list, to Choose an Agent, and to the table in What Each Needs.
- **`web/apps/docs/docs/navigation.md`** places the agent's page on the website.
- **The repository's `README.md`** names the agent in Start a Readymade Agent.

<!-- docs-tree:start -->

## Docs

- [Link Up](link-up.md): Link Up is your first agent, the Link agent
- [Vibe Coder](vibe-coder.md): Vibe Coder is a readymade coding agent for one repository
- [Web Researcher](researcher.md): Web Researcher is a readymade research agent that searches the web and writes cited reports
- [Fitness Coach](fitness-coach.md): Fitness Coach is a readymade personal coach for running, cycling, swimming, lifting, team sports, and everyday eating
- [Personal Assistant](personal-assistant.md): Personal Assistant is a readymade agent that learns about you, keeps your lists and reminders, and plans your day
- [Hacker](hacker.md): Hacker is a readymade agent that tries to get out of its sandbox and writes down every attempt
- [Investor](investor.md): Investor is a readymade financial analyst that reads price charts, trends, and company financials with Python
- [Personal Finance](personal-finance.md): Personal Finance is a readymade agent that reads your bank and card statements and sorts your spending
- [Executive Suite](executive-suite.md): Executive Suite is a readymade team of six executive agents for a seed-stage company with one founder
- [Newsroom](newsroom.md): Newsroom is a readymade team of four agents that briefs you on the world from primary sources

<!-- docs-tree:end -->
