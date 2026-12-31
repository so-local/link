# State

> State Is What Makes Your Agent Yours

**An agent's state is the files and folders the agent has access to, and the
ones that make its tools work.** Its instructions, skills, memory,
conversations, and the folders you give it are all state, and state goes
with the agent wherever it moves.

## Change What Your Agent Knows

Tell your agent. It keeps what you say in its memory, and it can edit its own
instructions and skills. You can also open them yourself, since they're plain
files in `~/Link/Agents/<name>`. Link Harness reads them at every message. On
another harness, run `lnk agent restart` after an edit.

## Files the Agent Changes

An agent reads and writes its own files as it works. [Agent Files](files.md)
lists each one by purpose, with its bridge's keys and sockets in
[Bridge Files and Sockets](sockets.md), and [Stores](../../../../stores/docs/agents/more/stores/README.md)
explains the folder, SQLite file, or encrypted bucket each collection is kept in.

## Agent's Safe, Which the Agent Can't Touch

The agent's safe, its folder in [Link Safe](../../../../../storage/safe/docs/config/safe/README.md), keeps the
agent's settings, sandbox rules, and secrets. The agent works
under its safe but never reads or changes it, and
[Agent Configuration](../more/settings/README.md) explains each file.

## State on the Move

[Move Files](moves.md) says what a move or a delete leaves behind and copies
aside, and [Team Move Files](team-moves.md) what a whole team's move to one
of your boxes keeps. [Export Agent State](export/README.md) captures an agent's portable
state for inspection without starting a model request.

<!-- docs-tree:start -->

## Docs

- [Agent Files](files.md): Find your agent's saved files and Link's private runtime state, grouped by purpose
- [Move Files](moves.md): Find what a move or a delete leaves behind, holds on its way, and copies aside
- [Export Agent State](export/README.md): Capture your agent's portable state for inspection without starting a model request
- [Team Move Files](team-moves.md): Find what this computer keeps of a team moved whole to one of your boxes, and what a team's move holds on its way
- [Bridge Files and Sockets](sockets.md): Each running agent has files and sockets that carry its calls and prove who is calling

<!-- docs-tree:end -->
