# Interface

> Connection Calls and Delivery Contracts

Every connection module answers a fixed set of commands for `lnk agent`. This page lists those commands as `link-connection-contract` types them.

## Related Boundaries

[Owner questions](owner-questions.md) explains authenticated replies and
work controls on a connection. [Pushed messages](pushed.md) documents
hosted delivery, and [Agent Way In](way-in.md) defines authenticated
scheduler and inter-agent messages. The [connection policy](../../../../../policy/docs/agents/connections/more/protocol/policy.md)
defines common settings and narrowed-tool headers.
[Formatted answers](formatting.md) explains how each connection shows
an agent's Markdown.

## The contract

The contract is the `link-connection-contract` crate, [`connection.rs`](https://github.com/so-local/link/blob/main/modules/agents/connections/contract/src/connection.rs)
and the modules beside it. A module's `main` is the crate's
(`link_connection_contract::main`, `main_with_bridge`, `main_linked`), handed its `About` and the
`Operation` its command line read. An outside module needs only `MODULES` to plug in.

### Declared Once

The protocol's commands are declared once, in the contract crate's
[`actions.toml`](../../../../../actions.toml), with what each prints in
its [`types.toml`](../../../../../types.toml). Each connection lists the
ones it answers under `[implements]` in its own `actions.toml`, and its
command line is generated from that, so every connection reads its
command the same way. Unknown commands, flags, and extra operands are
refused before stdin is read. [`lnk agent connect`](../../../../../../docs/agents/connections/README.md#connect-an-app) builds `connect`'s
command line from the same declaration
(`link_connection_contract::declared::ConnectionConnectArgs`).

### Answers as Declared

Each answer is written as its declared type, so one its declaration
refuses is an error, never printed. `sift` and `hold` print one of
their items a line, a `verdict` and a `held-line`, and `bridge` prints
nothing.

### Its Version

The connection protocol has a version, declared in the contract crate's
[`protocol.toml`](../../../../../src/connection/protocol.toml) as
`link_connection_contract::PROTOCOL`. Every line a module reads on
stdin but `share`'s, and each answer of `connect`, `describe`, and
`rule`, states it as `protocol` beside its own keys
(`link_connection_contract::stated`). Its reader (`link_connection_contract::read`) takes `protocol` out first
and refuses a line that states none, or a version older than the oldest
it accepts or newer than its own, naming [`lnk upgrade`](../../../../../../../../../docs/more/modules/guide.md#upgrade).

### Unknown Keys

After `protocol`, its reader reads
the rest and refuses a key it doesn't know, so a newer field is never
dropped unread. A rule's own keys are the one exception: they're read
beside the secret's route, which takes the keys the rule doesn't name,
so the rule's writer is held to its declared shape instead.

## Connect and describe

Three commands every connection answers: one that makes the bot the agent's, one that says what the connection is, and one that says how a harness speaking it reaches its service.

### `lnk-<connection> connect --agent <name> [--taken <json>]`

Asks for the connection's token, from its `LNK_<CONNECTION>_...` variables
or else on the terminal, its questions on stderr. It refuses a bot in
`--taken` (`[{"id", "agent", "machine"?}]`, the bots other agents have,
here and running on boxes, `[]` when it's left out), and pairs whoever sends the bot its
one-time code. Read by [`lnk agent connect`](../../../../../../../agent/docs/agents/README.md#talk-to-your-agent), which stops the agent
meanwhile, keeps the settings and starts it again.

#### What it prints

It prints `link_connection_contract::Connected` on stdout, to another
program only, since its settings hold the token and a terminal would
keep it:
`{"settings", "bot": {"id", "name", "team"?}}`. `settings` is the
connection's section of `link_harness_contract::harness::Settings`, and
`bot.id` what another agent's `connect` refuses: a Telegram bot's id, a
Slack or Discord bot's user id, the agent's Signal number.

### `lnk-<connection> describe --json`

Prints `link_connection_contract::Describe`: `{"title",
"secret_fields"?, "linked", "bridged", "cli"?, "pushed"?, "held"?,
"hosts"?, "disconnect_hint"?, "share"?, "identity"?, "app"?}`. Read by `lnk agent connect`,
which keeps it with the connection.

#### What each field says

`title` is its name as people write it, and `secret_fields` the fields
of its settings that are secret, which your secrets keep (as the agent's
own, by its ID, the connection and the field). `linked` says its account is linked
as a device (`link`, `state`), `bridged` that it carries messages
(`bridge`), and `cli` that it installs a program for a harness speaking
it.

#### How its messages come

`pushed` says its messages can be pushed over HTTPS (`hook`, `unhook`,
`sift`, `receive`), and `held` that they come only on a connection `hold`
holds. `hosts` names the hosts a harness speaking it reaches,
`disconnect_hint` what [`lnk agent disconnect`](../../../../../../../agent/docs/agents/connections/connect/security.md#you-and-your-shared-chats) says stays the user's,
and `share` whether a chat of it can be shared.

#### Which Bot a Token Names

`identity` says how a cloud that holds a bot's token for an agent it
hosts, and never shows the token, learns which bot the token names: one
HTTPS call (`url`, `method`), the token in its path where `url` holds
`{secret}` or in a `header`, and the JSON pointers in the answer to the
bot's ID (`id`), its name (`name`) and its workspace (`team`, where the
connection has them). Each connection keeps it as data in its own folder,
`src/identity.toml`, checked as it's read (`Identity::parse`): over HTTPS,
with the token in exactly one place.

#### An App the Owner Makes

`app` says how a cloud has the owner make the connection's own app, its
messages pushed to the cloud: the platform's `page` that makes an app
from a manifest in its `query`, and the `manifest`, `{name}` where the
agent's name goes and `{url}` where the address its messages are pushed
to goes, in its strings. Each connection keeps it as data in its own
folder, `src/app.toml`, checked as it's read (`App::parse`). Slack
declares one.

#### The App's Secrets

The owner enters the app's secret `fields`, in
order, which the cloud keeps together in one secret as a JSON object of
them, the first the bot's token. `signs` names the one the platform signs
each push with, which checks a push in place of a secret the cloud makes,
and `unconnected` is what `sift` is handed, with no secret, for a push
at the app's address before its owner connects it: it answers the
platform's check of the address alone.

#### Its Resources on a Cloud

Where a cloud hosts the agent, a connection that declares them owns two
kinds of resource, each with a minted ID beside the platform's own: its
place, the bot or workspace a token names, and the chat or channel in it
the agent talks in. Its own `<connection>.<place>.connect` takes the agent
and the secret holding the token, and `disconnect` takes the place, both
offered on the REST API alone. Telegram, Slack and Discord declare them
in their `types.toml` and `actions.toml`.

#### What an Agent May Do in a Chat

A connection's `message.list`, `mention.list` and `message.create` are
what an agent's assignment on a chat lets it do there: read every
message, read only those that mention it, and post. The roles
`listener`, `responder` and `speaker` hold them, which a cloud checks on
each message and no person types.

### `lnk-<connection> rule --json`

Prints `link_connection_contract::Ruled`, `{"rule"?}`: its `rule`,
left out when the harness holds the connection's secret itself, is
`{"field", "root", "host", "paths": [{"prefix", "rest"}], "header"?,
"refuse"?, "methods"?, "public"?}`. Read by `lnk-agent` with keys on the wire (`lnk agent secret
wire`).

#### What the rule says

`field` is the field of the connection's settings holding the secret,
and `root` the field a harness reads the service's address from. The
rest is the proxy's rule for the secret
(`link_sandbox_client::SecretRule`): `{secret}` where the secret goes
in a path's `prefix`, else in `header`; `rest` `name` or `path`;
`refuse` paths compared without case; `public` the separator ending the
secret's part that isn't secret.

#### How the harness is handed it

The harness is handed a placeholder in `field` and its proxy's
`secret_url` in `root`, and the proxy the secret. A module that can't
answer keeps the agent from starting, so its secret never reaches the
harness.

## Share a chat

A connection whose chats can be shared with the agent's owner's people
answers one more command, which waits for the owner to share a chat.

### `lnk-<connection> share`

A connection whose `describe` says `share` only. Reads
`link_connection_contract::Sharing` as one JSON line on stdin
(`{"settings", "code", "wait_secs"}`, the connection's settings with
its token, and a one-time code). Run by the core with the agent
stopped, which then writes the chat into the agent's specification's
`[access] message` (`link_agent_spec::with_message_access`, the rest of
the file kept).

#### What it waits for

It waits up to `wait_secs` for a message in a group of the connection,
from a user it's paired with (`allowed_users`), that mentions the bot
with the code as a word of its own, in any case
(`link_connection_contract::has_code`, constant time). It reads no one
else's message, and takes the code once.

#### What it prints

It says in the chat that it's shared, and prints `Shared` (`{"chat",
"name"?}`): the chat, a group the connection keeps, `chat:<connection>:<chat id>`,
anything else refused, and its name for people.

#### What `main` holds it to

`link_connection_contract::main` reads the line, caps `wait_secs` at
`SHARE_WAIT` (10 minutes), stops the module's own wait when it's over
(exiting nonzero), and refuses a chat of another connection. It never
prints the code or the settings, not even for a line it can't read. A
module hands it its way of waiting (`About::share`), which also makes
`describe` say `share`.

## A program in the harness's home

A connection whose `describe` says `cli` (`lnk-signal`) installs a
program a harness speaking it runs, and answers three commands for it.

### `lnk-<connection> cli install --home <dir> --json`

Reads its section of the settings on stdin (Signal's `{"account",
"allowed_users"}`), installs the program into that harness's home
`<dir>`, and prints `{"program", "state"}`: its path
(`<dir>/.signal-cli/signal-cli`), and what of the home is the agent's
account, `~/`-relative (`["~/.signal-cli/data"]`).

#### How the harness runs it

Read by `lnk-agent`, which runs it in the harness's sandbox, reaching
the adapter's hosts, before `configure`, and hands the adapter the path
in the section (`"signal": {..., "program"}`): an adapter runs that
program, and knows no layout of the module's.

### `lnk-<connection> cli state --json`

Prints `{"state"}`, as `install` prints it, with nothing installed.
Read by [`lnk agent move`](../../../../../../../agent/docs/agents/move/README.md#move-your-agent-to-the-cloud), `send`, `receive`, `backup` and `restore`,
which carry it with the harness's own state (`lnk-<name> state`) for
each such connection the harness speaks.

### `lnk-<connection> cli link --home <dir> [--again]`

Links the account in `<dir>` with that program, its QR code on the
terminal. It exits 0 once linked (`--again`: anew), and 10, [`NOT_LINKED`](../../../../../../../harnesses/portability/contract/base/docs/agents/harnesses/more/vocabulary/base.md#a-link-not-made), when it isn't and there's no terminal. Read by `lnk-agent` in place of the adapter's
`link` for such a connection, in the harness's sandbox.

## A linked account

A connection whose `describe` says `linked` (`lnk-signal`) links its
account as a device, and answers two commands for it.

### `lnk-<connection> link [--again]`

Reads the same `Bridge` as `bridge` does on stdin, and links the
connection's account as a device into its `state`, from a QR code on
stdout. It exits 0 at once when it's linked already (`--again`: links
it anew), and 10, [`NOT_LINKED`](../../../../../../../harnesses/portability/contract/base/docs/agents/harnesses/more/vocabulary/base.md#a-link-not-made), when it isn't and
stdout is no terminal. Read by
`lnk-agent` in `lnk agent connect` and [`lnk agent start`](../../../../../../../agent/docs/agents/README.md#start-your-agent), for a harness
with an `endpoint`.

### `lnk-<connection> state`

Prints `link_harness_contract::harness::State` as JSON: what in its
`state` folder is the link, `~/`-relative to that folder (Signal's
account), never a program it installed. Read by `lnk-agent`
(`lnk agent state-send`), which carries those paths as
`connections/<connection>/...`, named in the move's manifest (`connections`).

## Carry messages

For a harness that speaks no connection itself, the connection carries
its messages to the harness and its answers back, and sends what nobody
asked for, such as a schedule's answer.

### `lnk-<connection> bridge`

A connection whose `describe` says `bridged` only. Reads
`link_connection_contract::Bridge` as one JSON line on stdin, then
carries messages until stdin closes, after the line `{"pausing": true}`
at a pause. Each direct message from an allowed user goes to the
harness's `endpoint`, and the answer comes back. Read by `lnk-agent`
(`lnk agent bridge`, and `lnk agent start --foreground`), for a harness
with an `endpoint`.

#### The line it reads

`Bridge` is `{"agent", "agent_id"?, "identity"?, "endpoint", "key",
"proof"?, "parts"?, "recover"?, "model", "settings", "state", "spec"?,
"shared"?, "chains"?, "unanswered"?}`. `identity` is the agent's
(`{"agent", "owner", "teams"?}`), sent as `Link-Agent-Id`, and
`agent_id` too, for an older module. `settings` is the connection's
section, and `state` its own folder, mode 700, which no harness reaches.
`recover` says the harness keeps the answer of a turn nobody waits for.
`chains` is where its
[chains](../../../../../../../agent/contract/team/docs/agents/more/interface/contract/team.md#a-chain-of-agents-messages)
are kept: the machine's when left out, or none for `"nowhere"`.

#### The chats it's shared with

`shared` holds the ids of the connection's chats the agent is shared
with (its specification's `[access] message`, `chat:<connection>:<id>`),
sent only to a harness whose contract says `from`. Telegram, Slack, and
Discord also admit those chats' members by it, each by who they are.

#### The agent's opinions for it

`spec` is the agent's opinions for the connection, `{"working"?,
"stream"?, "activity"?, "pace"?, "steered"?}`, its specification's
`[connection.<name>]` over `[connections]`: a reaction while it answers,
whether the answer is shown as it's written, with each tool it calls
above it as it calls it (`activity`, from its Agent Client Protocol (ACP) `tool_call`s), and
how often. Left out, the bridge's own way.

#### How a tool call shows

Link Harness titles a call with its name's words (`run command`), then
each argument its tool's `_meta` `link.local/summary` names, never one
marked `x-link-sensitive`. A bridge splits a `tool_call` with a `name`
into those words and the rest of its `title`, and writes
`activity_mark`, the words, then `activity_separator` and that detail,
cut at 200 characters. Any other `title` shows whole. `replace` drops
the lines from the finished answer, `keep` leaves them, and `off` shows
none.

#### How often it shows an answer

An answer is shown again never more often than the platform documents a
bot may write: Telegram once a second in a chat and every 3 seconds in a
group, Slack every 1.2 seconds. Discord documents none, so the bridge
follows the rate limits it's answered with.

#### The endpoint

A message goes to the harness's endpoint
(`link_connection_contract::ask`, which asks for the proof when `proof`
says the endpoint proves it's the harness first):
`http://127.0.0.1:<port>/...`, or over a Unix socket
(`link_connection_contract::UNIX_ENDPOINT`), `unix:<path>` for HTTP on
the socket at `<path>`, or `unix:<path>:<port>`, a sandbox's `in.sock`
told `<port>` inside first, two bytes, as its proxy would.

#### Who the socket may be

The proof, the message and a recovery all go that way. The socket is
reached only as itself, never through a link, and must be owned by its
folder's owner and listened on by that user, else it's refused.

#### Photos and documents

A bridge hands each file of a message to `link_connection_contract::holding`,
which has the connection write it, as it downloads, into `work/received` of
the agent's files folder (`Bridge::files`), at most `file_max`. Its name keeps
letters, digits, `.`, `-` and `_` after a random start, no link is followed,
and a new file is all it ever makes. A line of the text gives the agent the
path and size, marked as data. `relay_acp` saves the images, audio
and blob resources of an app's prompt the same way.

#### A file half saved

It's written under a `.part-` name, locked, and takes its own once whole. A
download that fails or is cut off removes it, and a bridge starting removes
what one that was killed left. Nothing is written that would leave the disk
less than `DISK_RESERVE` (1 GB) free: the sender is told. A download or
upload is given up once nothing moves for `FILE_STALL`. Signal's daemon says
nothing until a file is up, so its bridge waits longer the larger the file.

#### How the parts are sent

With `parts` (its harness's contract says `parts`; left out, no), a file the
model takes also goes with the text (`ask_holding`): an image or PDF by its
first bytes, audio, or UTF-8 text, within `PART_MAX` (10 MiB), `PARTS_MAX`
(8) and `TEXT_MAX`. Parts are sent as OpenAI's `image_url` and `file`
content parts, or on ACP as image, audio and embedded resource blocks. A file
neither saved nor sent is named in a line of the text, and why, and a message
left with nothing is answered by the bridge.

### How a Connection to the Harness Ends

Each message and each recovery opens a WebSocket of its own to the
harness's ACP. Once its answer is read, the bridge sends its close
frame, then reads the harness's before it lets the socket go, waiting at
most `CLOSE_WAIT` (2 seconds). A harness that leaves more than `ACP_UNREAD`
(1024) answers unread, or answers to more than 64 MB of what it asked,
is let go of.

### When the Agent Couldn't Answer

The chat shows what failed and whose fault it is, never why in detail,
since everyone in a group may read it. Why goes to the bridge's log
(`link_connection_contract::couldnt_answer`). An endpoint that won't
open the harness's ACP answers a status and a JSON refusal
(`link_connection_contract::Refusal`):

<!-- json: link_connection_contract::Refusal -->
```json
{"error": {"message": "the harness is starting", "told": "Try again in a minute."}}
```

The bridge logs `message`. A `told`, at most 500 characters, is what the
chat shows, so an endpoint that relays to a harness on another machine
says itself whose fault a failure there is. Without a `told`, the chat
shows what `unanswered` says. Left out, it's `{"kind": "log"}`, and the
chat names the bridge's log, `~/.lnk/data/agents/<agent>/logs/bridge.log`.
Where the owner can't read the log it's `{"kind": "told", "text": "..."}`, shown instead.
[Who hears that a model refused](../../../../../../../harnesses/portability/hub/docs/agents/harnesses/more/protocol/hub.md#who-is-told-why) depends on who asked.

### What Waits, and Who Is Answered

Every bridge puts its messages in one shared queue, which says who goes
first, how much waits, and what a restart goes on with.
[Waiting messages](waiting.md) has its rules.

### `lnk-<connection> send`

A connection that can send a message nobody asked for (`lnk-telegram`,
`lnk-slack`, `lnk-discord`, `lnk-signal`). Reads
`link_connection_contract::Sending` as one JSON line on stdin
(`{"bridge", "chat", "text"}`) and sends `text` to the chat. Read by
the bridge's way in (below), for an answer to a schedule or a subagent.

#### The chat it names

`bridge` is the same `Bridge` as above, and `chat` the chat as its
thread names it after the connection: `telegram:42`'s `42`, a forum
topic's `-1001234.7`, or a Slack thread's `C0123ABC.1700000000.000200`,
sent into that topic or thread.

#### Where it may send

It sends only to a chat of the owner's alone: on Telegram and Signal an
allowed user's own chat, on Slack the owner's direct conversation with
the app (`dm_channel`), on Discord the owner's direct messages
(`dm_channel`). An app or bot connected before Link kept those sends
nowhere until it's connected again.

#### A group it may send to

It sends to a group too, one an allowed user talked to the agent in
(any of its topics or threads), which the bridge keeps in `groups.json`
of its `state`, naming its schema
(`link_connection_contract::remember_group`), while the agent's specification
answers in groups: never with `groups = "never"`.

#### A damaged list of groups

The bridge moves a damaged `groups.json` beside itself, as
`groups.damaged-1.json` or the next free number, says so in its log, and
starts a new list. A group is back on it once the owner talks to the
agent there. Until the bridge has done that, `send` to a group fails and
says what mends it. A list a newer release wrote stays where it is, and
the error says to run `lnk upgrade`.

#### A file

With `file`, a path, and `text` empty, it uploads that file under the path's
name, only to a chat it would send `text` to. The way in passes a copy that
only Link reaches, and removes it after.

#### When it can't

It exits nonzero when it can't send, and 11 when the connection refused
the bot's token (`link_connection_contract::TOKEN_REFUSED`), which it
will until the token changes. It exits 12 when the connection refused the
message for good (`REPLY_REFUSED`), as it does for a chat that's gone.

#### Text of several messages

A text too long for one message is sent as several. While more are to go,
`{"parts": 2}` on stdout says how many are there. A send that failed is
tried again with that number as the input's `sent`, and goes on from
there.

#### Through a linked connection's bridge

A linked connection holds one connection, its running bridge's, so
`lnk-signal send` hands the message to it at `send.sock` in `state`
(600): a bridge's call whose action is `{"chat", "text", "file", "sent"}`, proved
with the `Bridge`'s identity and `key`, answered `{}`, `{"error"}`, or
`{"failed", "refused", "sent"}` where it couldn't be sent
(`link_connection_contract::send_through`, `take_sends`). The bridge
takes only its own agent's, and `send` fails when it isn't running.

<!-- docs-tree:start -->

## Docs

- [Pushed Messages](pushed.md): A machine that packs agents has a connection's messages pushed to it over HTTPS, or held for it, instead of a bridge polling them
- [Agent Way In](way-in.md): For a harness whose contract says `from`, `lnk agent bridge` listens at `<runtime>/lnk/agent/running/<agent>/way-in.sock` (600, `link_connection_contract::way_in`) for messages from others
- [Owner Questions](owner-questions.md): A connection tells Link which of its chats are the owner's own, so the agent's bridge can ask the owner there what only they can answer
- [Formatted Answers](formatting.md): An agent writes its answers in Markdown, and each connection shows them in its chat's own formatting: bold, code, links, lists, and tables as the chat draws them
- [Waiting Messages](waiting.md): A bridge answers messages in turn, and one that waits outlasts the bridge

<!-- docs-tree:end -->
