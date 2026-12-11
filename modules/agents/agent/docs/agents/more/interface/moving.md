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

### Phase `switch`

The default, refused while the agent runs: `files/...` and the index
again, but what `--held` (a file, or `-` for stdin) holds the same, then
the rest of the manifest, `harness/...` (the state `lnk-<name> state`
names) and `connections/<connection>/...`, links as links.

### Rest of the Manifest

`"model", "fallback"?, "connected", "telegram"?, "bot"?, "slack"?,
"slack_bot"?, "discord"?, "discord_bot"?, "signal"?, "sandbox"?,
"spec"?, "state", "connections", "bucket"`. `fallback` is its
fallback model (`lnk agent start --model.fallback_model`), its key with it, when it
has one; `sandbox` what you granted the agent (its sandbox file, a
sandbox's specification, when it has one); `spec` its own specification's text; and
`bucket` what `lnk storage export` says, or `null`.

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
`--files.read '~'`, `--network.mode host`, `--lan.hosts`, `--localhost.ports`, `--internet.tcp`,
`--tools.names`, `--browser.hosts`, `--commands.allow` of a path or `*`, and its teams'
folders.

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
of another name with its ID.

### Failed Switch

A switch refused, or cut short, removes the staging: nothing of the
agent stays.

## `lnk agent receive --have --agent-id <agent id>`

What agent `<id>`'s staging here holds, its `have`. Read by `lnk agent
move`, before the copy.

### Staging

A new staging starts from the files the agent left on this machine,
when it left in the last 30 days and they're kept (hard links, or
copies across file systems). Staging no switch came for in 7 days is
removed.

## `lnk agent pause`

Hidden. Whatever carries the agent's connections stops reading them
(`~/.lnk/safe/agents/<agent>/paused`, which it says it saw with
`paused.quiet` beside it), and its way in takes nothing; a turn running
(a live lease in the conversation's store) finishes, for 60 s at most;
then the agent stops. Nothing for an agent that isn't running. Read by
`lnk agent move`, before the switch.

## `lnk agent resume`

Hidden. The pause is over, and the agent starts again; a start ends a
pause too. Read by `lnk agent move`, after a switch that failed.

## `lnk agent deliver`

Hidden. Reads JSON lines on stdin, each a message a cloud that hosts
agents held while the agent was paused there (`link_agent_place::Held`,
`{"connection", "chat", "from", "text"}`), and gives each to the agent as
its connection's bridge would. Read by `lnk agent move`, after
`agent-left`.

### How Each Is Given

Each is asked of its harness as a message of its owner's in that chat,
the answer sent there (`lnk-<connection> send`). Only for a connection
Link carries for it, from a sender in the connection's `allowed_users`;
any other isn't given, and the command fails, saying which.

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

## `lnk agent left (--on <machine> | --cloud <cloud>) [--machine-id <id>]`

On the machine an agent left, once it answers on `<machine>` (with
`--cloud`, the cloud account of that name, which hosts it): deletes
its settings, harnesses, service and any staging of it, keeps its files
30 days (or `~/.lnk/safe/agents/policy.toml`'s `keep_moved`), writes its note. Read by
`lnk agent move`. Run for an agent this machine knows only by its note, it
never runs on the machine the note names, where it would delete the agent.
It finishes a move of the agent from here that was cut once its copy here
had gone, as `lnk agent start` does, and says where the agent runs.

<!-- docs-tree:start -->
<!-- docs-tree:end -->
