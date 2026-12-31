# Archive Questions

**The five questions each kind's module answers so `lnk archive` can export and import its things.** The archive module asks them, and the module `layout.toml`'s `[owners]` names for the kind answers them.

## Who Answers

A module owning a kind lists the five in its `module.toml`, as
`answers = ["archive.check", "archive.running", "archive.carry",
"archive.missing", "archive.adopt"]`, and [answers each through its hidden](../../../../../../../../core/framework/docs/more/modules/protocol.md#questions) `lnk-<module>
--link-answer <question>` flag, one JSON line in and one out, each stating
its protocol version.
A kind whose module isn't installed, or doesn't answer all five, isn't
exported or imported. Every answer reads and writes files alone: no
network call, nothing started or stopped.

## The Thing Asked About

Every question names a thing (`Thing`): its kind, its name and its
folders, absolute, each by the key of the location it's a folder of:

<!-- json: link_archive_contract::Thing -->
```json
{"kind": "agent", "name": "main", "folders": {"link.agents": "/home/me/Link/Agents/main", "link.agent-settings": "/home/me/Link/Safe/Agents/main"}}
```

A kind that keeps each thing in a part as one file names that file in
place of a folder, as a team's `link.team-specs` names
`~/Link/Safe/Teams/research.toml`. At export, they're the thing's
folders here. At import, `archive.check`
is asked of the folders staged in `~/.lnk/data/archives`, and the
others of the folders in place, under the name chosen.

## `archive.check`

Reads the thing's files with their owning types, refusing what they
refuse, or what its files alone don't carry whole. It answers `{}`, or
fails, saying why on stderr, which refuses the export or the whole
import. A thing that brings others along answers their labels in the
order a person meets them, as a team's lead and then its file's order:
`{"order": ["ceo", "coo", "cfo"]}`. Import asks their names and lists
them in that order, and export writes them in it. Its protocol is 2.

## `archive.running`

Whether the thing is running here, so export refuses it:
`{"stop": "lnk agent stop --agent main"}` while it runs, the command
that stops it, else `{}`.

## `archive.carry`

Which of the thing's files export writes in place of its own, or leaves
out, so the archive holds nothing of this machine's. It's asked
`{"thing": ..., "staging": "<an empty folder>"}`, writes each
replacement in that folder, and answers `{"replaced": [{"file":
".../events.jsonl", "with": "<staging>/events.jsonl"}]}`, or `{}`. A
file without `with` is left out. A path outside the thing's folders or
that folder refuses the export, and the thing's own files never change.
A module that keeps chats carries them this way, so their IDs from this machine stay out.

### Things Brought Along

The answer's `with` names the other things the thing brings, each by
the owner's own label for it, such as a team's member by its name on the
team: `{"with": {"scout": "agent.scout"}}`. Export carries each one too,
and `archive.toml` records them in the thing's table, so import brings
them along even when only the thing is selected.

### Notes About What's Carried

The answer's `notes` are sentences export prints under its list, such as
one naming files the thing holds and doesn't read. `missing` is true when
the thing has something here the archive doesn't hold, which a note says.
Its protocol is 3.

## `archive.missing`

What an imported thing still needs to run here, read from its files,
each with how it's set up, which import names and never runs. `setup`
says its kind by `by`: `start` for a need the thing's start asks, which
for a thing another brought along is its bringer's start, as a team's
asks each need once for every member, or `command` with a command of its
own: `{"needs": [{"what": "Its model provider's credential (anthropic)",
"setup": {"by": "start"}}, {"what": "Its telegram connection", "setup":
{"by": "command", "command": "lnk agent connect telegram --agent
work"}}]}`. Its protocol is 2.

## `archive.adopt`

Writes the owner's records in `~/.lnk` for a thing that arrived in its
folders, as a new thing, under the name chosen. It's asked `{"thing":
..., "was": "main"}`, `was` the name in the archive, and answers what
to tell you and the command that starts it: `{"notes": [], "next": "lnk
agent start --agent work"}`. When it fails, import removes the
folders it placed.

### What the Result Shows

The answer also says what the result shows of the thing. `facts` are
labelled values, each one list in its order, which the result shows
as one, as a team's `{"label": "Members", "values": ["ceo", "coo",
"cfo"]}`, shown `ceo, coo and cfo`, and `{"label": "Lead", "values":
["ceo"]}`.
`opens` is what it may reach here, each as the flag that grants it, as
an agent's `--files.write .`. `take_back` is the command that takes one
back, given its flag, as [`lnk agent permission remove --agent work`](../../../../../../../agents/agent/docs/tooling/sandbox/permissions/README.md#choose-what-your-agent-can-reach).
Its protocol is 4.

### Names of What Was Brought

Import adopts each thing a thing brings before the thing itself, and
asks with `with`, each one as it's selected here, by its label:
`{"thing": ..., "was": "research", "with": {"scout": "agent.my-scout"}}`.
The owner checks each one's kind, since an archive is a stranger's
data: a team refuses a member that came as anything but an agent, or
any member that didn't come.
