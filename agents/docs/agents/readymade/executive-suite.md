# Executive Suite

**Executive Suite is a readymade team of six executive agents for a seed-stage company with one founder.** You talk to the CEO, and the CEO hands each piece of work to the executive whose job it is.

## Who Executive Suite Is For

Executive Suite is for a founder running a company alone or nearly
alone. A seed-stage company has more jobs than people: strategy, money,
the product, customers, design, operations and compliance. Each
executive covers one of those jobs in depth. The company's goals,
decisions and plans live in a folder the whole team shares, so the work
builds up over weeks instead of disappearing with each chat.

## Start Executive Suite

Import Executive Suite as [Readymade Agents](README.md#bring-one-in)
describes, from `link-executive-suite.tar.gz`. One import brings all six
agents and their team. Start the team, then chat with the CEO, who leads
it. Every executive recommends medium intelligence. The team asks for a model
service once and reuses its credential across members.

```sh
lnk archive import link-executive-suite.tar.gz
lnk agent team start company
lnk agent chat --agent ceo
```

### Tell the CEO About Your Company

Start by telling the CEO what the company does, for whom, and what
matters this quarter. The CEO writes it into the company folder's
`company.md` and `goals.md`, then plans the week with you. Ask for
anything: a launch, a hire, a budget, or a feature. The CEO sends it to
the executive it belongs to, tells you who has it, and brings you the
result.

### Talk to Any Executive Directly

Every executive is an agent of its own, so you can also chat with one
directly, or send the team a message, which reaches its lead.

```sh
lnk agent chat --agent cfo
lnk agent chat send --team company --message "Plan this week"
```

## Six Executives

Each executive is named for its title. Each has the tools its work
needs and two or three skills that hold its method. Each also has
memory, which searches its files and its past conversations, those with
its teammates too, so an executive asked what it told whom finds the
conversation before it answers.

| Executive | Name | Tools | Skills |
|---|---|---|---|
| Chief Executive Officer | `ceo` | file, scheduler, and web | `delegate`, `weekly-plan`, and `record-decision` |
| Chief Operating Officer | `coo` | file, scheduler, and web | `hiring-plan` and `compliance-check` |
| Chief Financial Officer | `cfo` | file, run with Python, and scheduler | `update-runway` and `monthly-close` |
| Chief Technology Officer | `cto` | file, run with its toolchains, code, and scheduler | `plan-change` and `ship-check` |
| Chief Marketing Officer | `cmo` | file, run with curl, browser, scheduler, and web | `plan-launch` and `write-post` |
| Chief Design Officer | `cdo` | file, browser, scheduler, and web | `brand-guide` and `review-page` |

### COO Covers Compliance

At seed stage, legal and compliance are part of running the company, so
the COO keeps the compliance checklist: incorporation, the privacy
policy, terms, contracts and taxes. The COO says when a question needs a
lawyer, and what to ask one.

### CTO Works in Your Repository

The CTO is a coding agent. Give it the company's repository as its
files folder when you start it from the repository's folder, and it plans each change, runs the
project's tests and commits its own changes.

```sh
lnk agent start --agent cto --run.files .
```

### CMO Posts Only With Your Yes

The CMO writes each social media post as a draft in the company
folder's `posts/`. A social network's API is an HTTP request, which the
CMO makes with `curl` through its run tool once you give it a token for
that network. The CMO publishes nothing until you say yes to that post.

## One Team With Two Folders

All six executives are on the team `company`, and the CEO leads it. Its
shared folder, `~/Link/Teams/company/shared`, holds two folders. Each
executive's sandbox file grants it only the folders it needs.

### Company Folder

The `company` folder holds what the whole team works from: the
company's brief, goals, weekly plan, decisions, roadmap, and each
executive's own files, such as the brand guide and the hiring plan. Every
executive writes it.

### Finance Folder

The `finance` folder holds the company's financial records: the runway,
the budget, each transaction, and the fundraising model. Only the CEO
and the CFO are granted it, so no other executive can read it.

### Figures Stay With the CEO and CFO

A folder grant limits what an executive reads, never what a teammate
tells it in a message, so the executives' instructions keep the figures
in: the CFO gives cash, burn, runway, and the budget only to you and the
CEO, and tells any other executive who asks to ask the CEO. The other
executives never ask the CFO for a figure, for themselves or on anyone's
behalf, and send whoever asks them to the CEO.

### Spending Limits Come From the CEO

The CEO sets what a piece of work may spend, such as a launch. The CFO's
`runway.md` says how much cash is above six months of spending, and the
CEO's limit is that amount unless you name a lower one. The CEO records
each limit in `decisions.md` and gives the executive who asked the limit
alone, never the runway.

### Answers Come Back to Your Chat

A teammate's answer comes back to the chat its question was sent from,
so the executive you asked carries your question through the team from
your chat. Tell the CMO your cash and spending and ask for a launch
budget, and the CMO sends the figures to the CFO, then asks the CEO for
the limit, and gives you the limit in that chat. The CEO tells you the
runway in months when you ask.

### One Team Moves Whole

A team moves to a cloud that hosts teams as one, with its shared folder,
as [Move a Team](../../../../modules/agents/agent/docs/agents/team/move.md)
describes. Executive Suite is one team, so its private finance folder
goes with it.

## What Executive Suite Comes With

Every executive runs on Link Harness, and messages its teammates with
its scheduler. Every file in its folders starts blank, with headings and
empty fields only, and fills as you work.

### One Model for the Whole Team

Every executive recommends medium intelligence. At the first team start,
you choose its service and model once for all six members.
[Switch Models](../../../../modules/agents/agent/docs/agents/models/agent/README.md)
changes one executive's model, such as the CFO's.

```sh
lnk agent model set anthropic/claude-sonnet-5-6 --agent cfo
```

## What Executive Suite Can Reach

Each executive's sandbox writes only its own files folder, its own
instructions and skills, and the team's folders it's granted. Each reaches any
public host through its proxy. The CFO runs Python, the CMO runs `curl`,
and the CTO runs its toolchains, Git included. Import names what each
sandbox file opens beyond Link's own before you start the team.

```sh
lnk agent show --agent cmo --permissions
```

## Make Executive Suite Your Own

**Executive Suite is a framework to tune.** Change a model, give the CTO
a harness to drive, add a tool or an API, put your own files in a
folder, or add a folder of the team's for a few executives. Every change is a
file, as [Make an Agent Your Own](README.md#make-an-agent-your-own)
says, and [Share a Team](../../../../modules/agents/agent/docs/agents/team/share.md)
exports your version as one file. Tune the team to your company.

## Contribute Here

**A good first change is a skill your own company needed.** A CFO skill
for your country's taxes, a CMO skill for one social network's API, or a
COO checklist for your industry makes the team better for every founder
who imports it. [How Each Agent Is Kept](README.md#how-each-agent-is-kept)
shows the files a change touches. Send us the skill your company needed.

<!-- docs-tree:start -->
<!-- docs-tree:end -->
