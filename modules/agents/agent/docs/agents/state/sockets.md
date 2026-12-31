# Bridge Files and Sockets

**Each running agent has files and sockets that carry its calls and prove who is calling.** Each heading below names one location, its permissions, and what Local Link keeps there.

## `<runtime>/lnk/agent/running/<name>/way-in.sock` (600)

The bridge's way in: messages for the agent from its schedules and
subagents, each proved as the agent that hands it. The runtime folder
is hidden from every sandbox.

## `~/.lnk/safe/agents/credentials/<id>.json` (600)

The keyring: each running agent's identity and its key for this start,
which every bridge checks a call's proof against; removed at its stop.

## `<runtime>/lnk/agent/network/<id>/` (700)

`url.secret` (600) is the agent's proxy secret, in its tool and local
model URLs, by the agent's ID. Each start makes it new, before its proxy
and its harness's configuration are made, so an address a program read
in an earlier start is refused. `<harness>` is sockets between the
harness's network and its proxy; `<harness>-<step>` for a setup step's
(`install`, `configure`, ...), and `<harness>-health` for the health
check's relay to the harness's ports.

## `~/.lnk/safe/agents/<name>/bridge.json` (600)

For a harness with an endpoint: its endpoint, key, `proof`, connections
and storage plan. Made at each start and used by the agent bridge to
carry the connections the harness delegates to Link.

## `~/.lnk/data/agents/<name>/logs/bridge.log`

The log of the connections Link carries, written by the agent's bridge
as it carries them.

## `<runtime>/lnk/agent/network/<id>/sleep.sock` (600)

Where the bridge tells an agent started in a terminal to stop its
program for being idle, or start it again (`[run] idle_after`).

## `~/.lnk/safe/agents/bridges/` (700)

The agents asleep for being idle (`asleep/<id>`), and the bridge every
agent here shares where `shared_bridge` is on: whom it carries
(`agents/<id>.json`, written at each start, removed at each stop), each
time zone's scheduler runner's agents (`runners/`), and `bridges.log`. Each
record and runner's file names its schema (`bridges/record.schema.toml`,
and the scheduler contract's `listed.schema.toml`).

## `~/.lnk/data/agents/shared-harnesses/<owner>/` (700)

The harness an owner's agents share where `shared_harness` is on: its
HOME (`home/`), the only part it writes; the agents' file it's started
with (`served/`), which it only reads; and, out of its reach, what each
agent is served with (`members/<id>.json`), `configure.lock`, held by a
start while it configures and joins, `serve.lock`, held by the one that
serves, and `shared.log`. Each record and the agents' file name their schema
(`shared/member.schema.toml`, and the harness contract's `harness/shared_agents.schema.toml`).

### What a Harness Left There

A start removes anything at one of these names but a folder or a file of
its own, such as a link, and never follows it.

## `~/.lnk/safe/agents/<name>/hooks-seen.json` (600)

The id of each post sent to its
[webhooks](../connections/connect/webhook/README.md), when it first came
and whether it was taken, kept 30 days, so a repeat of one taken is
refused. Written whole by the bridge,
never through a link, naming its schema (`pushed/seen.schema.toml`).

<!-- docs-tree:start -->
<!-- docs-tree:end -->
