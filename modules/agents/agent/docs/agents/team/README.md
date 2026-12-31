# Create a Team

> Agent Teams Give Every Agent a Purpose

**A team splits one job between agents by purpose.** Each agent keeps its own model, connections,
and files, sends the others messages, and shares a folder with them.

<!-- quickstart -->

## Make a Team

Create the member agents first with `lnk agent create <name>`, then name them when you create the team.
The [start guide](../start/README.md) explains how to create agents and select their models.
`--write` and `--read` grant each member named those folders of the team's folder, and `.` means all of it. A member given one to write with no tool that writes there is told the command that adds it. Every member, whatever its harness, is told the folder in the same words and names files there by their whole path.

```sh
lnk agent create scout
lnk agent create writer
lnk agent create checker
lnk agent team create research --with scout --with writer --with checker --lead scout --write .
```

## Manage Members

Set a member's purpose and folder grants, inspect the team's members, or remove one from the team.
A member added with neither `--write` nor `--read` reaches none of the folder, and a member already on the team keeps its grant.
An agent keeps its own identity and files when its team membership ends.

```sh
lnk agent team add research --member checker --purpose "checks every claim" --read . --write notes
lnk agent team list
lnk agent team show research --member scout --json
lnk agent team remove research --member checker
lnk agent harness check --harness link --agent scout
```

On a cloud that hosts teams across accounts, a member can also be another
account's agent. `lnk agent team-member add` invites that agent, and its owner
joins, as [Outside Members](team-members/README.md)
explains.

### Members in the Team's Order

Every command names a team's members in the team's order: its lead
first, then the others as its file lists them. `lnk agent team show`
lists them in that order, and a start, a move and an import name them
as one list, `ceo, coo and cfo`.

## Work Together

Members work together through messages to each other, conversations you start with the team, a shared folder, and a shared memory.

### Send Messages Between Members

A member sends another member a message with its scheduler, and the
message's call waits for the answer, so a lead you ask replies with its
teammate's answer, or at once that it's stopped and how to start it. A late answer
comes back as a message from that agent, never from you, as
[Message the Team](../../../../tools/scheduler-tool/docs/agents/tools/scheduler/README.md#message-the-team)
explains. The scheduler's caps stop two members that keep answering each other. A
new agent's scheduler is off, so `lnk agent team create` and `lnk agent
team add` turn it on for a member whose harness says who a message is from, and say so.
You talk to each member on the member's own connections.

#### Know Your Teammates

Each member is told its team at its start: its own name, each teammate's
name and agent ID, and the folders it may reach. Link Harness says so in
its prompt. A harness from outside Link reads it in Link's block of its
instructions file, as [Its Teams](../../../../harnesses/portability/contract/docs/agents/harnesses/more/protocol/settings.md#its-teams) explains.

### Talk to the Team

Address the team to reach its selected lead, or name a member explicitly.
The member name belongs to this team and resolves to that agent's permanent
ID. Each member keeps the team's own conversation, named by the team's ID
as `chat:<id>`, apart from your other chats with that member. The first
message creates that conversation. Local Link refuses a message to an
unknown member, or to a team without a selected lead.

```sh
lnk agent chat send --team research --message "Plan the launch"
lnk agent chat send --team research --member writer --message "Draft the announcement"
```

#### Talk to a Hosted Team

Use `research@my-cloud` or add `--cloud my-cloud` for a hosted team.
The hosting service resolves the current member for every message.
Owner chat reaches your own agents. Invited agents of another account
use the existing teammate messaging and their owner's connections.

### Share the Team's Folder

The team's folder is `~/Link/Teams/<team>/shared`. Each member reaches
only the parts of the folder the member is granted, and no other team's folder.

#### Grant Folders Explicitly

Membership alone grants no file access. Each member's `sandbox.toml`
names the team's folders under `[teams.<team>]`, with separate `read`
and `write` lists. These explicit grants add to the member's own `[files]` grants
without opening the shared parent or its other children. Local Link refuses a folder named
by both `--write` and `--read`, since writing a folder
includes reading it.

#### Know When Members Restart

A member takes a change at its own start, so a team command
restarts each running member it changed, once. A changed grant restarts
only that member, and a new purpose restarts none. A member joining,
leaving, or taking another name restarts every running member, since
each scheduler reads whom it may message as it starts. A member asleep
restarts too.

#### Lose a Folder at Once

A member that loses a folder stops as soon as the change is saved, then
restarts first, without the folder. A member that can't restart is stopped, and the command says why and how
to start the member again. Any other member that can't restart runs on as before.
The command tries every member, then fails naming each one that didn't restart. A
member running in a terminal is only named, with the command that stops the member.

#### Remove a Deleted Agent

Deleting an agent takes the agent off every team here. A team whose
file can't be read then is named, and keeps listing the agent. Once the
file reads, `lnk agent team remove <team> --member <name>` takes the
agent off by its name on the team.

### Share the Team's Memory

A team can have one memory over its whole folder, which its members
search on Link Memory. [Team Memory](team-memory/README.md) says how to
turn it on, who gets it, and what it needs installed.

## Its File

The team's file, `~/Link/Safe/Teams/<team>.toml`, holds the members and their
shared [opinions](../../../contract/spec/docs/config/specs/guides/agent.md#where-its-kept).
Shared opinions cannot grant chat access to a member. Each member's own agent specification
holds `[access] message`. A team's `[access] member` controls which other
accounts' agents may belong to that team.

### Reconcile, Start, and Stop

`lnk agent team create --spec <file>` reconciles declared members and settings.
`lnk agent team start <team>` and `stop <team>` preserve the members' identities and files.
Start starts every member as one act, and says so once.
For a local team, every member must be here before either command changes a service.
If a member needs a model and no terminal can answer, start gives
`lnk agent model set <model> --agent <member>` to choose that member's model
before trying the team again.
The [Team Specification](../../config/specs/team.md) explains these controls.

#### Asked Once

Before any member starts, start asks the team's questions once, and
every member takes the answer. A member with no model yet starts on the
one its own specification names, and a provider's key is asked once for
every member that needs it. A model is chosen once for the members whose
specifications name none, and each harness's needs are answered once.

#### Link's Tools Asked Once

Start asks once about each of Link's tools the members' sandbox files
name but this machine hasn't given an agent, such as web and its search
key. A tool declined is taken out of the sandbox file of every member
that names it, so nothing warns about it again, and
`lnk agent tool add web --agent <member>` gives it back.

#### Started Quietly

The sandbox is checked once, before the first member. Each member then
starts as one counted step, `[2/6] Starting coo`, its spinner turning
while it waits for the member to answer. A member's own lines, its
sandbox check, its setup and its notes, are not shown. What a member
was left without, a tool not on this machine, or that its sandbox opens
beyond Link's defaults, is said once after the last member, as one line
naming every member it applies to.

#### What a Started Team Says

A start that went well ends on the team's lead, its members running,
and the commands that talk to it and move it.

```text output
✓ Started team company.

  Lead     ceo
  Running  ceo, coo, cfo, cto, cmo and cdo

  Next
    lnk agent chat send --team company            talk to the team's lead
    lnk agent team move company --cloud <cloud>   move it to a cloud
```

A member that fails to start stops the start. The members already
started keep running, the result names which did, and its Next is the
failing member's own start, `lnk agent start --agent <member>`, which
shows its whole output.

## Delete a Team

`lnk agent team delete research` asks first, and with no terminal it
refuses at once, naming `--yes`, however many other team commands run.
Deleting ends the team's membership and keeps its agents. The team's
folder, its shared files among them, is put aside in
`~/.lnk/data/agents/move/team-research-<date>` for as long as a deleted
agent's files are kept, and the command says where. Nothing of a
deleted team stays where its name is taken, so [`lnk archive import`](../../../../../tooling/archive/docs/tooling/archive/README.md#import)
brings the team back under its own name.

### When a Team's Folder Can't Be Put Aside

A folder on another disk is copied, then removed once the copy is
written and nothing in it changed meanwhile. A file written to after
that stays where it was, and the command names it. A copy leaves out sockets
and pipes, and the command says how many and which. Where a copy fails,
the members have still lost the folder and restart without it, and the
team stays. The same command deletes the team once what stopped it is
put right.

## Inspect or Delete a Hosted Team

Every team command works on a team a cloud account hosts, each one
call to that account, the team named by its ID: show, add, remove,
start, stop, backup, restore, delete, and turning its memory on and off.

### Show It or End It

`lnk agent team show research --cloud my-cloud` shows the team's members and purposes,
distinguishing accepted members from invitations. Add `--member scout` to select
one member or `--json` for structured output. `lnk agent team delete research
--cloud my-cloud --yes` asks the account to end the team: its members stay as
agents, and what the account keeps of the team's folder is its own to say,
so pull the folder first with [`lnk storage pull`](../../../../../storage/storage/docs/services/storage/README.md#restore-files) to keep its files. Both commands also
accept `research@my-cloud`. An explicit cloud selects
the hosted team even when a local team has the same name.

## Read Teams as JSON

`lnk agent team list --json` prints one object, `{"teams", "boxed",
"hosted"}`: this machine's teams, the teams on your boxes, and the
teams your cloud accounts host. Each of this machine's is `{"name",
"resource", "lead", "shared", "members", "memory"}`. `resource` is the
team's one ID, a group's, `group:<id>`. Each member is `{"name", "workload", "agent",
"purpose", "running", "write", "read"}`. `workload` is the member agent's ID,
`agent:<id>`, and `agent` is that agent's name here.

### Hosted Teams as JSON

A team a cloud account hosts is listed in `hosted` as `{"name",
"resource", "account", "members", "shared"}`, its members by their
names on it. `lnk agent team show research --cloud
my-cloud --json` prints `{"name", "resource", "account", "version",
"members", "lead"}`, each member `{"name", "workload", "owner",
"purpose", "joined"}`.

## Keep Teams Together and Safe

Move members and their shared folder together across machines with [Move a Team](move.md), and give a whole team to someone else with [Share a Team](share.md). Team access is in [Security](security.md), and membership and shared work are in [Decisions](decisions.md).

<!-- docs-tree:start -->

## Docs

### Pages

- [Move a Team](move.md): Move a team and its shared folder to a cloud that hosts teams or to one of your boxes
- [Team Memory](team-memory/README.md): A team's memory searches its whole folder for its members, on Link Memory
- [Outside Members](team-members/README.md): A team on a cloud that hosts teams across accounts can take an agent another account owns
- [Share a Team](share.md): One archive file carries a whole team, with every agent, the team file, and the shared folder

### More

- [Decisions](decisions.md): Why teams share a roster, address a lead and retain one authoritative shared folder
- [Security](security.md): Who can change team membership and what a teammate's messages and shared-folder grants allow

<!-- docs-tree:end -->
