# Decisions

Why `lnk-openclaw` runs OpenClaw the way it does. Link's own decisions
about harnesses are on its [Agents
Decisions](../../../../../../../../modules/agents/agent/docs/agents/more/decisions.md)
page.

## Why carry its state over the Agent State Protocol?

OpenClaw keeps native sessions behind its gateway. Its adapter reads
the native transcript store, and the shared hub retains complete
portable history. The gateway cannot reconstruct foreign native
sessions, so imported history remains in the archive and supplies bounded
context on the next turn. The import names this limit and preserves
existing native bindings for a return.

## Where is OpenClaw's workspace?

In its home (`~/.lnk/data/agents/main/harnesses/openclaw/.openclaw/workspace`),
with its personality and memory, and `~/Link/Agents/main/home` as the
shared folder. Hermes works in `home`.

## How does OpenClaw use a local model?

Only through Ollama, registered with its address and Ollama's own API,
and a context window of 32,768 tokens on both sides: OpenClaw's budget
and Ollama's `num_ctx`. Ollama's default window, a few thousand tokens,
is smaller than OpenClaw's own instructions.

### A Hosted Model's API

A hosted model is reached over its provider's own API, at Link's proxy: Anthropic's Messages API for an
Anthropic model, and OpenAI's Responses API for an OpenAI model, as
OpenClaw speaks to OpenAI by itself. An OpenAI reasoning model such as
`openai/gpt-6.2-sol` refuses function tools with a reasoning effort over
chat completions, so an agent with tools on it needs the Responses API.
An OpenRouter model is reached over chat completions.

### An OpenRouter Model's Facts

OpenClaw ships what it knows of Anthropic's and OpenAI's models. For
OpenRouter's it reads a listing its sandbox can't reach, and a model it
doesn't know reads text only and never thinks. So Link tells it of the
agent's OpenRouter model: whether it takes pictures, whether it thinks and
how large its window is. OpenClaw then thinks at its own default effort.

## How do your connections reach OpenClaw?

Over the [Agent Client Protocol (ACP)](https://agentclientprotocol.com),
as they reach every harness: Link's bridge, then the [harness hub](../../../../../../../../modules/agents/harnesses/portability/hub/docs/agents/harnesses/more/protocol/hub.md)
in [adapter endpoint](more/runtime.md), then `openclaw acp` over stdio, which forwards
each prompt to its gateway. OpenClaw runs none of its channels, so one
bot's credential has one reader, a switch or a move never has two
harnesses polling it, and its Slack and Discord, whose sockets couldn't
use Link's proxy, no longer ask for the network as it is.

### Why set Node's warning option before ACP starts?

The pinned OpenClaw starts another Node process to add
`--disable-warning=ExperimentalWarning` for ACP. Its parent stays resident
while the real ACP client runs detached. The adapter supplies that same
option in `NODE_OPTIONS` at the initial launch, preserving the caller's
other options and CA configuration. Native runtime and TLS startup checks
still run. Hub also owns the ordinary ACP process group so wrapper
descendants in that group stop before launcher resources are released.

### How a chat is kept

Each chat is an ACP session of `openclaw acp`, a gateway session behind
it, which the hub keeps by the chat's thread and takes up again after a
restart. `openclaw acp` stays up with the gateway, unless the agent [rests
it](README.md#free-memory-while-idle). The hub's key is Link's key for the start, the gateway's token
too, which only the bridge holds; the gateway's own chat completions
stay off.

### OpenClaw's Own Commands

`openclaw acp` puts its folder's name before each message, which makes a
command such as `/status` plain text for the model. Link starts it with
`--no-prefix-cwd`, so OpenClaw answers its own commands.

### A Turn That Was Cut Off

OpenClaw goes on by itself with a turn that a restart cut off, and may then
make a call again that had already run. Each start of its gateway has its own
`OPENCLAW_GATEWAY_RESTART_RESUME_SCOPE`, which is OpenClaw's setting for
ending that. A turn that was cut off stays in the conversation and is never
run again by itself. A message OpenClaw had queued ends with it, and the hub
tells its sender.

### A Message While It Works on a Goal

OpenClaw works on a `/goal` in turns it starts by itself. By default a
message you send meanwhile joins that turn, and OpenClaw's ACP side then
ends the message with no answer. Link sets `messages.queue.mode` to
`followup`, so your message waits for that turn to end and gets a turn and
an answer of its own.

### Restarts Are Link's

OpenClaw can restart its own gateway, on `/restart` or when its settings
change, and that restart would keep the scope of the one before. Link turns
both off (`commands.restart: false`, `gateway.reload.mode: off`), so each
start is Link's and has a new scope. A change to OpenClaw's settings applies
when the agent next starts.

### One chat at a time

A tool call must say which chat it's from, and `openclaw acp` refuses a
session that brings tools of its own. So OpenClaw has one set of tools at
[the hub](../../../../../../../../modules/agents/harnesses/portability/hub/docs/agents/harnesses/more/protocol/hub/tools.md#one-address-for-the-agent),
which answers one chat at a time and gives a call that chat's name. Once
anyone but you talks to the agent, a call gets the name only when OpenClaw
says on that chat's session that it makes it.

## Who runs its scheduled jobs?

Link's scheduler, as for every harness whose contract says `from`: a
schedule's message reaches OpenClaw over ACP, said as the schedule's,
and its answer goes where the schedule says. OpenClaw's own cron is off
(`cron.enabled: false`), as its channels are, so no job fires twice.
Its cron tool is denied too (`tools.deny` gains `cron`, beside any tools
the agent already denies), so the agent never sets one on a cron
that never fires. You make schedules with
[`lnk agent cron create`](../../../../../../../../modules/agents/tools/scheduler-tool/docs/agents/tools/scheduler/cron/README.md#schedule-a-prompt),
and the agent makes its own with Link's scheduler.

### What Happens to a Background Command?

OpenClaw can wake itself with a turn of its own when a background command
ends. That turn answers no message, so its answer would reach no chat, and
Link turns it off (`tools.exec.notifyOnExit: false`). OpenClaw then tells
the agent to collect the result with its `process` tool.

## What does it need beyond Link's defaults, and when?

Its own programs and the commands your agent asks for, whatever its
model, which you allow once. No harness can ask to run with no sandbox,
OpenClaw included. OpenAI on a Mac needs nothing more: Link's `ps`
stand-in answers Codex's runtime in the sandbox.

### Which Memory It Searches

Its own and Link's. Link's covers the agent's files and every harness's
conversations. OpenClaw keeps its daily notes in its own workspace, which
only its own search reads until a switch away exports them, so Link leaves
that search as you set it.

#### What Link Sets

`memory.search.extraPaths` names the agent's `memory/` folder beside any
paths of yours, so OpenClaw's search finds the notes other harnesses wrote
too. Link also runs `openclaw memory index` as it sets OpenClaw up, for at
most 30 s. A search with no index has the agent tell you to run an
`openclaw` command, which Link doesn't give you.

#### Why It Searches by Words

OpenClaw sends notes to OpenAI for search by meaning when its settings name
no provider and it finds a key. Link sets `memory.search.provider` to
`none`, so your notes go to nobody and cost nothing. Name a provider there
yourself and Link leaves it. Link's memory searches by meaning on your own
computer.

## Why is its browser off without the sandbox, or with `--network.mode host`?

Because there its managed browser's debugging port asks for no
credential on the machine's loopback, where every user and program
reaches it, and so drives the browser as you. Its other browser ports
ask for a token, or don't open in the sandbox.

### Off by default

OpenClaw runs well without its browser, so the safe answer is the
default: `needs` names it as a risk it runs without, `browser`, and only
your yes in a terminal, or `lnk agent harness-permission add browser --harness
openclaw`, turns it on.

### Where it stays on

In the sandbox on a Mac it stays on, since OpenClaw finds no Chrome to
start there; on Linux it stays on behind its proxy, where the port stays
in the sandbox's network.

### How the adapter knows

Link tells the adapter whether it runs behind its proxy (`proxied` in
its settings), so `--network.mode host` is asked about as no sandbox is,
and it takes a Link that doesn't say as no proxy.

## How does OpenClaw get a secret in its settings?

By variable: a value in its settings that holds a secret names a variable
of its `.env` (`${LNK_OPENCLAW_GATEWAY_TOKEN}`,
`${LNK_OPENCLAW_MODEL_URL}`), which OpenClaw reads as it loads its
settings, so `openclaw config set` never has one on its command line,
where every user of the machine sees it.

### The model's address

The model's address is one, since a model on this machine is reached
through its proxy with the proxy's secret in its path. OpenClaw refuses
settings naming a variable that isn't set, so the model's address stays
in `.env` until no provider's entry names it.

### Its tools' addresses

Its tools' addresses, which hold the secret too, are written into its
settings file itself (600), by this adapter rather than `openclaw config
set`.

## Which of OpenClaw's bugs does it work around?

A bug in the OpenClaw release the adapter pins is worked around in the
adapter's `src/workarounds/`, apart from the code meant to stay, each
naming the bug and its report to OpenClaw. A workaround goes once the
pin moves to a release that fixes its bug.

### Its sessions' ids over ACP

The pinned OpenClaw's `openclaw acp` confuses a session's ACP id with its
gateway key, `acp-bridge:<id>`. A `session/resume` after a restart binds
the session to a new, empty one, and `session/list` names each session
by its key. Between the hub and `openclaw acp`, the adapter takes
`resume` out of what it offers, so the hub takes a session up with
`session/load`, which finds it, and gives a list's sessions their ids.
So a chat goes on after OpenClaw restarts, and a switch away carries
each chat as the thread it was.

### Codex's `ps` on a Mac

Codex's runtime comes with OpenClaw's Codex plugin (`openclaw/codex`),
which runs Codex's app-server for an OpenAI model. The app-server reads
a process's state and start time by running `ps -p <pid> -o stat= -o
lstart=`. The Mac's `ps` is setuid, and macOS never runs a setuid
program in a sandbox. Without the plugin, OpenClaw runs OpenAI's models
through its own embedded runtime, which never runs `ps`.

#### Link's Stand-In for `ps`

On a Mac the adapter installs a stand-in, `lnk-openclaw` run by the name
`ps`, which answers that one question from the system's process table
in the Mac's own format and refuses any other. It goes first on the
PATH of OpenClaw's programs with OpenAI on a Mac, wherever the system's
`ps` can't run.

### Its Boot Identity on a Mac

The pinned OpenClaw tells which boot a state lock's holder is from by
running `/usr/sbin/sysctl -n kern.bootsessionuuid`, macOS's boot
session ID, with Node's `spawnSync`. It runs that program by its
absolute path, so no program earlier on `PATH` can answer, and no
variable overrides it. Link's sandbox on a Mac withholds that value,
which tells which boot this is, so the call fails. OpenClaw then names
the holder an "unknown host": `openclaw doctor --fix` stops, and its
settings can't be written. On Linux it reads `/proc`'s boot ID, which
the sandbox allows.

#### Link's Answer to Its Boot Question

On a Mac the adapter installs a Node preload among its programs and adds
it to `NODE_OPTIONS`, after what's there, for each OpenClaw process it
starts: its gateway, `openclaw acp` and the commands `configure` runs.
The preload answers exactly that program with exactly those arguments,
as `spawnSync` would, and passes every other call through. It lives only
in the OpenClaw adapter.

#### Processes Started Without It

OpenClaw starts its service relay with every preload taken from
`NODE_OPTIONS`, and the workers that read its state with neither those
nor `LNK_OPENCLAW_BOOT_IDENTITY`. They ask the same question, so the
preload hands both on wherever OpenClaw starts its own Node without
them. No other program's variables change.

#### A Derived Value, Not macOS's Own

The preload's answer, `LNK_OPENCLAW_BOOT_IDENTITY`, isn't macOS's boot
session ID. The adapter derives it from `kern.boottime`, the time this
boot started, which the sandbox lets a program read, so OpenClaw learns
no more than the sandbox already tells it. It's the same for every
process all boot long and new at the next boot, which is all OpenClaw's
lock needs.

#### When the Answer Doesn't Reach It

Where OpenClaw still names an unknown host on a Mac, `configure` or the
gateway's start stops with an error that names this workaround as the
cause, a fault of the adapter's own. The preload goes once OpenClaw
reads its boot identity in a way the sandbox allows or lets a variable
name it.

### Its Spawn Broker's Socket on a Mac

The pinned OpenClaw starts every program through a spawn broker, which
listens on a Unix socket in a folder of its own, `oc-br-<random>`, in
the temporary folder `TMPDIR` names. macOS limits how long a socket's
path may be. Where the path would pass 103 bytes, OpenClaw makes the
folder in `/tmp` itself, and no variable names another. A harness's own
temporary folder in Link is always too deep to fit. Link's sandbox on a
Mac lets OpenClaw write in `/tmp` only under names that start with
`openclaw`, so the broker never started, and no chat was answered.

#### A Short Temporary Folder

On a Mac the adapter gives each OpenClaw process a short `TMPDIR`,
`/tmp/openclaw-<uid>-<digest>`, where the digest is of its home, so two
agents share none. Only its user can read the folder, and the adapter
removes it once the gateway stops. The sandbox stays as it is. On Linux
the sandbox has a `/tmp` of its own, so nothing changes there.

## Why refresh tool routes separately?

The agent's proxy can give its tools and memory a new address at any start, so the OpenClaw adapter writes those addresses each time it configures. A change of address alone doesn't run OpenClaw's slower setup commands again.
