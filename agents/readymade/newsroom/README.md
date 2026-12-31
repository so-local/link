# Newsroom

Newsroom is a readymade team of four agents that briefs you on the
world from primary sources. You talk to the editor, and the editor
publishes every story the fact-checker passed. The full guide is
[Newsroom](../../docs/agents/readymade/newsroom.md) in Local Link's docs.

## What Newsroom Comes With

Four agents, `editor`, `reporter`, `fact-checker` and `analyst`, each on
Link Harness with its own tools and skills. The fact-checker recommends medium intelligence, and the others low.
You choose the model service when starting the team. They share the team `newsroom`, led by the
editor, whose shared folder holds `desk/`, `drafts/`, `checks/` and
`briefings/`, each written only by the members whose work it holds.

## Message Budget

Every member's scheduler sets `per_day = 200`, where Link's default is
100. A story costs its sender about eight messages: its assignment to
the reporter and the analyst, its check, and up to two returns and
rechecks. An editor with a few subjects, a daily briefing and a reader's
questions sends a few dozen hand-offs on a busy day, and
a cap spent early blocks every hand-off and schedule until the day
turns. 200 leaves room for that, and the instructions keep a passed
story from being sent round again. It is an opinion, a setting each member keeps
under `[behavior.tool.scheduler]`.

## The Analyst's Charts

Link offers an agent's Python no plotting library of its own. The
analyst installs pandas and matplotlib into a virtual environment in
its Home the first time it charts, which its five-minute `run` timeout
allows, and draws the chart as an SVG file by hand when the install
fails.

## Bring Newsroom In

Download `link-newsroom.tar.gz` from Local Link's
[latest release](https://github.com/so-local/link-agents/releases/latest),
then import it from the folder you saved it in. One import brings all
four agents and their team, and nothing starts until you say so.

```sh
lnk archive import link-newsroom.tar.gz
lnk agent team start newsroom
lnk agent chat --agent editor
```

## Pack It From a Checkout

From a checkout of Local Link's repository, pack this folder as the
release does, then import `~/Link/Archive/newsroom.tar.gz`.

```sh
lnk archive export --from agents/readymade/newsroom
```

## This Folder

This folder is an archive kept as a folder. `archive.toml` names the
team, the agents it brings, and the four agents. `Agents/<name>/` holds
each member's instructions, skills, and Home, and `Safe/Agents/<name>/`
its `agent.toml` and `sandbox.toml`. `Safe/Teams/newsroom.toml` is the
team's file, and `Teams/newsroom/shared/` its shared folder. Every file
starts blank, with headings and empty fields only. This README and the
license files, `LICENSE-MIT` and `LICENSE-APACHE`, travel in the
released archive and are left out on import.
