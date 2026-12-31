# Accounts That Host Agents

The commands an adapter (`lnk-<kind>`) answers when its account hosts
agents. This package's `actions.toml` declares each, `agent-abort` to
`agent-team`, and an adapter whose account hosts agents lists them under
`[implements]`. Each reads one request as JSON on stdin and prints one
reply, as every adapter command does, but `agent-call`, which prints
lines.

## Requests and Replies

The package's `types.toml` declares the request and the reply field by
field, and `link_agent_place::Request` and `Reply` are generated from
it. A key neither declares is refused, a field left at its empty value
is left out, and an empty `have` reads as one left out. `lnk` and its
adapters are released together, so the commands carry no protocol version of
their own.

## Whether It Runs Agents, and Every Action on One

The commands [`lnk agent`](../../../../../../../docs/agents/README.md#agents) asks of every account: whether it runs
agents, a typed call of any other action on one there, and creating one.

### `lnk-<kind> agent-runs`

Optional. `{"runs_agents": true}`: the account runs agents itself, with no
box, and answers the commands below. An adapter without it (`has no command`) runs none, and the caller does not send it the hosting commands.

### Asked once

`lnk agent` asks each account once, and again once it's connected as
another, and keeps the answer (`~/.lnk/safe/agents/places/runs-agents.toml`): `lnk agent
list` lists the agents only of an account that runs agents.

### `lnk-<kind> agent-call`

Reads `call: {"action", "args", "spec"?, "resource"?}`, a typed call
(`link_actions::Call`) of one action: its ID (`agent.chat.send`), the
runtime arguments given by their declared names, the specification it
reads where its action binds one, and what it acts on (`agent:<id>`).

### Where a Call Goes

The adapter builds the request from the action's declaration, placing
each part where the actions' transport (`link_actions::transport`) says,
and sends it to
its account's own API, as the account's customer. Every action on a
hosted agent but the moves goes this way, listing the agents an
account hosts (`agent.agent.list`), chatting with one
(`agent.chat.send`) and connecting one to a chat app
(`agent.agent.connect`, naming its bot token's secret by ID) among
them.

### Hosted Agent Files

So do [`lnk storage push`](../../../../../../../../../storage/storage/docs/services/storage/README.md#back-up-a-folder) and `pull` of a hosted agent's folders:
`agent.agent.show` names its Home's, instructions' and skills' folders
by their IDs, and `storage.file.list`, `storage.file.read` and
`storage.file.write` reach each file of them, each call on its
`folder:<id>`. A file's text travels in the call and its answer, which
`lnk` reads up to `link_agent_place::CALLED_MAX`. A listed file may
have `sha256`, its bytes' SHA-256 in hex, and `lnk` compares by it, so
it reads only a file whose listing has none.

### Its lines

`agent-call` writes JSON lines on stdout (`link_agent_place::Called`),
each told apart by its `kind`: `{"kind": "event", "event"}` for each
event of a streamed answer as it comes, as its action declares its
events, then one last line, `{"kind": "ended", "outcome"}`, the call's
outcome (`link_actions::Outcome`: completed with its output, or
refused, failed or interrupted, each with why).

### Calls Refused for Now

A call the account can't take now, but can at a known time, ends with
`{"kind": "later", "why", "retry_at"}` in place of its outcome.
Nothing was taken, and `retry_at` is when it may be sent again, in Unix
seconds, to wherever its agent is then. An agent moving to or from the
account is the usual reason. [`lnk agent chat send`](../../../../../../../docs/agents/chat/README.md#send-one-message-from-a-script) waits until that
time and sends the message again, as [Chat During the
Switch](../../../../../../../docs/agents/move/how-it-works.md#chat-during-the-switch)
says. Any other command shows why and stops.

### Calls Never Sent

A call the account's
API can't carry, its action not offered there or an argument it
doesn't take, writes `{"kind": "unsent", "why"}` alone, naming the
action or the argument, and nothing is sent. Together the lines are
at most 64 MB. `link_agent_place::send` runs it, and kills the adapter
when its caller stops waiting (Ctrl-C).

### Who reads it

`lnk agent` sends every command on an agent a cloud account hosts as
one call, the agent named by its ID: [`lnk agent list`](../../../../../../../docs/agents/start/show.md#list-your-agents), [`lnk agent chat send`](../../../../../../../docs/agents/chat/README.md#talk-in-your-terminal) and the rest. A command whose call comes back `unsent` is
refused by name, pointing to a machine of yours or a box.

### `lnk-<kind> agent-create`

Reads `create: {"name", "from"?}` and the account; returns `agent: {"id",
"name", "owner"?, "state"}`. The host supplies the harness and model,
without creating an agent on this machine. `lnk agent create <name>
--cloud <account>` uses it only for an account answering `runs_agents: true`.

## Moving an agent there and back

The commands a move runs on the account, each carrying the [Move
Stream](../../../../../../docs/agents/more/interface/contract/move-stream.md).

### `lnk-<kind> agent-in`

Reads `agent` (`{"id", "name", "owner"?}`) and `size` (its Home's and
memory index's bytes, when the machine it's on knows them); `{"move",
"have", "seal_to"}`, the move it starts and what it holds of the agent
already. Read by [`lnk agent move <account>`](../../../../../../../docs/agents/move/README.md#move-your-agent-to-the-cloud).

### Models supplied by the host

`managed_models: true` asks the source to omit model and fallback
settings from its switch stream. Their credentials stay in the source's
secret keeper without a live agent grant. The same agent ID returning
there restores those settings; an explicitly removed key stays removed.

### Refused

`{"refused": {"why", "retry_at"?}}` says why it won't now, and when the
next move is allowed (Unix seconds), which `lnk` shows as it is, the
time as this machine's.

### `lnk-<kind> agent-out`

Reads `agent`; `{"move", "size"}`, the move out it starts and the bytes
it holds, or `{"refused": ...}`. Read by `lnk agent move` from the
account.

## Transfer a Move Stream

The receiving and sending commands exchange the selected phase and
validate the files that cross the account boundary. A phase is one of
`copy`, `switch` and `files`, declared in the contract's `types.toml`,
and a request naming any other is refused, naming the word it gave.

### `lnk-<kind> agent-receive`

Reads its request as one line (`move`, `phase`), then a format-4 stream
of that phase on stdin, each file checked against its hash. A copy
answers `{"have"}`, what it holds then; a switch puts the agent in place
and answers `{"answers": true, "machine"}`, the agent running there, on
that machine. Where the account keeps a conversation's messages alone,
`attachments_left` counts the images and documents that stayed behind,
for the agent or for a whole team, and `lnk agent move` says so. Read by `lnk agent move`, [`lnk storage push`](../../../../../../../../../storage/storage/docs/services/storage/README.md#back-up-a-folder).

### Phase `files`

With phase `files` and a team's folder (`team`) instead of a move, the
folder alone: it prints the folder's `{"have"}` as one line first, then
reads a stream of `files/...`, then prints `{}`. A hosted agent's
folders go through `agent-call` instead.

### A conversation in a stream

A conversation is its folder, `files/chats/<folder>/`, as
`link_store_contract::store::folder` reads and writes it at every end:
`events.jsonl`, `conversation.md`, `tools.json`, the tools it was
narrowed to, when a list narrowed it, and `chat.json`, an owner's chat's
record. A record naming another chat than its folder's is refused.

### Narrowed before its first event

One narrowed before its first event is a folder of `tools.json` and a
`conversation.md` holding its first line alone, which names its thread:
the folder's name can't, its `:` a `-`.

### A cloud that keeps conversations otherwise

It keeps each as narrow as its `tools.json` says, refuses a stream
whose list isn't one, and gives the same folder back on `agent-send`.
A conversation's narrowing is its `tools.json` and nothing else: a
folder whose file was removed moves with every tool, since nothing
tells it from one never narrowed.

### `lnk-<kind> agent-send`

Reads `move`, `phase`, `have` and, for a switch, `seal_to` (the key the
receiving `lnk agent receive` said); writes a format-4 stream of that
phase on stdout, but what `have` holds the same. With phase `files` and
a team's folder, the folder alone. Read by `lnk agent move`, [`lnk storage pull`](../../../../../../../../../storage/storage/docs/services/storage/README.md#restore-files).

### A switch

The complete switch stream is sealed to `seal_to`
(`link_secretive::stream`), including its harness and connection
files; `receive` authenticates its final record before success. A
switch pauses the agent there first, messages that come meanwhile held.

## Finish or Abort a Move

The source finishes only after the destination answers. A failed
preparation instead aborts its move and resumes the source.

### `lnk-<kind> agent-left`

Reads `move`; `{"held": [{"id", "connection", "chat", "from", "text"}]}` once its
copy of the agent is deleted: the messages that came while it was
paused there, which `lnk agent deliver` gives it where it went. Read by
`lnk agent move`, once the agent answers where it went.

### A lost answer to `agent-left`

It's safe to repeat, since its answer can be lost: a move an earlier call
ended answers with the same `held`, or `team_held`, and deletes nothing
more, though the agent may be back there since by another move. Each
message keeps its `id` in every answer, so `lnk` gives it once. So the
account keeps those messages with the move, as long as it answers for it.

### Limits of what `agent-left` keeps

One move keeps the newest 8 MiB of messages. Deleting the agent in the
account drops the messages kept for it, so a later ask answers with none.

### `lnk-<kind> agent-abort`

Reads `move`, a move in or out, and answers how it ended. It's safe to
repeat: a move an earlier call ended answers the same. Read by `lnk
agent move`, after any failure before the other end answers.

- `{"ended": "undone"}`: it's taken back. A move in's copy is removed, or
  a move out's agent answers there again, and the agent isn't at the end
  the move was going to.
- `{"ended": "switched", "machine": "<name>"}`: it had switched already,
  and the agent answers at that end. `lnk` shows `machine` to a person
  and never follows it.
- An error, for a move the account doesn't have too: how it ended is
  unknown, so `lnk` keeps the agent stopped where it's stopped.

## Backups

The optional commands for an agent the account runs: its backups.

### `lnk-<kind> agent-backup`

Reads `agent`; `{"at"}` once the account has backed the agent up where
it runs, never stopping it (`at` in Unix seconds). Read by `lnk agent
backup` of a hosted agent. Optional: an adapter without it keeps no
backups of the agents it hosts, and the agent module's internal `lnk agent backup` says so.

### `lnk-<kind> agent-restore`

Reads `agent`; `{"at"}` once its last backup there is restored (its
conversations stay). Read by the agent module's internal `lnk agent restore` of a hosted agent.
Optional, as `agent-backup` is.

## Hosted teams

A hosting adapter may answer `agent-team`, taking `Request.team`
(`link_agent_place::teams::Action`) and returning `Reply.team`, for a
team's move alone. Every other command on a hosted team, its chat
among them, is one typed call through `agent-call`, as a hosted agent's
is, the team named by its ID, `group:<id>`. Unsupported operations fail
as any optional adapter command does.

### Its operations

[`teams::Action`](../../../../../src/teams.rs) defines `begin-in`,
`begin-out`, and `folder`, a team's move and its folder's stream, and
`list` and `get`, the teams the account hosts and one team's file,
which a member's own move checks a team by. The typed replies and the
movement descriptor live beside that action type. The team file reply
also says which outside principals joined.

### A team movement

A team movement contains the parent move ID, the complete team file and
each own member's ordinary move ID. Existing `agent-receive`, `agent-send`,
`agent-left` and `agent-abort` carry that movement. Each member may
answer `managed_models: true`, which retains and omits that member's
source models as an ordinary hosted move does.

### Its stream

The outer format-4 manifest names `team` (the TOML file);
`files/members/<agent>/<chunk>.part` carries each member's format-4
stream in ordered 64 MiB parts, and `files/shared/` carries the team's
folder. Hash and end checks apply at both levels.

### Its switch

The receiver prepares all members before one switch. Only the parent
movement can switch, finish or abort the team. A team exit returns
`Reply.team_held`, keyed by the receiving member's ID, so held messages
reach that member's conversations.

### Restored model credentials

On a team's return, each source model stays retained until the whole
team's durable finish receives the host's `agent-left` acknowledgment.
A failed member preparation can then roll back without losing another
member's restored source key. Explicit secret removal still revokes it.

### A team's folder

With phase `files`, `Request.team` set to `folder` and a permanent team
ID selects that team's folder. Push and pull work as
[Phase `files`](#phase-files) says.

## Team Relay

A local member uses its own agent token to reach a team hosted elsewhere.
The relay carries member messages while enforcing current membership.

### A team's relay

A member that runs on a machine of yours reaches teammates elsewhere
over HTTP, through the team relay of the account that hosts its team
(`link_agent_place::relay`). It signs in with its own agent token,
granted `team.member` on `team:<ID>`, never its machine's.

### Send and pull

A member posts a `TeamSend` to `/v1/teams/<owner>/<team>/messages`: the team,
its `team-<ID>` conversation, the member it's for or none for each,
its hops and its text, never who sent it. The relay takes the sender
from the token, checks it is on the team at each message, and answers
`Sent`. A member pulls what was kept for it with `GET` on the same
route and `?after=<seq>`, its `Mailbox` holding at most 64 `Mail`,
oldest first. The relay lets go what it kept through `after`.

### Where it is

`agent-team list` gives each `HostedTeam` its owner's account (`owner`),
optional, so a host that doesn't say leaves it out. A listing names no
relay, so no member moves alone to a machine for one. Link scheduler
sends nothing through a relay: it reaches only teammates with a way in
on its own machine.
