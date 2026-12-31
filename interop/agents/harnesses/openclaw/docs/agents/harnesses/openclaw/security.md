# Security

What `lnk-openclaw` installs and runs, beyond [what Link's sandbox
guarantees every harness](../../../../../../../../modules/agents/agent/docs/agents/more/security.md).

## Installing it

What the adapter runs to install OpenClaw, and what checks it.

### Its installer, pinned

It runs OpenClaw's official installer, what `openclaw.ai/install-cli.sh`
serves, pinned: the script comes from OpenClaw's repository at a
release's commit, and runs only if its SHA-256 is the one in this
adapter's source.

### From npm

It installs that release with `--version`, from npm, which checks the
package against the registry's hash. OpenClaw's npm dependencies are
resolved at install time, since the package comes with no lockfile: they
aren't pinned.

### Installation and Runtime Files

The installer runs over HTTPS in its installation sandbox, writing the
permitted program payload and harness home. Programs live under
`~/.lnk/exec/harnesses/openclaw` and are read-only to the running
harness. Mutable configuration and native state stay in its private home.

### Its own Node

It brings its own Node, checked against Node's published checksums,
with no Homebrew, no onboarding and no service of its own.

### Its updates

A new OpenClaw release comes with a release of this adapter, never
fetched on its own, since the adapter pins its version.

## Running it

What it may do while it runs, and where its secrets are.

### It asks for its programs and toolchains

OpenClaw asks, and runs them only once you allow it, for its install
folder and the shell, git, Node, and Python toolchains, which name the
native programs it invokes. On Linux it also asks for `prlimit`, which it
starts every command through so that none leaves a core dump. Its installed Node and program payload are
read-only at runtime, and a program none of those names stays refused.

### Its file helper on its own fallbacks

`@openclaw/fs-safe`, `FS_SAFE_NATIVE_MODE=off`, in its gateway and in
each `openclaw` command Link runs: natively it opens files with
`openat2`, which Link's sandbox refuses on Linux, as it can't check
that call's mode, and it then fails rather than falling back.

### What keeps it to its home

The sandbox stays what keeps OpenClaw to its home; the file helper's
own guard against paths that leave a folder is its fallbacks', which it
calls best-effort.

### OpenAI on a Mac Runs in the Sandbox

OpenClaw runs an OpenAI model through its own embedded runtime, which
never runs `ps`. Codex's runtime comes with OpenClaw's Codex plugin
(`openclaw/codex`), and Codex's runtime runs the Mac's `ps`. That `ps`
is setuid, and macOS never runs a setuid program in a sandbox. Link's
stand-in for `ps` answers the one question Codex's runtime asks, so
OpenAI on a Mac runs in the sandbox with the plugin or without it.

### Its Boot Question on a Mac

OpenClaw asks macOS for its boot session ID by running
`/usr/sbin/sysctl -n kern.bootsessionuuid`, which the sandbox withholds
because it tells which boot this is. On a Mac the adapter's Node preload,
loaded into OpenClaw's processes through `NODE_OPTIONS`, answers only
that call, with a value the adapter derives from `kern.boottime`, which
the sandbox already lets every program read, and passes every other call
to Node unchanged. The sandbox stays as it is for every harness, and
[Its Boot Identity on a Mac](decisions.md#its-boot-identity-on-a-mac)
says why the adapter answers it this way.

### Its Temporary Folder on a Mac

OpenClaw's spawn broker needs a socket path shorter than its home's
temporary folder allows. On a Mac the adapter gives OpenClaw
`/tmp/openclaw-<uid>-<digest>` instead, which only its user can read and
the sandbox already allows, and removes it when the gateway stops or
OpenClaw is uninstalled. Your other agents that run OpenClaw can read
and write it too, as macOS's sandbox gives them
[every `/tmp` name of its harness's](../../../../../../../../modules/agents/agent/docs/agents/more/security.md).
[Its Spawn Broker's Socket on a Mac](decisions.md#its-spawn-brokers-socket-on-a-mac)
says why.

### Its state at a switch

[`lnk agent harness set`](../../../../../../../../modules/agents/agent/docs/agents/harnesses/use/README.md#switch-in-one-command)
asks OpenClaw's hub for supported state over the Agent State Protocol
(ASP). Its adapter exposes native transcripts, instructions, skills,
and memory notes. Historical conversation and tool records grant no
Link authority and never execute by being imported. Imported instructions
and skills influence the agent within its existing grants.

## Its gateway and browser

What its gateway takes and holds, and when its browser's ports open.

### Its local gateway

OpenClaw's local gateway, on 127.0.0.1, takes Link's key for each start
as its token, kept in `~/.openclaw/.env` in its home (600), which its
settings name (`${LNK_OPENCLAW_GATEWAY_TOKEN}`). [`lnk secret list`](../../../../../../../../modules/security/secret/contract/docs/config/secrets/more/contract.md#listed-for-lnk-secret-list) lists
the gateway's token in each agent's home. That home is a folder the agent
can read, so the agent can read the gateway's token there.

### Its keys and addresses

The model's key and the model's address (`${LNK_OPENCLAW_MODEL_URL}`,
which holds its proxy's secret for a model on this machine) go in that
`.env` too, and its tools' addresses into its settings file itself (600):
none on the command line of `openclaw config set`.

### No key of its own for a hosted model

Behind its proxy, a hosted model's key is Link's to add. At each start,
an API key or token OpenClaw saved for that model's provider is logged
out of its agents' stores, and once its doctor has taken an older
install's `auth-profiles.json` in, that file and the backups beside it
go. A sign-in (OAuth) stays: it can't be given another way, and under
the data rule `zero_retention` a start [warns of its provider](../../../../../../../../modules/agents/model/docs/agents/models/recommendations/README.md#requests-the-rule-does-not-reach).

#### A migrated copy keeps no key Link took

OpenClaw keeps the key its own onboarding is given in an auth profile
store, one JSON value holding its profiles by name, and
[`lnk agent migrate`](../../../../../../../../modules/agents/agent/docs/agents/README.md#migrate-your-agent) makes each API key or token there Link's, then takes it out of the copy before OpenClaw ever starts there:

- **Where the stores are.** The shared store is in its state database
  (`state/openclaw.sqlite`, the `authProfiles.store` row of
  `config_machine_state`), an agent's own store in that agent's database
  (`agents/<agent>/agent/openclaw-agent.sqlite`, table
  `auth_profile_store`), and an older install's in `auth-profiles.json`.
- **Migrate names each key.** The adapter's `secrets` reads every store,
  and the plan names each key by its provider's variable, such as
  `ANTHROPIC_API_KEY`, each value once. A database is read from a
  private copy of its files with its write-ahead log, so a key the
  running gateway left only in the log is read, and the original's files
  stay as they were.
- **Clean takes each key out of the stores.** The adapter's `clean`
  takes each key Link moved into its secrets out of every store in the
  copy's SQLite databases, backups among them: a profile holding one
  goes. A profile holding another key, or a sign-in, stays.
- **The secret store and settings too.** `secrets` also reads the
  secret store's entries, the channel tokens and model providers' keys
  in `openclaw.json` and the secrets file or token file they refer to,
  its `env` keys, headers and any other field named as a secret. A setting left referring to an emptied entry is
  taken out, but a channel's.
- **Migrate takes it out of every other file.** Its service's
  `gateway.systemd.env` and its logs lose the key too, as
  [No File of the Copy Keeps a Key Local Link Took](../../../../../../../../modules/agents/agent/docs/agents/migrate/how-it-works.md#no-file-of-the-copy-keeps-a-key-local-link-took)
  says.
- **No freed page keeps it.** Each database is then rebuilt with its log
  folded in, so a backup OpenClaw's own startup makes copies only what's
  left.

### No Telemetry

On its own OpenClaw checks for updates every day at
`telemetry.openclaw.ai`, sending its version, operating system, Node, and
architecture, then counts the install and reports the outcome of each
update there, and with your consent adds anonymous feature statistics.
Link turns all of it off: its settings file sets `update.checkOnStart: false`
and `telemetry.enabled: false`, and its environment sets
`OPENCLAW_NO_AUTO_UPDATE=1` and `DO_NOT_TRACK=1`. In Link's sandbox its
proxy refuses that host anyway, since the adapter doesn't grant it.

#### What OpenClaw Says of You

OpenClaw's prompt names your machine, folder, operating system, and the
owner's numbers in chat apps.

### It doesn't announce itself

Its workspace and its log are in its home. Its mDNS is off and it runs
with `OPENCLAW_DISABLE_BONJOUR=1`, so it doesn't announce itself on
your network.

### The canvas and browser control

The canvas is on the gateway's port, behind its token, and so is
browser control, which has no port of its own. Its extension relay
starts at the first browser call, on the gateway's port +10, and asks
for a token too; behind the proxy it can't take that port, so it
doesn't start.

### The managed browser's debugging port

It asks for no credential, and is on the machine's loopback while the
browser runs. On a Mac the sandbox gives OpenClaw no browser to run (it
looks for Chrome in `/Applications`, which the sandbox closes), so it
opens only when you turn the sandbox off.

### Its browser is off unless you allow it

Without the sandbox, or on Linux with `--network.mode host`. Link tells
`lnk-openclaw` whether it runs behind its proxy; where its browser's
ports would be on the machine's loopback (no sandbox anywhere; on
Linux, `--network.mode host` too), `lnk-openclaw needs` names it,
`browser`, and the start asks in a terminal.

### Its answer

No, `--yes`, or no terminal leaves it off (`browser.enabled: false` in
its settings) and OpenClaw runs without it. A yes in a terminal, or `lnk
agent harness-permission add browser --harness openclaw`, turns it on: then its
debugging port, and its extension relay's, are open to every user and
program of the machine while it runs. In the sandbox on a Mac, and
behind its proxy on Linux, it stays on.

### It holds no connection's token

Link's bridge carries Telegram, Slack, Discord and Signal over the Agent Client Protocol (ACP) to
its endpoint, the port after its gateway's, with Link's key for the
start, its gateway token too.

## Set Aside Without a Sandbox

OpenClaw has no sandbox that replaces Link's here. So the first start without
Link's [sets aside](../../../../../../../../modules/agents/agent/docs/agents/more/security.md#set-aside-at-the-switch) all of
`~/.openclaw` but its chats, the agent's own database, its skills, and its
workspace's instructions, memory, and skills. `openclaw.json` goes whole,
and Link writes its own settings again. So does the database OpenClaw's
agents share, with its approvals, its scheduled jobs, and its plugins. In
the agent's files, `.env` goes, which OpenClaw reads as it starts there.

## Its ports

Its gateway, 18789 for `main` (another agent's is in its own block),
its endpoint on the port after it, and the ports OpenClaw derives from
the gateway's: +2 to +4 (browser control on
+2, when it has a port of its own), the managed browsers' debugging
ports (+11 to +110). These, and a local model's, are the localhost
ports the sandbox lets it connect to. Link serves its endpoint on the
machine's loopback. On a Mac Link serves the gateway's port too, behind
its token, because the sandbox there lets a program listen only on the
ports it serves. No browser port is served.

## Outside its home

Unsandboxed, OpenClaw writes `~/.openclaw`, `~/openclaw`,
`~/.local/bin/openclaw`, its own service (the LaunchAgent
`ai.openclaw.gateway`, or the systemd unit `openclaw-gateway.service`),
`/tmp/openclaw`, `/tmp/openclaw-state-locks-<uid>` and, on a Mac while
it runs, `/tmp/openclaw-<uid>-<digest>`.

### Finding and removing them

[`lnk agent harness show --harness openclaw`](../../../../../../../../modules/agents/agent/docs/agents/harnesses/use/harness/README.md#inspect-the-installation) looks for these; `lnk agent
harness delete --harness openclaw` asks about them by themselves, and leaves
them with `--yes`. Its own service
would run outside the sandbox, so [`lnk agent start`](../../../../../../../../modules/agents/agent/docs/agents/README.md#start-your-agent) stops it and keeps
its file in `~/.lnk/safe/agents/stopped-services`: Link runs OpenClaw.
