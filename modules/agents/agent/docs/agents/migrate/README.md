# Migrate Your Agent

> Take Your Agent Anywhere, Keep Its History

Migration moves an agent between agent frameworks: Local Link, Hermes,
OpenClaw, and DeepSeek. Your agent keeps its files, memory, secrets, and
conversations wherever it goes, and the place it left stays whole.

```sh
lnk agent migrate
```

## Know Places and Harnesses

A place is an agent framework where an agent lives: `link`, `hermes`,
`openclaw`, or `deepseek`. `lnk agent migrate` moves an agent from one
place to another. Local Link is the one place that can also swap an
agent's harness, the program that runs its turns. `lnk agent harness set`
does that and the agent stays in Local Link. [Switch Harnesses](../../../../../../modules/agents/agent/docs/agents/harnesses/use/README.md)
explains it.

### Use Both Commands Together

The two commands work together. An agent on the Hermes harness that
migrates to `hermes` leaves Local Link and becomes a Hermes install of its
own. An OpenClaw agent that migrates to `hermes` moves through Local Link
and comes out as a Hermes agent.

## Choose Where Your Agent Goes

`--from` names the place an agent leaves, and `--to` names the place it
goes. With no `--from`, `migrate` looks for a Hermes, OpenClaw, or
DeepSeek install on this machine, and asks you to name one when it finds
several. With no `--to`, the agent comes to Local Link.

```sh
lnk agent migrate --from openclaw
lnk agent migrate --from hermes --to link
lnk agent migrate --from link --to hermes
lnk agent migrate --from openclaw --to hermes
lnk agent migrate --from hermes --to openclaw
```

`--agent` names the agent. Coming from Local Link, it names the agent
that leaves. Coming in, it names the agent Local Link makes, and the
install's own agent otherwise takes the harness's name.

## Review the Migration Plan

Before anything happens, `migrate` says what it found, every stage of
the move, and where each part goes. It names everything the destination
can't take. Then `migrate` says each step as it ends.

### Know What Each Destination Keeps

A destination takes what its native format can hold, and the plan names
the rest. Local Link keeps everything. Hermes writes supported
conversations into its own session database. OpenClaw and DeepSeek keep
the complete history beside their own sessions and send the latest of it
with your next message. OpenClaw doesn't take tool server definitions
from another harness. DeepSeek has no native memory, so the agent's
memory stays in its files.

#### Know What Stays Behind

Native schedules come into Local Link but never go out. A move out says
it leaves them with the agent under Local Link, with its bots and its
secrets other than its model's key. [Compare Harnesses](../../../../../../interop/agents/harnesses/docs/agents/harnesses/adapters/compare.md)
lists these limits per harness.

### Migrate Any Version

`migrate` brings an install in whatever release of its harness wrote it,
older or newer than the one Local Link runs. The plan says which version
wrote it, from OpenClaw's `meta.lastTouchedVersion` in `openclaw.json`
or Hermes's `_config_version` in `config.yaml`. The original install is
copied and never changed, so it keeps working on its own.
Going out, a native program that's already installed is used whatever
its release.

## Come Into Local Link

A move in copies the install's home into the agent's harness home under
Local Link and runs the same harness in Local Link's sandbox. The old
background service is stopped and kept from starting, since two would
answer one bot, and the plan names `lnk agent delete <name>`, which turns
it back on. The [Agent Protocol](../../../../../../modules/agents/harnesses/portability/contract/docs/agents/harnesses/more/agent-protocol.md)
explains how Local Link manages it after. Once the agent answers,
`lnk agent harness set link --agent <name>` switches it to Link Harness
whenever you like.

### Check Environment Variables and Secrets

The plan lists every variable of the `.env` file in a table. The table
says what Local Link makes of each variable, and where it's sent. Check
that each goes where you expect, as a variable may be used other than its
name says. Local Link knows the variables in [`variables.toml`](../../../../../../modules/agents/agent/src/migrating/variables.toml),
and takes none of them plain.

#### Follow Each Secret's Destination

A hosted model's key becomes the agent's model provider API key, kept as
`lnk agent start` keeps one, and the proxy adds it for the provider. A
key for a service Local Link knows is given to the agent sealed for the
API's one host. A bot's token goes to its channel. Any other secret is
left in the original, and the plan names the [`lnk secret add`](../../../../../security/secret/docs/config/secrets/README.md#grant-access-to-a-secret)
that gives it sealed.

#### Watch for Custom Provider Endpoints

`migrate` leaves a key in the original, and says so, when a variable
beside it sends the key elsewhere. An `OPENAI_API_KEY` with
`OPENAI_BASE_URL` naming another provider's API goes there, not to
OpenAI. Every secret is taken out of the copy's `.env`, so the harness
never holds its value.

### Migrate Multiple Agents

Every OpenClaw agent folder (`~/.openclaw/agents/<name>`, with its
`workspace-<name>`) and every Hermes profile (`~/.hermes/profiles/<name>`)
becomes a Local Link agent of the same name. The plan names each one and
asks about it, so you can leave any out. Each gets its own copy, holding
no other agent's folders, and each takes the install's model provider API
key as its own.

### Reconnect Chat Bots

A bot's token (Telegram, Discord, Slack) goes to Local Link's connection
instead. In a terminal, `migrate` ends by connecting the bot with the
token given, so you only confirm the bot is yours.

### Rewrite Paths and Sandbox Access

`migrate` rewrites every path into the harness's home, in its settings,
its sessions, and any text file of the home, to the home under Local
Link. SQLite copies a database whole, with its write-ahead log in the
copy, and `migrate` rewrites the paths through SQL, never as text.
`migrate` says what the sandbox changes. The install reached your whole
computer, and under Local Link it writes only its home and your agent's
files. [A login of the harness's own that can't move](../../../../../../modules/agents/agent/docs/agents/migrate/decisions.md), such
as Hermes's `auth.json`, keeps working.

### Carry Native Schedules

OpenClaw and Hermes schedules become entries in the agent's own
specification. The plan names each job with its timing and destination,
and names every job that cannot be carried with its reason. Cron
schedules retain their explicit time zones. Intervals retain their phase
rather than restarting the interval when you switch harnesses.
Malformed native state is refused rather than treated as an empty list,
and unsupported execution options, destinations, and timing appear as
named omissions.

#### Keep One Firing Owner

Import is one way. Local Link records each native identity before
clearing only the managed copy's cron source, then activates its own
scheduler. The original installation keeps its jobs, so keep its service
stopped while the managed agent runs. The complete native records remain
in the managed home's `.lnk/schedule-imports/` archive after handoff.

## Leave Local Link

A move out writes a native install of the agent's harness from its home
under Local Link. If the agent runs Link Harness or another harness than
the destination's, `migrate` first switches it, as `lnk agent harness set`
does. Then it rewrites every path back into the native home, leaving out Local
Link's own files, and writes the model's key in the harness's own `.env`.
It installs the native program at the version Local Link pins, unless one
is there already, and turns on the native service. The agent's Local Link
copy is stopped and kept.

### Write Only the Harness's Own Home

A move out writes the harness's own home (`~/.hermes`, `~/.openclaw`, or
`~/.deepseek`), its program, and its service file. Those are the only
places outside `~/Link` and `~/.lnk` that Local Link writes. It never
merges into or overwrites a native home. Where Hermes is already
installed, the agent becomes a new profile, `~/.hermes/profiles/<name>`,
and runs on the program already there. OpenClaw keeps its agents in one
settings file, so a move out to OpenClaw is refused while `~/.openclaw`
exists. DeepSeek keeps one agent, so a move out to DeepSeek is refused
while `~/.deepseek` exists.

### Run DeepSeek Harness Outside Local Link

DeepSeek Harness runs as `dsh`, which npm installs, and has no service.
A move out to DeepSeek is refused until `dsh` is installed, and the plan
names the `npm install` that installs it. The agent's model is a patch of
the home's own, `~/.deepseek/model.patch.yml`. Start `dsh` with
`DSH_HOME` set to `~/.deepseek/home` and with `--patch` naming that file.

### Know What Leaves the Sandbox

A native install runs outside Local Link's sandbox and reaches your whole
computer. The plan says so before you confirm. The model's key, which
Local Link's proxy added for its provider, becomes a plain value in the
native `.env`, because the native harness reads it there.

## Move Between Frameworks

A move from one native framework to another passes through Local Link.
`migrate` brings the agent in, switches its harness, and writes the new
native install, as one move with one plan. The passing agent never
starts, and Local Link deletes it once the new install is written. The
original install is kept with its service off.

## Keep One Install of Each Harness

A harness is installed once where an agent runs it. A move in installs
Local Link's pinned harness in `~/.lnk/exec`, and the original keeps its
own program only until `--clean` removes the original. A move out, and a
move through Local Link, removes Local Link's copy of a harness once no
agent here runs it, and reuses a native program that's already installed.

## Keep the Source

`migrate` copies and never moves or changes what it copies from. It
copies a home that is a link to a folder elsewhere, as a dotfiles
repository keeps one, from that folder. Coming in, it turns the
original's service off so the two never run at once. The service file is
kept in `~/.lnk/safe/agents/stopped-services`, by its path in your home
folder. Going out, the Local Link agent stays in `lnk agent list`,
stopped, marked with the place it went.

### Remove the Source

`--clean` is the only part of migration that deletes anything. Once the
agent answers in its new place, `--clean` deletes the source: the
original install after a move in or through Local Link, or the stopped
Local Link agent after a move out. The command names every file it will
remove first and removes nothing beside them.

```sh
lnk agent migrate --clean
```

### Clean Up Later

`--clean` works at any time after a migration, alone or with the move.
Each finished migration keeps a record of the source it kept in
`~/.lnk/safe/agents/migrations/`. `lnk agent migrate --clean` lists every
kept source from those records and asks which to remove. A record holds
whatever harness the agent runs now, so a source is found after
`lnk agent harness set` and after a move through Local Link, where no
Local Link agent remains. A record goes once its source is removed or its
migration is undone.

#### Find What Was Kept

Local Link reminds you of every kept source and never asks to remove
one. Running `lnk agent migrate` again names each source a finished
migration kept, such as the original Hermes at `~/.hermes` with its
service off, and suggests `lnk agent migrate --clean`. `lnk agent show
<name>` says where the agent came from and whether its source is kept,
with the same suggestion.

## Resume or Undo a Migration

If a migration stops partway, `lnk agent migrate` again carries on from
the step it stopped at. Every stage of a move is in one record, so a move
through Local Link resumes inside whichever stage stopped.

### Undo a Move In

`lnk agent delete <name>` undoes a move in, whether finished or not. It
deletes the Local Link copy and turns the original's service back on, so
the original runs as it did.

### Undo a Move Out

`lnk agent start <name>` undoes a finished move out. It starts the kept
Local Link agent and stops the native service first, so the two never
run at once. The native copy stays until `lnk agent migrate --clean`
removes it. `lnk agent delete <name>` is never the undo of a move out,
because it deletes the agent that's kept. An agent that first came in from
a native install turns that install's service back on when it's deleted,
so the original and the new install would both answer its bots.

## Understand Migration Decisions

Local Link copies state, rewrites paths, and keeps the source available
for recovery. [Migration Decisions](../../../../../../modules/agents/agent/docs/agents/migrate/decisions.md) explains why.

<!-- docs-tree:start -->

## Docs

- [Decisions](decisions.md): Why bringing an existing agent under Link copies its state and rewrites paths in the forms that own them

<!-- docs-tree:end -->
