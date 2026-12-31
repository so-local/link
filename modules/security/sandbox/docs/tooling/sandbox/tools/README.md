# Tools and Asking

> Tools Go Out, Your Logins Stay Home

**[Tools run outside every sandbox](../security.md), and the sandbox asks you before a tool's
call or a page goes through.** A call that asks
waits for your answer, and you list and give answers in [Sandbox
Questions](questions/README.md). You see what a tool's server offers, by
the names you allow, in [Tool Calls](tool-calls/README.md). List your
configured tools and their approval requirements with one command.

```sh
lnk sandbox tool list
```

## Tools that run outside

`lnk sandbox tool add`, then `--tools.names`, as in [`lnk agent permission add --tools.names`](../../../../../../agents/agent/docs/tooling/sandbox/permissions/README.md#choose-what-your-agent-can-reach): an MCP
server you add runs outside every sandbox, with your logins. That's its
point, and what it can do is yours to choose.

### Tool Definition

`~/.lnk/safe/sandboxes/tools/<name>.json` (600), read by the proxies outside,
never through a link: its command, a snapshot of a few variables
of your environment, and `--env`, which may hold a token. Every value of
its environment is held as a secret where Link reads it (never printed,
zeroed when dropped), written as it is only in that file, and given to
the tool's server alone, in its environment.

### What a Tool Runs With

Your `PATH`, `HOME`, user, locale, `TMPDIR`, SSH agent and desktop
session (`DISPLAY`, `WAYLAND_DISPLAY`, D-Bus) as they were when added,
and no more. A tool saved with any other field is refused.

### Where a Tool Runs

A tool runs in `/`, never the folder it was added in, which a sandbox may
write: an argument written from there (`.`, `./`, `../`) is refused,
and `lnk sandbox run` refuses a relative path from `/`. Its files, with
what their interpreter loads beside them (`node_modules`), go in a
folder no sandbox writes, which Link can't know for you.

### Reaching a Tool

A sandbox reaches only the tools its specification names, at
`/_link/url/<secret>/mcp/<name>` on its proxy (`$LNK_TOOL_<NAME>`), the
secret its proxy's, never logged: one request per connection, a body of
8 MB at most, one JSON-RPC message, no batches. Its proxy's `mcp` route
hands each to the sandbox module's bridge (`lnk-sandbox
bridge`), outside every sandbox, which runs the tools and keeps each
sandbox's sessions apart.

### Sessions

Each session a client starts is a server of its own; a sandbox keeps at
most 8 of each tool (a ninth ends that tool's least recently called,
never another tool's), a session with no call for 5 minutes ends, its
server with it, and at most two of one sandbox's start at once. The rest
of that sandbox's wait their turn, and one still waiting after 60 s gets
a 429; another sandbox's never wait on them. A sandbox's sessions end within a
second of the sandbox, whether it was stopped, its run is over or its agent
sleeps.

#### Session Limits

A server has ten minutes to start, since one may download itself first, and
its session is kept for the next call. A session holds at most 64 calls waiting
on its server, and refuses the next, so a server that never answers holds
no more. A call to a server that isn't reading waits for that server alone,
and other tools' and agents' calls go on. What a server says of its tools
is kept from its latest listing
alone, at most 1,024 tools, so a server listing ever more names grows
nothing.

#### Memory for Calls

One bridge serves every sandbox, so each agent's calls hold a part of its
memory. An agent's calls on their way and the answers they get may hold 96 MB,
counted as each message comes, as it's parsed and as it's sent on. A call its
tool has whole holds none. All
agents' together may hold 256 MB, beside 1 MB each agent always has. What a
[namespace](#namespace-servers) holds of a call is counted beside it. A call
past a limit gets a 429, or a 413 when no part could hold it, and
other agents' calls go on.

#### Answers Too Large

An answer too large to hold fails its own call alone, and the error says the tool ran and what it did stands.

#### Questions Waiting

An agent has at most 8 questions waiting at once, over all its sessions and
namespaces. A question counts until it's answered, its time is up or the call
that asked is given up. The next call that asks is refused
with an error that says so, and other agents' calls still ask.

#### Session Settings

`tool_sessions`, `tool_idle` and `tool_starts`, read from Link's
settings the bridge is started with, never from the home a proxy runs
with, which for an agent is its harness's.

#### Client That Closes

A client that closes its connection before its session has started gets
none: the server is stopped and holds no place. One that closes it
before a call is answered lets the call go, and its session stays. On
Linux, one that only shuts its writing after its request (a half-close)
hasn't closed it, and is answered; on macOS, whose proxy is reached over
TCP, where the two look alike, that counts as closing it.

#### Server That Ends

A session whose server ends, killed or on its own, is gone at once. Its
next request is answered as gone, and the client starts another
session, so no call is written to a server that's no longer there. A
server whose input is gone before its end is seen is found when a write to
it fails: nothing was delivered, so that request is answered as gone too
and sent once to the session the client starts. So is the next request
after one given up while it was being written: a server left with part of a
message gets no more.

#### Server That Ends During a Call

A server that ends with a call in hand may have done it, so that call's
answer says that its outcome is unknown and to check before repeating it.

#### Tool Added Again

A tool added again with another command, folder or `--env` (a token
replaced) ends the sessions started before: their next request is
answered as gone, and the client's next session runs as the tool is
now. A call still waiting for your yes is refused, and is asked again
when it's made again. An agent's start does this to its own tools only
where one changed, such as when it runs with another `PATH`. Removing a tool ends its sessions: the next call is refused.

#### Keys Added Again

A tool added again with a key it had, the same program with the same
arguments, keeps the other variables it was given, an address among
them. Anything else, a plain variable changed beside a kept address
included, is another server: where its key goes to an address
the tool has, you're asked first, and with no terminal it's refused. A
yes that ends up unused, as when you took the tool away, isn't kept: the
same call asks you again.

### What passes between them

The client's own capabilities are removed from `initialize`, and what
the server asks of the client is refused outside, so no server reaches
the sandbox's folders or a model through it. Its notifications stay
outside. Listing its tools, prompts and resources passes as it is.

#### Answers to a Harness From Outside Link

A tool's answer says itself twice, as text and as a typed copy (MCP's
`structuredContent`). Link's tools fence what a page, a file or a program
said, in the text alone. Claude Code shows its model the typed copy
alone, so a harness that isn't Link's is given a fenced answer as its
text, with no typed copy. Link's own programs are given both.

### Calls that ask

Each `tools/call`, `resources/read` and `prompts/get` goes through only
if the tool's rules allow it (`--add` with the call's name, or with
`resources/read` or `prompts/get`; or `--ask none`, or `--ask others`
until [someone else has talked to the agent](../reach.md#asked-for-others)). A server's hints,
such as MCP's `readOnlyHint` or `destructiveHint`, are shown and never
skip asking. Otherwise the bridge asks you.

#### Calls in a Stopped Conversation

An agent's harness says with each call which conversation the call is made in (`link.local/thread`), the number its work was made under (`link.local/number`), and whether a message of yours is among those the turn answers (`link.local/owners`). The bridge checks the agent's stops before asking you and again as the call goes out. A call whose conversation is stopped, paused, archived, or being deleted never runs, and its answer is an error result that says what holds, with the details for the harness in `link.local/stops`.

#### Stops While a Call Is Under Way

A stop command waits for a call that is halfway to its tool before saying that the conversation is stopped. A stop written while you are asked about a call refuses that call, whatever you answer. A call is also refused when the bridge can't read what was stopped.

#### Calls That Name No Conversation

The bridge refuses a call with no conversation or no number where the agent's harness names both on every call. Other harnesses may name none, and a stop then reaches their calls through the harness alone. A command you type yourself is in no turn and needs neither. A command you type in a chat, such as `/tasks`, is called with that chat's name and your message's number. A program in the sandbox that calls the same action may name only a conversation being answered, never another whose tasks it could then list or stop.

#### Calls in their server's words

A tool's server can say what a call would do, such as the button a click
presses, by naming its calls under `link.local/describe` in its
`initialize` capabilities. Before you're asked, Link sends it the call's
`params` by that method. Its `words` come first in the question, marked
as its own, not Link's. Its `asked` goes back in the allowed call's
`_meta` as `link.local/asked`, so the server does that or nothing. A
sandbox can't set that field. A call its server fails to describe within
a minute is refused, and you aren't asked.

### Messages Without an ID

A message without an id reaches the server only if it's one of MCP's own notifications
(`initialized`, `cancelled`, `progress`, `roots/list_changed`): a
`tools/call` sent as one, which some servers would run without an id,
is refused. Once its client leaves, a tool that isn't reading has five
seconds to take one.

#### Call IDs

A client picks its calls' IDs, and two of its calls may have the same. So the
bridge gives each call an ID of its own at the tool, and the answer the ID its
client gave. A cancel reaches the tool with the ID that the call has there.

### Logged

Each request is a line in the wire's log (`mcp`, the tool and a call's
name, never its arguments or answer), and refused calls count toward a
pause.

#### Outcome Kept

What's kept of a call an owner allowed is whether it worked. Of one that failed, Link's store and the owner's chats hold only that the tool answered with an error: the answer itself goes to the caller alone.

### Tools at a URL

`--url` is a stdio server of Link's own, `lnk-sandbox
mcp-remote`, run outside like any other. The server reaches `https://`, or
`http://` on this machine only, and sends each message as streamable
HTTP's POST with the server's session. Its headers, a token among them,
are in its definition's environment (`LNK_MCP_HEADER_<n>`), never in a
sandbox or on a command line.

#### When a tool fails

A tool that can't start, or whose server fails a call, answers the
sandbox with the tool's name and what failed, such as a status or a
refused connection. It never names the tool's command or its URL, which
may hold a key. To find the cause, read the log outside the sandbox:
`sandbox.log` beside the [bridge's socket](../files.md), or a shared
tool's own log beside its hub's. It names the program that didn't start,
or the server's host and the error, and leaves out the program's
arguments and the URL's path and query.

## Shared Tools

`--shared` runs one server for every session of every sandbox naming
it, under a hub, `lnk-sandbox mcp-shared`, which the first
bridge to need it starts outside every sandbox. The bridge still asks
its tool's rules before a call reaches the hub. The sessions share one
server, and whatever it keeps between calls, so share only a tool meant
for everyone who names it.

### Hub Socket

The hub listens on a Unix socket in Link's settings
(`sandbox/tools/<key>.sock`, 600), which no sandbox reaches,
`<key>` signed with a secret this machine makes once and keeps
(`sandbox/tools/.key`, 600) over its name and what it runs as, its tokens among
it, so the name, which every user of the machine can list, tests no
guess of a token.

### Each Session's Answers

The hub passes each session's messages on with ids of its own, so an answer
goes only to the session that asked. Each session's answers are written
on a thread of its own, so one that stops reading holds up no other, and
one with 64 answers unread is ended.

#### What the hub says

What the hub says to the server (a ping's answer) is written apart from
the thread that reads the server, so a server writing while it reads
nothing never stalls it.

### One hub

A lock beside it keeps it to one hub; a tool defined again gets a hub of
its own, and the old one stops once idle. A hub that stops idle kills
its server, and what the server started, never only closing its input.

### Hub Folder

The bridge hands the hub Link's settings folder (`--dir`), which it
takes only if it's a folder of the user's alone, not a link, so a hub
started for an agent's tools listens, reads the definition and keeps
`shared_idle` there, never in the harness's home.

### Hub Unit

Where systemd runs Link's services, the hub runs in a user unit of its
own (`lnk-tool-<name>-<key>`), so no agent's stop ends it or counts it
as its own; elsewhere, in a session of its own, which a stop
[leaves and never counts](../../../../../../../packages/service/docs/more/libraries/runtime/services.md#what-outlives-a-run).

#### What the unit is handed

`HOME`, `PATH`, `LANG`, `XDG_CONFIG_HOME`, `XDG_RUNTIME_DIR` and Link's
`LNK_*` variables by name, never on `systemd-run`'s command line, and
none whose name holds `TOKEN`, `SECRET`, `KEY` or `PASS`; what it's handed is in the
unit's environment, which your user and root can read (`systemctl
--user show`). Memory's service unit is handed the same.

### Hub Log

Beside its socket, the hub keeps at most 1 MiB of its server's output while
it runs, and a log past that when a hub starts is kept once as
`<key>.log.1`.

## Asking you

The sandbox's bridge asks for each route that asks you (a tool's call, a
page to open), one question at a time in each conversation, and allows that call once. The
first answer counts, from whichever way it was asked, and no answer in
time is no. Unanswered, the refusal names the `--add` that lets it
through. A question waits as long as the agent that runs the sandbox
says (`[connections] ask_wait`, ten minutes in Link's specification), and for any
other sandbox two minutes (`ask_wait`, at most a day, from Link's
settings). It's asked every way there is at once:

1. A dialog.
2. Its proxy's controlling terminal.
3. A waiting question.
4. For an agent's sandbox, the owner's chats.

### Dialogs

macOS's `osascript`, passed the text as an argument, never as script; or
Zenity's text viewer or KDialog, followed by an empty answer form. They get the
desktop session's variables that `wrap` passes the proxy (`--desktop`),
and its route the bridge, never the sandbox. Answered another way
first, the dialog's program is stopped, which closes it, and a click
after then is no answer.

#### Where Dialog Programs Are Found

Dialog programs, a notification, and your browser are found in the system's folders
(`/usr/bin`, `/bin`, `/usr/local/bin`), never on the program's `PATH`,
which can name a folder the sandbox writes.

### Proxy Terminal

With a random six-character response code to type back: the proxy answers the
bridge's waiting question there. Anything else refuses it.

### Waiting Questions

A yes with a condition allows nothing, and the question waits on for a plain yes or a no. A call that your rules allow asks nothing and writes nothing. An approved call is followed to its answer even if its client disconnects, and an unknown outcome never becomes a second run.

#### When a Tool Stops Reading

A call waits for its tool to take it, and holds up no other tool, no change to a tool and no stop meanwhile. A tool may read nothing for as long as it works on a call that someone waits for. One that takes nothing for two minutes otherwise has its session ended, and the next call starts another. A session whose call was given up halfway takes no more either, and the calls its tool has are answered first. A tool that has closed its output can't answer, so it gets no call.

#### What a Tool Sees Before a Call Is Made

A tool gets the end of a call only once everything it must pass is checked again, so a stop, a grant taken back or a tool removed on the way means that the call is never made. It can have the beginning of a long call before that, arguments included. That's half a message, which a tool that reads MCP acts on in no way.

#### When the Caller Leaves

A program that closes its connection or cancels its call ends the question, so an answer that comes later makes no call that nobody hears of. A call that's cancelled is answered at once, as never made.

#### When the Caller Leaves a Call at Work

A tool that already has the call works on, and its outcome is kept for your conversation. That lasts half an hour, and each agent has at most eight such calls. Past either, the oldest call's outcome is settled as not known, and its tool is stopped once no other call needs it.

#### Approvals That Make No Call

The bridge checks again once you say yes. If the tool or its rules changed, the sandbox was stopped, or the conversation is held, the call isn't made, and each chat that was asked hears why.

### Shared Decisions

The owner's questions are in `~/.lnk/safe/link/approvals/`, in a folder for each agent and one for the sandboxes that run none. Every surface, a native dialog shown alone included, ends a question the same way, and has a code to answer it by until it's over. `lnk sandbox question list` displays full review and the code for `lnk sandbox answer`. [Question Files](../../../../../../../packages/interactions/docs/more/libraries/interactions/questions.md) says how the first answer counts, and how a yes makes one call at most.

### Owner's Chats

For a sandbox an agent's harness runs in, the agent's bridge sends the
question to its owner's direct chats, with its separate code to reply
with: the code alone allows it, `no` and the code refuses it. The
[agent's bridge](../../../../../../agents/agent/docs/agents/more/interface/bridge.md#questions-on-your-chats)
says where it asks.

#### Only while someone can answer

A tool's call that nobody but a dialog would see is asked in that dialog alone, and refused at once if no surface is available. Otherwise it waits while a proxy's terminal, its agent's owner chats, or a turn its agent's owner waits on, such as [`lnk agent chat send`](../../../../../../agents/agent/docs/agents/chat/README.md#send-one-message-from-a-script)'s, can answer. Kernel-locked presence records track these routes without holding any lock another agent needs while the owner considers the request.

### What a Sandbox Can't Do to a Question

Nothing in a sandbox draws on the screen or reaches Link's settings, so
it can neither fake a dialog nor answer one or a waiting question. It
never sees a question's code either, so it can't answer one on a chat.

#### Questions on a Terminal

With no desktop or over SSH, the program shares it: it can type (macOS)
but not read what's written, so it can't answer, but it can write over
the question's text, so what the question names can be faked there. The
code you type still allows only the call that asked.

### Metadata in a Question

What Link sets on a call is left out of a question unless it changes what a yes allows, so the call's name and number never show. A question says, after who asks, whom the call answers when that isn't plainly the owner, a conversation other than the one the call is checked in, and any field Link doesn't set. What a call holds beside its parameters reaches the tool too, so it's shown with them. Anything in these that isn't a plain ID is written as JSON, so it never reads as Link's own words.

### What a Call Takes From Its Turn

A `task` that names no tools or no model gets its turn's, so its question says which. The question of a `fetch` says which hosts the agent's settings let it fetch from.

### Question in Full

A dialog, a chat or `lnk sandbox question list` shows the complete bound review. Control characters, and any character that shows nothing itself, are rendered visibly. Details are never truncated to enable an authorization. A surface that cannot carry the complete review is refused rather than asking the owner to approve hidden scope. Tool-server hints remain labeled as unverified claims.

## Namespace servers

A host can expose existing local MCP servers as one namespace using a
private `Namespace` definition. It chooses every action's targets; callers
supply arguments and a `kind` selector, never a server name or address.
The namespace derives its discovery schemas from the original servers.
An action says it only reads (MCP's `readOnlyHint`) only when every
original tool it reaches says so, so a caller may run it beside other
reads. Any other action says nothing, and is taken as a change.

### Instructions

An MCP server's `initialize` answer may carry `instructions`, its
guidance to the model on using its tools. The namespace's own
`initialize` keeps each provider's, under the `kind` values that reach
it, since a provider's guidance names its own tools, which the namespace
serves as its actions.

### Keepalives

An MCP `ping` confirms that the namespace is responsive without starting
providers or dispatching actions. It does not grant access or bypass
the approval checks on subsequent tool calls.

### Unavailable Providers

The namespace opens a provider when a listing or call first needs it,
waiting at most 20 seconds, or less when its definition's timeout is
shorter. Those that want one provider at once wait for it together. A
provider that doesn't answer is left out of that listing, and for 5
seconds of any other. The next listing or call that wants it after that,
or once it's added again, tries it again, so a provider
added or repaired later appears without reconnecting.

### Calls to Unavailable Providers

A call that reaches a provider still unavailable fails, naming the provider and why.
A harness that logs failed calls, as Link Harness does, puts that reason
in the agent's log, where [`lnk agent log show`](../../../../../../agents/agent/docs/agents/start/log/README.md#read-the-log) shows it.

### Shared Providers

The tools bridge serves a sandbox's namespaces itself, and they share one
session of each provider. An agent whose `task` and `cron` both reach its
scheduler runs one scheduler. Another sandbox's namespaces never share
them, nor does the owner's command line.

### Provider Sessions

A namespace releases each provider after the sandbox's `tool_idle` with
no listing or call using it. Keepalive pings retain no provider. A closed
provider is replaced before the next dispatch, even when descendants
keep its output open. Calls waiting for review or an answer keep their
provider, and the idle budget starts when the last call finishes.
A call whose delivery has begun is never replayed
after losing its answer. The next call opens a fresh session, and
closing the last namespace that reaches a provider ends its session.

### Calls Given Up

A call its caller cancels, or whose time or session ends, is given up at
once. The provider that has it is told, and no longer counts it among its
waiting calls. If it was waiting on your answer, a yes that comes later
makes no call. A call bound to an agent's work, or that you allowed, is seen to its
end once it was made, so its outcome is still recorded.

### Selection

An action with several targets requires `kind`, unless the host marks it
as a broadcast read. A mutation selects one target, retaining that server's own tool name.
Such an action is offered as one object schema, since models' APIs refuse
a union at a schema's top: every target's properties, `kind` naming each
target, and required only what every target requires. Each call is still
checked against its chosen target's own schema.

#### Broadcast Reads

A broadcast joins what each target answered under its kind: its typed
copy (MCP's `structuredContent`), else its text. The joined answer never
holds one tool result inside another, so a person reads each target's
answer as it is.

### Approval and lifetime

Every call reloads its provider definition and checks its current approval
policy. A removed provider is refused; a changed launch requires a fresh
session. Its host definition
sets a timeout, and request and answer sizes keep the tool bridge's cap.

### Argument checks

A namespace checks call arguments against the discovered provider
schema, rejecting unlisted fields before forwarding or approval.

<!-- docs-tree:start -->

## Docs

- [Tool Calls](tool-calls/README.md): A tool is an MCP (Model Context Protocol) server that runs outside the sandbox, and each thing it can do is a call
- [Sandbox Questions](questions/README.md): Some calls ask you first before the sandbox lets them through

<!-- docs-tree:end -->
