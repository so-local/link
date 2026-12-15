# Newsroom

Newsroom is a readymade team of four agents that briefs you on the world from primary sources, with what's known and what's disputed told apart. You talk to the editor, and the editor publishes every story the fact-checker passed.

## Understand the World on Your Own

**Newsroom answers to you, not to a feed.** You choose the subjects,
from your town's council to a war, an industry, or a field of science.
Each story starts from the record itself: the court filing, the
dataset, the speech, the paper. Each story says what's known, what's
disputed, and who says so, and shows how outlets across the spectrum
told it. Name the first subject you want to understand.

## Start Newsroom

Import Newsroom as [Readymade Agents](README.md#bring-one-in) describes,
from `link-newsroom.tar.gz`. One import brings all four agents and
their team. Start the team, which adds Link's web tool that the
reporter, the fact-checker, and the analyst read the web with, then chat
with the editor, who leads it.

```sh
lnk archive import link-newsroom.tar.gz
lnk agent team start newsroom
lnk agent chat --agent editor
```

### Tell the Editor What You Follow

Start by telling the editor what you want to understand, how deep, and
how often. The editor writes each subject into the desk, then offers a
daily briefing at the hour you choose. Ask any question in depth, such
as `Why did my city's budget grow this year?`, and the editor assigns
it as a story.

### Read Each Briefing

Each briefing is a Markdown file in `briefings/` in the team's shared
folder, such as `~/Link/Teams/newsroom/shared/briefings/2026-12-06.md`.
The most important story comes first, and each says what changed since
your last briefing and what no source could yet confirm.

## Four Members

**Each member does one job, and none checks its own work.** The
`reporter` finds and reads sources, primary ones first, and drafts each
story with every claim cited. The `analyst` adds the story's history,
its numbers with Python and charts, and each side's best case. The
`fact-checker` opens every cited source, finds the passage that says
each claim, and passes or returns the story. The `editor` keeps your
subjects, assigns each story, and publishes only what passed.

### Fact-Checker Writes Only Verdicts

The fact-checker writes only in `checks/`, so a check is never an
edit. A returned story goes back to the reporter with each claim that
didn't hold and why. A claim resting on one source passes when the
draft names that source and says it is unconfirmed, and a claim resting
only on reports of reports waits for a primary source.

### Models Chosen for Each Job

The fact-checker runs on `claude-sonnet-5-5` on Anthropic, the current
Sonnet, since judging a claim against its source is the newsroom's
hardest call. The editor, the reporter, and the analyst run on
`claude-haiku-5-5`, the current Haiku. Each member's settings name its
model, so [`lnk agent team start newsroom`](../../../../modules/agents/agent/docs/agents/team/README.md#its-file) asks none of them.
[`lnk agent model set`](../../../../modules/agents/agent/docs/agents/models/agent/README.md#switch-in-one-command)
changes one member's model.

## One Shared Folder in Four Parts

The team's shared folder, `~/Link/Teams/newsroom/shared`, holds four
folders, each written only by the members whose work it holds, as each
member's sandbox file grants. A story reaches you only through the
editor, after its check.

### Desk Folder

`desk/` holds your subjects and each assignment, with where it stands.
Only the editor writes it, and every member reads it.

### Drafts Folder

`drafts/` holds each story and its context, with their charts. The
reporter and the analyst write it, and the editor and the fact-checker
read it.

### Checks Folder

`checks/` holds each verdict, one a story. Only the fact-checker writes
it, and the editor, the reporter, and the analyst read it.

### Briefings Folder

`briefings/` holds each briefing you read. Only the editor writes it,
and the reporter and the analyst read it, so a story isn't told twice.

## What Newsroom Comes With

Every member has file and scheduler, and messages its teammates with
its scheduler. The reporter, the fact-checker, and the analyst also
name Link Web, and the analyst runs Python. Each member's skills hold
its method: `set-subjects`, `assign-story`, and `publish-briefing` for
the editor, `report-story` and `find-primary-source` for the reporter,
`check-story` and `weigh-sources` for the fact-checker, and
`add-context` and `chart-data` for the analyst.

### Sixteen Messages in a Chain

**One ask sends a story back and forth, so each member lets a chain run
16 messages deep.** Link's scheduler counts each message between agents
and each answer as a hop, and stops a chain at 8 (`[tool.scheduler]
hops`). A story assigned, checked, returned, fixed, and checked again
takes more, so every Newsroom member sets 16. A chain starts at your
message, so your next message starts a new one.

### Two Hundred Messages a Day

**Each member can send 200 messages a day, twice Link's 100.** One
story costs its sender about eight messages, and a cap spent early
blocks every hand-off and schedule until the day turns. A story that
passed is never sent round again, and a member whose send a cap refuses
tells you at once.

## What Newsroom Can Reach

Each member writes only its Home, its own instructions and skills, and
its part of the shared folder. The reporter, the fact-checker, and the
analyst reach any public host through their proxies, since a story's
sources can be anywhere. The editor reaches only its model. No member
reads your own files.

## Make Newsroom Your Own

**One skill teaches Newsroom your beat.** A skill for your field's
primary sources, such as a court system's dockets or a science
journal's preprints, makes the reporter faster and the fact-checker
surer. [Make an Agent Worth Sharing](../../../../modules/agents/agent/docs/agents/share/worth-sharing.md)
shows how to change each part.

## Contribute Here

**A skill for a kind of source makes Newsroom better for everyone.**
Each member's skills are folders of instructions in
`agents/readymade/newsroom/`, and
[How Each Agent Is Kept](README.md#how-each-agent-is-kept) shows how a
release packs them. Send us the source your beat depends on.
