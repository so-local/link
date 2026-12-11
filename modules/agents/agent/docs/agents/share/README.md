# Share Your Agent

> Make Any Agent and Share It

People share agents the way they share open-source code: start from one someone made, make it your own, and pass it on to your friends or publish it for everyone. One archive file carries an agent from one person to another, with [`lnk archive export`](../../../../../tooling/archive/docs/tooling/archive/README.md#export) and [`lnk archive import`](../../../../../tooling/archive/docs/tooling/archive/README.md#import).

```sh
lnk archive export --select agent.start-me
lnk archive import link-fitness-coach.tar.gz
lnk agent start --agent fitness-coach
```

## Start From a Community Agent

The quickest way to a good agent is one someone already made. Local
Link's [Readymade Agents](../../../../../../agents/docs/agents/readymade/README.md), each made for
one job, are yours to bring in and make your own. An agent a friend or your community made
comes in the same way, and [Import an Agent](import.md) says what import
checks and what the agent needs before it starts.

## Why Sharing Matters

Open-source software got good because people gave their work away and
built on each other's. Agents can grow the same way. If you can run
Local Link, you can make an agent and hand it to anyone else who runs
it, and they can improve it and pass it on.

## Make an Agent Worth Sharing

An agent is plain files you can read and change: its instructions,
skills, tools, sandbox, and Home. [Make an Agent Worth Sharing](worth-sharing.md)
shows how to get the most out of each, whether you started the agent from
scratch, imported it, or mean to give it away.

## Give Your Agent a Picture

A picture is the face people see for your agent, `picture.svg` or
`picture.png` in its own folder, `~/Link/Agents/<name>/agent/`, square.
An agent has at most one and may have none. Link reads nothing from it,
and a website shows it only as an image, which runs no script. Export,
import, and every move carry it with the agent's files, and an archive's
`archive.toml` names it in `picture`.

## Export Your Agent

One archive file carries an agent's state, and its secrets,
approvals, and installed programs stay on your machine.
[Export Your Agent](export.md) says what export carries, what it refuses,
and how to prepare an agent for someone else.

## Share a Whole Team

A team goes in one archive with every agent on it, its file and its shared
folder, so a company of agents travels as one file.
[Share a Team](../team/share.md) shows how, and
[Executive Suite](../../../../../../agents/docs/agents/readymade/executive-suite.md)
is a team ready to import.

## Where People Share

An archive is one file, so you share it however you already share files,
in a message, by email, or on a shared drive. A community that keeps its
agents together keeps each one unpacked, as a folder in a Git repository,
where anyone can read every instruction and propose a change.
[`lnk archive export --from`](../../../../../tooling/archive/docs/tooling/archive/README.md#export)
packs such a folder into one archive, the way Local Link packs its
readymade agents.

<!-- docs-tree:start -->

## Docs

- [Make an Agent Worth Sharing](worth-sharing.md): Get the most out of an agent by shaping its instructions, skills, tools, and Home, whether you started it from scratch, imported it, or mean to give it away
- [Export Your Agent](export.md): Export an agent you made to one archive file, and give it to your friends or your community
- [Import an Agent](import.md): Import an agent a friend, your community, or Local Link made, and start it as your own

<!-- docs-tree:end -->
