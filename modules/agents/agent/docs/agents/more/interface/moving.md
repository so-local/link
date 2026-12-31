# Moving an Agent

Moving an agent between machines uses `lnk agent move` and `restore`, and most of the commands below are hidden from `--help`. The [Agent Contract](../../../../contract/docs/agents/more/interface/contract/README.md) owns the transfer types and hosting requests. The agent moves in the
[Move Stream](../../../../contract/docs/agents/more/interface/contract/move-stream.md), and an
account that hosts agents answers the commands of
[Accounts That Host Agents](../../../../contract/place/docs/agents/more/interface/contract/hosting.md).

## How a Move Names the Agent

Each command a move runs about the agent, on this computer or through
[`lnk box run`](../../../../../../compute/box/docs/services/boxes/ssh.md#run-lnk-on-a-box) on a box, names it `<agent>@here`: the agent on the
machine the command runs on. A machine that has only a note of where
the agent went refuses the command rather than run it where the note
points, so taking back a cut move never stops or deletes the agent the
move keeps.

## `lnk agent state-send`

`lnk agent state-send [--phase <phase>] [--move <id>] [--held <file>]
[--seal-to <key>]` writes the move's stream of its phase, `copy` or
`switch`, on stdout, and `--held -` reads stdin. Read by `lnk agent move`.

### Phase `copy`

The agent may run: the manifest with the agent and its harness alone,
then `files/...` and `memory/<engine>/index.sqlite` (memory's index, as
SQLite's online backup of it, never the live file), after the parts
beside it (`memory/<engine>/index.sqlite.<part>`, a file or a folder's
files, such as Link Memory's words and vectors). A receiver puts them in
place of every part the index there had.

### What `files/` Holds

The agent's folder as it sees it: Home's files, and beside them its
`instructions/`, `skills/` and `chats/`, from its own folder,
`agent/`. A receiver puts those three in its own folder, the rest
in Home.

### Chats Kept Several Ways

A chat stays where it was first kept when `[storage] conversations`
changes, so `files/chats/` holds every chat from wherever each is kept: a
log, a compact one, or a store driver. Each arrives the way the receiver's
settings say a new one is kept. Two places holding a chat of one name
both send theirs, the second under its folder's name and a number. A
chat kept with a driver this machine doesn't keep chats with refuses the
move, which names `lnk agent chat export` to bring it back first.

#### Chats in a Place Left Behind

A bucket's chats leave nothing in the agent's folders, so a move and an
archive also read every place this machine recorded that the agent's chats
were kept at. An archive goes on without a place that doesn't answer and
says so. That record stays on this machine, and the receiver records the
place it keeps them at.

### Your Chats' Records

A chat you began goes with its record, `chat.json`: its title, its opening
words, and when it was made and last said to. One nothing was said in yet
goes too. Where a record is missing, or says only a title, the chat's
messages say the rest, so every chat is listed and opened after a move.

### Phase `switch`

The default, refused while the agent runs: `files/...` and the index
again, but what `--held` (a file, or `-` for stdin) holds the same, then
the rest of the manifest, `harness/...` (the state `lnk-<name> state`
names) and `connections/<connection>/...`, links as links.

### Rest of the Manifest

`"model", "fallback"?, "connected", "telegram"?, "bot"?, "slack"?,
"slack_bot"?, "discord"?, "discord_bot"?, "signal"?, "sandbox"?,
"spec"?, "stops"?, "state", "connections", "bucket"`.

#### What the Fields Hold

`fallback` is its fallback model (`lnk agent start
--model.fallback_model`), its key with it, when it has one; `sandbox`
what you granted the agent (its sandbox file, a sandbox's specification,
when it has one); `spec` its own specification's text; and `bucket` what
`lnk storage export` says, or `null`.

#### `stops`

`stops` is what its owner stopped, paused, archived or deleted. The other
machine puts it in place before anything else of the agent.

### `connected`

`connected` is the agent's connections as its settings keep them
(`{"<connection>": {"settings", "bot", "about"}}`), and the per-connection
fields the same for Link's own connections. A manifest without
`connected` is read from them.

### `--seal-to`

A switch requires `--seal-to`, the key `receive` printed: the complete
tar payload is a `link_secretive::stream` envelope with HPKE context
`{"owner":"move","kind":"stream","version":1}`, 64 KiB AEAD records and
an authenticated final record.

## `lnk agent receive`

`lnk agent receive [--no-start] [--phase <phase>]`, its phase `copy` or
`switch`, reads one JSON line, then `send`'s stream on stdin, into the agent's staging,
`~/.lnk/safe/agents/transfers/receiving/<agent id>` (0700). Read by `lnk agent move`.

### Seal for the Switch

A switch first prints on stdout one line, `lnk-seal-to <key>`, a key
made for it alone, whose private half it drops once it has opened what's
sealed to it.

### First JSON Line

`{"sealed"?, "upstream"?, "sandbox"?, "grants"?, "yes"?}`. `sealed` is
its `{"key"?, "bucket_credentials"?}` sealed to that key as `{"owner": "move",
"kind": "header", "version": 1}`: a model provider credential, and, for a box, `lnk
storage keys`' credentials. `upstream` is where its traffic goes there, and
`yes` says what its harness asks for beyond the defaults is allowed.

### `sandbox` and `grants`

When the agent leaves the machine running the move, what it may do
there: `sandbox` the agent's sandbox file as that machine has it, kept
whole, and `grants` its harness's file (`~/.lnk/safe/agents/harness-grants/<harness>.toml`),
added to the harness's here. Both are a sandbox's specification, and an older
manifest's, with `permissions`, is read through the same table as an
older sandbox file.

### Without `sandbox`

The agent keeps its file here, else takes the stream's without what a
stream never grants, each left out and said as `lnk agent permission add` flags:
`--files.read`, `--files.write`, `--files.write_dot_files` and `--files.keep` of a folder of yours (from `~`, or by its absolute path), `--network.mode host`, `--lan.hosts`, `--localhost.ports`, `--internet.tcp`,
`--tools.names`, `--browser.hosts`, `--commands.allow` of a path or `*`, and its teams'
folders.

### Settings Without `sandbox`

The agent's `spec` and `connected` are held to what this machine kept
when the agent left, in [`<id>.known`](../../state/moves.md#lnksafeagentstransfersmovedidknown-600). Link MCP,
`[access] message`, `[approvals]`, any tool's `strangers`, `program`, and `recurring = "allow"`, and each connection's settings but its secrets
stay as they were, and a connection the agent left without is left out.
Every other change is taken and said by its key. An agent with a note
here and no such file is held to nothing known, so each of those is left
out. One this machine never had is too, but each connection comes, said
with who it lets message the agent.

#### Jobs Without `sandbox`

A staged job that's new or changed since the agent left is said, and one
whose answer goes to a chat the agent wasn't in then answers `cli`. A job
of the specification's schedule is made again from that schedule.

### Workspace

The agent works in the folder its specification's `[run] files` names
when `sandbox` came, since the machine running the move then wrote the
stream. Without `sandbox`, it's taken only where it's the agent's Home, a
folder in it with no link on the way and no name your own tools run from
(`.git`, a hook manager's), or the folder this machine has for the agent,
in its settings or in the note kept when it left. Any other folder is
left out and said, and the agent works in the one this machine has, else
in its Home.

### Copy and Switch

A copy prints what staging holds then, its `have`. A switch takes out
what it says was removed and puts the agent in place here, as the agent
the stream names: its fallback the one that came (but a model on the
machine it came from that this one can't reach, left out and said), its
index in its memory engine's folder and its buckets with it (`lnk storage
adopt`).

### Starting the Agent

A switch starts the agent; `move` always passes `--no-start`, then asks
`lnk agent needs` and starts it with `lnk agent start`.

### What Receive Refuses

A switch without the complete encrypted stream envelope, sealed to
another key, tampered with, truncated or missing its authenticated
final record is refused before successful application. It refuses
a stream whose first entry isn't `lnk-move.json`, a switch of another
move than its copy, an agent here of that name with another ID, and one
of another name with its ID. A files folder in the agent's Home here with a
link on the way is refused, whichever machine named it. A workspace no agent may have, such as
`~/.ssh`, is refused before anything of the switch is written.

### Failed Switch

A switch refused, or cut short, removes what it brought and keeps the
files copied before it, `files/` and `memory/`, so the next try's `have`
names them. The agent's settings, secrets, connections, harness state,
schedule, instructions, skills, notes and conversations never stay.

## `lnk agent receive --have --agent-id <agent id>`

What agent `<id>`'s staging here holds, its `have`. Read by `lnk agent
move`, before the copy.

### Staging

A new staging starts from the files the agent left on this machine,
when it left in the last 30 days and they're kept (hard links, or
copies across file systems). Staging no switch came for in 7 days is
removed.

### `lnk agent receive --over <move id> --agent-id <agent id>`

Move `<move id>` of agent `<id>` is over: nothing it still brings is put
in place here. An arrival under way ends first. `lnk agent move` and
`start` run it before they believe that nothing of the agent came.

## `lnk agent pause`

Hidden. Whatever carries the agent's connections stops reading them
(`~/.lnk/safe/agents/<agent>/paused`, which it says it saw with
`paused.quiet` beside it), and its way in takes nothing; a turn running
(a live lease in the conversation's store) finishes, for 60 s at most;
then the agent stops. A store's driver still at work on a call finishes
it, for 35 s at most, also when the agent was stopped already, or the
pause fails. Read by `lnk agent move`, before the switch.

### What a Move Stops

An agent whose service waits to start again after a crash, or that
sleeps, is marked and stopped too, so neither starts beside the copy that
moved. The pause is taken under the agent's lock, after a start or a wake
under way has ended.

## `lnk agent resume`

Hidden. The pause is over, and the agent starts again; a start ends a
pause too. Read by `lnk agent move`, after a switch that failed.

## `lnk agent deliver`

Hidden. Reads JSON lines on stdin, each a message a cloud that hosts
agents held while the agent was paused there (`link_agent_place::Held`,
`{"id", "connection", "chat", "from", "text"}`), and gives each to the agent as
its connection's bridge would. Read by `lnk agent move`, after
`agent-left`.

### How Each Is Given

Each is asked of its harness as a message of its owner's in that chat,
the answer sent there (`lnk-<connection> send`). Only for a connection
Link carries for it, from a sender in the connection's `allowed_users`;
any other isn't given, and the command fails, saying which.

### Paused Chats

A message for a chat that's paused, archived or whose stops were lost
stays in `held.jsonl`, whoever sent it. Its chat is told so once, however
many wait there, and the agent's bridge gives them once the chat goes on.
An owner's command, such as `/work resume`, isn't held, nor is their
reply to a question's code.

### Order in a Chat

Messages held for one chat are given in the order they came. While one
waits or can't be given, so do the later ones, and no other chat waits
for them. What's sent there since goes after them. It waits as long as
one of them is at work or waits for its turn after four other chats',
its sender told so once after a minute, and a minute at most for any
other. It doesn't wait for one its chat holds back. A message whose chat was stopped or deleted while it waited is
over, and its chat is told so.

### Each Is Given Once

A message whose `id` the agent keeps already, or was given since it
arrived, is passed over: a move cut off after it handed them over hands
them over again. An answer that can't be sent yet waits by itself, until
it was tried in a week of hours. One its chat refuses for good is let go
of. The owner is told of each let go.

### Bridge That Ends Midway

A message is marked as begun before its harness gets it. The next bridge
never asks one again: it tells the chat that some of it may be done, or
sends the answer where the harness kept it.

## `lnk agent needs`

Hidden. `{"harness", "needs": [[need, why]], "running": [agent]}`: for
the agent `--agent` names, what its harness needs beyond Link's
defaults (`lnk-<harness> needs`) and hasn't been answered on this
machine, each a specification's flags (`--network.mode host`) or a risk's name,
and the agents here running that harness.

### `--add <need>`

Repeated: grants those to the harness first, each one it asks for now,
as answered; one it doesn't ask for refuses them all. Read by `lnk agent
move` where the agent came, before it starts there: asked in the move's
terminal, granted with `--add`.

## `lnk agent left (--on <machine> | --cloud <cloud>) --move <id> --agent-id <id> [--machine-id <id>]`

On the machine an agent left, once it answers on `<machine>` (with
`--cloud`, the cloud account of that name, which hosts it): writes its
note, then deletes its settings, harnesses, service and any staging of it,
and keeps its files 30 days (or `~/.lnk/safe/agents/policy.toml`'s
`keep_moved`). Read by `lnk agent move`.

### What Leaving Refuses

It's refused without the move's ID and the agent's, and when
`--machine-id`, the machine the agent answers on, is this one. From its
first step on, `lnk agent show --json` here says `partial`, so no move
counts this copy as whole. A half finished restore says it too, and so
does an agent that's still being put in place.

### Leaving Twice

Run for an agent this machine knows only by its note, it
never runs on the machine the note names, where it would delete the agent.
It finishes a move of the agent from here that was cut once its copy here
had gone, as `lnk agent start` does, and says where the agent runs.

<!-- docs-tree:start -->
<!-- docs-tree:end -->

## What a Switch Carries

Two parts of the manifest have rules of their own.

### Agent Pictures

A switch carries an optional `picture`: its SVG or PNG media type and exact bytes as standard base64, limited to one MiB. A receiver validates the bound before applying it as `agent/picture.svg` or `agent/picture.png`, removing the previous format. An absent picture removes the previous portrait. Local reads refuse links and multiple portrait files. Copy streams omit the picture; the final switch supplies it.

### Schedules That Are Over

A switch carries `activations`, what the scheduler keeps of each of the
specification's schedules it took up: the `definition` and whether it's
`ready`. A receiver puts them in place of its own before the agent
starts. One whose job is gone fired or was cancelled, and is never made
again. Copy streams omit them.

### Answers That Wait to Be Sent

A switch carries `connections/.owed/`, the agent's
`~/.lnk/safe/agents/<agent>/owed` without its locks: `pending/<id>.json`,
each answer that waits to be sent, and `<conversation>.json`, where a
conversation's answer goes. The receiver reads each as what it is before
it keeps it, and refuses the switch where one isn't. An answer to
another of the agent's conversations comes into it as a member's at
most, since another machine says whose it was.

#### At a Cloud That Hosts Agents

A cloud that hosts agents keeps `connections/.owed/` whole for the move
home, and sends and gives nothing in it. A move there says how many
wait.

### Held Messages Not Given Yet

A switch carries `connections/.owed/held.jsonl`: the messages a cloud
held for the agent that it wasn't given yet, a line each, as
`~/.lnk/safe/agents/<agent>/held.jsonl` keeps them. The receiver checks
each, refuses the switch where one isn't a message, and keeps them for
the generation this move makes. One that comes from a machine this one
doesn't vouch for is given as a chat member's at most, since only that
machine says whose it was. A line the sender can't read isn't
carried: it stays there, with the files put aside, and the move says
where.
