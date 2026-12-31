# Interface

> Agent Interfaces for Tools and Transfers

Integrate with `lnk agent` through structured command output, transfer commands, and requests from other modules. Your agent can also stop and ask you something, which a program or your chat answers. [Owner Questions](questions/README.md) says how.

## `lnk agent`

The commands other programs read, each for its JSON or its exit status.

### Module removal

Before removing the agent module, core calls `lnk-agent uninstall`.
A foreground stop waits for its run lock to be released and for the same
terminal owner to exit. Uninstall also removes background services, those
of an agent with no files left here too. A
failed stop keeps the module installed. Agent files and settings stay
unless uninstall explicitly deletes the `agents` part.

### `lnk agent list --json`

`{"agents": [...], "unreached": [{"resource", "name", "error", "cloud"?}],
"answered": [{"name", "cloud"}]}`: every agent, each as `status --json`
prints one: this machine's and each running box's (`lnk box run <box>
-- agent list --json --here`).

#### IDs in it

Every ID is written `<kind>:<id>` under [a field naming its axis](../../../../../../../packages/id/docs/more/libraries/types/id.md#in-output):
an agent's `workload`, `agent:<id>`, and a machine's, box's or team's
`resource`, `installation:<id>`, `box:<id>` and a team's group, `group:<id>`.

#### `unreached` and `answered`

`unreached` is the boxes it couldn't ask (`resource` the box,
`box:<installation ID>`), and each cloud account that runs agents but didn't
answer, or answered without its agents (`cloud`, `resource` null). `answered` is each cloud
account that runs agents and answered with its agents, any of them
there or none. An account `answered` doesn't name says nothing of the
agents there.

#### An agent on a box

An agent that moved to a box is listed as the box says, or, while the
box doesn't answer, as the note here says (`running` `null`, `location`
the box).

#### `--here`

`--here` asks only this machine, and lists no notes. It adds `in_clouds`,
`[{"workload", "name", "account", "home"}]`, each agent this machine moved to
a cloud account that runs agents (`account`), and `home`, the folder
here its Home is pushed from and pulled to.

##### `installation`

It adds `installation` too, `installation:<id>`, the installation that
answers, with agents or none. A move compares it at both ends.

#### `processes`

Each agent here also has `processes`, `{"pids", "group", "groups"}`:
the main processes it runs as now (its service's and its connections'
service's, or its start in a terminal; `[]` when it's stopped) and, on
Linux, its service's own control group
(`/sys/fs/cgroup/.../lnk-agent-<agent id>.service`, else `null`), and
each of its services' own (its connections' service's too,
`lnk-bridge-<agent id>.service`; never a bridge it shares with other
agents).

#### `measures`, `times` and `teams`

`measures` is the file its harness appends its own measures to
(`LNK_MEASURES`); `times` the file the harness module appends each of
its starts' and stops' times to (`~/.lnk/data/agents/<name>/logs/times.jsonl`,
`link_measure_contract::client::TIMES`: a line of OTLP JSON each,
`link.time.start_cold.own`, `link.time.start_warm.own` or
`link.time.stop.own`); and `teams` the teams whose files list it, each
`{"resource": "group:<id>"}` (`[]` in none). All are `null` for an agent that moved away.

#### Who reads it

`lnk agent list` on another machine (`--here`); `lnk agent connect
<connection>` (a bot or app another agent runs: `bots`, or from an older
`lnk`, the connection's own field); this module's answers below (`--here`,
and `in_clouds`: the agents whose folders [`lnk storage push`](../../../../../../storage/storage/docs/services/storage/README.md#back-up-a-folder) and `pull` reach through the
account; whether a cloud account that hosts an agent answered without
it, so a secret's copy there went with it); and a browser-control client (your
agents, to post them to your account; `--here` between looks at the
boxes).

### `lnk agent show --json`

`{"workload", "name", "machine", "harness", "model", "running", "folder",
"files", "port", "bot", "slack", "discord", "signal", "connections",
"bots", "location", "processes", "measures", "times", "teams",
"wire", "spec", "beyond_defaults"}`, for the agent `--agent` names (else
the only one). It exits nonzero only when the settings can't be read.
Read by `lnk agent move` (whether the agent answers where it went), and
this module's answer to `secret.grantee`.

#### Current wire state

Status reads the current stop and pause flags without a sandbox child
command. Unreadable state stays unavailable through the owner's read-only
API. Observation changes no flag and supplies no authorization to open a wire.

#### `spec` and `beyond_defaults`

`spec` is what it may do on this machine while its harness runs it, the
agent's own grants and what the harness needs joined, as a sandbox's
specification (`{"internet": {"hosts": ["*"]}, "network": {"mode": "host"}}`).
`beyond_defaults` is, of that, what Link's defaults don't give, as the
flags `lnk agent permission remove` or `lnk agent harness-permission remove` takes it back with
(`["--files.read '~'", "--internet.tcp github.com:22", "--tools.names gh"]`). Both are `null`
for an agent that moved away.

#### The agent and its machine

Its ID, `"workload": "agent:<id>"` (`null` before it has one), and
name; this machine's `{"resource": "installation:<id>", "name"}` (from
`machine.toml`, whose own `id` stays bare; `null` if it can't be read or
written); its base port (`null`: the adapter's
own); the active harness; the model it answers with by name (its
provider's when it has no name; `null` before its first start); whether
the agent runs (in the background or in a terminal); and its files
folder, or `null` when that setting is one `lnk agent start` wouldn't
accept as it is.

#### Its bots

Its bot `{"id", "username"}` (never the token; `null` without
Telegram), its Slack app's bot `{"id", "name", "team"}` (its member id,
never a token; `null` without Slack), and its Discord bot `{"id",
"name"}` (its user id, never the token; `null` without Discord).

#### `connections` and `bots`

`connections` is the connections connected (`["discord", "slack",
"telegram"]`, whether or not the harness speaks them), and `bots` each
one's bot (`{"<connection>": {"id", "name", "team", "title"}}`, never a
token). `bot`, `slack`, `discord` and `signal` are the same for Link's
own connections, as they were before `bots`: Signal's `{"id"}` the
agent's number.

#### `location` and `wire`

Its `location` is `null`. `wire` is why its
harness's wire is closed (every wire stopped, or its own paused, and
why), else `null`; only `status` gives it, not `list`.

#### An agent that moved away

For an agent that moved away, what its note says: its ID (`null` until
the box says it), name, the machine it went to (`{"resource":
"installation:<id>", "name"}`, `resource` `null` until the box says it, and
`cloud` for a cloud account), `location` that machine's name, and
`null` for the rest.

### `lnk agent chat send [--chat <chat>] --message <text> --json`

`{"kind": "answered", "chat", "message", "answer", "held"}` (`chat-answered`, the last event `--stream-json` prints; `message` only where the harness names it):
the message sent to the agent `--agent` names in the chat `--chat` names, by
its ID, `chat:<id>`, or its title, or in a new chat when it names none,
as a connection's bridge sends one to its harness's
`endpoint`, and its answer. With no `--message`, the message is stdin.
Read by scripts and checks.

#### `--action`

`--action <action>` sends one agent action and exits, as `-m` sends one
message. `model:get` and [`/model:get`](../../../../../harnesses/link/docs/agents/harnesses/link/commands/README.md#model-commands) both send `/model:get`. It
conflicts with `--message`, and follows the same local or remote chat path.

#### `held`

`held` is the answers in that thread nobody waited for, handed over
first, oldest first, each one the bridge held cut at 64 KB with a line
saying `lnk agent chat show` has it whole. The C1 controls and the
bidi and zero-width marks in it are written as `\u` escapes.

#### Its exit status

0 only with an answer: nonzero when the agent is stopped, paused, fails
or answers nothing, or its harness has no `endpoint`; 130 when Ctrl-C
stopped waiting.

#### An agent elsewhere

For an agent on a box, it runs there (`lnk box run <box> -- agent chat
...`), the message on its stdin. For an agent a cloud account hosts, it
goes through that account's adapter as a typed call of
`agent.chat.send` (`agent-call`), and `held` is always empty.

### `lnk agent start --agent <agent> --yes --run.files <dir>`

Starts the agent with `<dir>` as its Home, its files folder, in its own
sandbox file, allowing what its harness asks beyond Link's defaults;
exit status 0 once it runs.

#### Run as a person would

a browser-control client runs `start`, `stop`, `connect`, `disconnect`, `backup`,
`restore`, `delete`, `move` and `use` as a person would, each read only
for its exit status and last line.

## Moving an Agent

A move between machines runs commands that send an agent's state, receive
it, and settle where it lives, and [Moving an Agent](moving.md) defines
each one. The [Agent Contract](../../../../contract/docs/agents/more/interface/contract/README.md)
owns the transfer types and hosting requests those commands carry.

## Answers and Routes

What other modules ask of `lnk agent`, how an agent's traffic leaves its
machine, and what a move reads of a box and of [`lnk storage`](../../../../../../storage/storage/docs/services/storage/README.md#storage).

### `lnk-agent --link-answer <question>`

The questions other modules ask of `lnk agent`, and what each answer
holds, are in [Answers to Other Modules](answers.md).

### `lnk agent route (--socks <address> | --http <address> | --direct | --none) [--default]`

Hidden. On the machine the agent runs on: its proxy's upstream, or none
for no route of its own (`direct`, unless the harness has `[network]
mode = "host"`); restarts it if running, or stops it where it can't
restart. Read by `lnk agent move` and
`lnk agent create --on` readying a box (`route --direct --default`). With `--default`, it's the route of every
agent made here, and of one a move brings here without a route.

#### Its upstreams

`--direct`; `--socks` with `socks5://127.0.0.1:<p>` or
`socks5://<socket>`; or `--http` with `127.0.0.1:<p>`, an HTTP proxy on
this machine handed each name unresolved, which it resolves. Each flag
takes only its own kind. A box's guest proxy is an HTTP one.

#### `--default`

This machine's default (`~/Link/Safe/Agents/defaults.toml`): every agent made here
from then on starts with it, and one here with no route yet takes it.

### A box's version

`lnk agent move` reads a box's `lnk --version` through [`lnk box run`](../../../../../../compute/box/docs/services/boxes/ssh.md#run-lnk-on-a-box),
its first line `lnk <version>`: a box older than this computer is
upgraded with [`lnk upgrade <version>`](../../../../../../../docs/more/modules/guide.md#upgrade).

### Buckets

A move reads the agent's buckets through `lnk storage`'s [hidden commands](../../../../../../storage/storage/docs/services/storage/more/protocol.md#an-owners-buckets),
`export`, `adopt`, `delete`, `keys`, `revoke`, `restore`, `label` and
`find`.

## The Bridge and Link's Tools

`lnk agent` runs a bridge beside an agent's harness to carry the agent's
connections and serve Local Link's tools. [Agent Bridge](bridge.md) explains the bridge.

## Understand Action Boundaries

Commands, tools, and routes run over the same actions, which [Action Namespaces](namespaces.md) defines. Caller proofs and context authority are in [Security](security.md). [Decisions](decisions.md) explains why those surfaces share one contract.

## Debug Test Controls

Debug builds accept `LNK_TEST_BRIDGE_NONE_FOR_MS` to set the empty shared
bridge's wait in milliseconds. `LNK_TEST_MIGRATE_STOP` stops a migration
before the numbered step so a test can exercise its recovery. These inputs
are test controls, not configuration for an installed release.

<!-- docs-tree:start -->

## Docs

### Pages

- [Action Namespaces](namespaces.md): An agent's actions have the same names across its surfaces: a command is `/task:run`, a tool is `task__run`, and a route is `/_link/task/run`
- [Agent Bridge](bridge.md): What `lnk agent` runs beside an agent's harness to carry its connections and serve Link's tools, as the connection contract types them
- [Owner Questions](questions/README.md): Your agent can stop and ask you something before it goes on
- [Answers to Other Modules](answers.md): `lnk-agent --link-answer <question>` answers what other modules ask of `lnk agent`
- [Moving an Agent](moving.md): Moving an agent between machines uses `lnk agent move` and `restore`, and most of the commands below are hidden from `--help`

### More

- [Decisions](decisions.md): Why agent actions use one contract across command, tool and route surfaces
- [Security](security.md): How bridges, native context bindings and namespace actions prove callers and constrain authority

<!-- docs-tree:end -->
