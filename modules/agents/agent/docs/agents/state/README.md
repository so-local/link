# State

> State Is What Makes Your Agent Yours

**An agent's state is the files and folders the agent has access to, and the
ones that make its tools work.** Its instructions, skills, memory,
conversations, and the folders you give it are all state, and state goes
with the agent wherever it moves.

## Files the Agent Changes

An agent reads and writes its own files as it works. [Agent Files](files.md)
lists each one by purpose, with its bridge's keys and sockets in
[Keys, Bridges, and Sockets](sockets.md), and [Stores](../../../../stores/docs/agents/more/stores/README.md)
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
- [Team Move Files](team-moves.md): Find what this computer keeps of a team it moved whole to one of your boxes, and what a team's move holds on its way
- [Keys, Bridges, and Sockets](sockets.md): Find how the agent's bridge reaches it, how the bridge proves who calls, and what a shared bridge or harness keeps

<!-- docs-tree:end -->
