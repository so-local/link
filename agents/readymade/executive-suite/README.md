# Executive Suite

Executive Suite is a readymade team of six executive agents for a
seed-stage company with one founder. You talk to the CEO, and the CEO
hands each piece of work to the executive whose job it is. The full
guide is [Executive Suite](../../docs/agents/readymade/executive-suite.md)
in Local Link's docs.

## What Executive Suite Comes With

Six executives, `ceo`, `coo`, `cfo`, `cto`, `cmo` and `cdo`, each on
Link Harness with a medium intelligence recommendation, its own tools, and skills.
They share the team `company`, led by the CEO, whose shared folder
holds a `company` folder every executive writes and a `finance` folder
only the CEO and the CFO reach.

## Bring Executive Suite In

Download `link-executive-suite.tar.gz` from Local Link's
[latest release](https://github.com/so-local/link-agents/releases/latest),
then import it from the folder you saved it in. One import brings all
six agents and their team, and nothing starts until you say so.

```sh
lnk archive import link-executive-suite.tar.gz
lnk agent team start company
lnk agent chat --agent ceo
```

## Pack It From a Checkout

From a checkout of Local Link's repository, pack this folder as the
release does, then import `~/Link/Archive/executive-suite.tar.gz`.

```sh
lnk archive export --from agents/readymade/executive-suite
```

## This Folder

This folder is an archive kept as a folder. `archive.toml` names the
team, the agents it brings, and the six agents. `Agents/<name>/` holds
each executive's instructions, skills, and Home, and
`Safe/Agents/<name>/` its `agent.toml` and `sandbox.toml`.
`Safe/Teams/company.toml` is the team's file, and
`Teams/company/shared/` its shared folder. Every file starts blank, with headings and empty
fields only. This README and the license files, `LICENSE-MIT` and
`LICENSE-APACHE`, travel in the released archive and are left out on
import.
