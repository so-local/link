# How a Migration Works

**Migration copies an agent, takes the keys apart and keeps the original.**
This page covers the copy, the secrets, each harness's limits, and clearing
the source. [Migrate Your Agent](README.md) has the commands.

## Places and Harnesses

A place is an agent framework where an agent lives. A harness is the program
that runs an agent's turns, and Local Link is the one place that can swap it.

### Use Both Commands Together

`lnk agent migrate` moves an agent from one place to another, and
[`lnk agent harness set`](../harnesses/use/README.md) changes the harness while
the agent stays in Local Link. An agent on the Hermes harness that
migrates to `hermes` leaves Local Link and becomes a Hermes install of its
own. An OpenClaw agent that migrates to `hermes` moves through Local Link
and comes out as a Hermes agent.

## Copy into Local Link

A move in copies the install's home into the agent's harness home under Local
Link. The [Agent Protocol](../../../../../../modules/agents/harnesses/portability/contract/docs/agents/harnesses/more/agent-protocol.md)
explains how Local Link manages the agent after.

### Migrate Any Version

`migrate` brings an install in whatever release of its harness wrote it,
older or newer than the one Local Link runs. The plan says which version
wrote it, from OpenClaw's `meta.lastTouchedVersion` in `openclaw.json`
or Hermes's `_config_version` in `config.yaml`. Going out, a native program that's already installed is used whatever
its release.

### Bring Files Kept Elsewhere

A settings file that links to a dotfiles folder comes in as a file of the
agent's own, copied once. A later change under Local Link never reaches
your dotfiles. So does a linked folder that holds the agents. Any other
stays a link, which the sandbox opens only when you grant that folder.

### Bring Files Local Link Can't Read

A file Local Link can't read comes as it is, named in the plan. Check a
broken `config.yaml` or `cordis.patch.yml` for a key, since Local Link
can't take out one it can't find. The keys beside a broken settings file
stay in the original, since the file may send them anywhere, as do the
schedules beside a broken Hermes `config.yaml`. Paths in a damaged SQLite database name where they
were. A damaged database holding a key Local Link took still stops the
migration.

### Rewrite Paths and Sandbox Access

`migrate` rewrites every path into the harness's home, in its settings, its
sessions, and any text file of the home, to the home under Local Link. SQLite
copies a database whole, with its write-ahead log in the copy, and `migrate`
rewrites the paths through SQL, never as text. `migrate` says what the sandbox
changes. [A login of the harness's own that
can't
move](../../../../../../modules/agents/agent/docs/agents/migrate/decisions.md),
such as Hermes's `auth.json`, keeps working.

### Links Lead to the Copy

A link in the home that names a copied file or folder by its full path
leads to the copy, so it still works once the original is cleaned. A link
to anything `migrate` didn't copy leads where it did.

### Bring In One of Several

Each agent of a shared install is an OpenClaw agent folder
(`~/.openclaw/agents/<name>`, with its `workspace-<name>`) or a Hermes profile
(`~/.hermes/profiles/<name>`). Each gets its own copy, holding no other
agent's folders, and each takes the install's model provider API key as its
own.

### Agents Left in a Shared Install

With `--agent`, the agent that comes is the one of that name, or else the
install's own, called that. Run it again without `--agent` for the rest. One
service runs the whole install, Hermes's profiles too but one with
`gateway.standalone`, so the agents left in it stop until they come in. An agent that's in already is left as it is. One whose name
is taken here comes in under another, such as `openclaw-ops`, which the
plan says first.

## Secrets

Local Link takes the keys it recognizes out of the copy and keeps each for its
own destination. [Keys and Secrets](README.md#keys-and-secrets) says where each
goes.

### Check Environment Variables and Secrets

The plan lists every variable of the `.env` file in a table, and every
key a harness keeps in a store of its own, as DeepSeek keeps its keys in
`dsh`'s `.credentials.yaml`. The table
says what Local Link makes of each variable, and where it's sent. A variable may be used other than its
name says. Local Link knows the variables in [`variables.toml`](../../../../../../modules/agents/agent/src/migrating/variables.toml),
and takes none of them plain.

### Keep a Secret Other Agents Use

Local Link may keep a secret by the same name already, such as a
`GITHUB_TOKEN` you gave another agent. The same value for the same host is
shared: the new agent is given the one that's kept. Another value or host
replaces the kept one, for every agent given it, only when you say yes to
a question of its own. Otherwise the kept one stays as it is and the
install's stays in the original. `--yes` never answers that question, so
it replaces nothing. Carrying a migration on asks it again.

### Watch for Custom Provider Endpoints

A key is its maker's only when nothing in the install sends that name
anywhere else: its `.env`, its settings, a provider of another name that
refers to it, or an address beside it. Otherwise `migrate` leaves it in
the original and names the host it goes to. It does the same when
settings that could say can't be read. An address that holds a login or
a query, such as `https://user:password@gateway.example/v1`, is a secret
too, and is left in the original. So is one whose path isn't a usual one
such as `/v1` or `/api/v1`, since some gateways take a key there.

### No Secret in the Copy

Every secret Local Link recognizes, a bot's token among them, is taken
out of the copy's `.env` and its harness's own store, so the harness
never holds its value. A key it doesn't recognize stays in the copy,
and one whose maker it can't tell is never the model's. A value that
may be a word, such as a short password, leaves only the fields that
name it, never your own text, and each file still holding it is named.

#### Names for Stored Keys

A key in a harness's store that Local Link has no name for is the
model's key only when its prefix is one maker's alone (`sk-ant-`,
`sk-or-`, `sk-proj-` or `sk-svcacct-`). Many makers use a bare `sk-`,
so such a key is left in the original and named.

#### Gateways Started by Hand

A gateway or server you started by hand keeps running through the
move: stop it yourself first.

### Keys of Several Lines and Old Keys

A variable's value may span lines, as a private key's does. The plan
lists the variable once, and every line of its value leaves the copy.
The copy's `.env` keeps no comment, not even one after a value, since a
key you turned off with `#` is still a key. Your comments stay in the
original.

### Lines That Aren't Variables

A value wrapped over lines needs quotes around it, or only its first
line is read. The plan names each line of the `.env` that isn't a
variable by its number, never what it holds, and leaves the line in the
original alone. Check that no key is on one.

### Keys Kept by the Harness Alone

OpenClaw's own onboarding keeps the key it's given in its auth profile
store, in its state database, never a `.env`. The plan names each such key by
its provider's variable, such as `ANTHROPIC_API_KEY`, makes it Local
Link's as it would a `.env`'s, and takes it out of the copy. A key in
both the store and the `.env` is listed once.

### No File of the Copy Keeps a Key Local Link Took

A harness writes the keys it's given wherever it likes. OpenClaw's
installer writes its key into its service's environment file,
`gateway.systemd.env`, in its home. A log or a session may hold a key a
command printed. Each key Local Link takes leaves every file of the copy,
whatever its name or format:

- **Text files.** A line assigning the key, `NAME=value` as a `.env` or
  a service's environment file has it, goes whole. Every other line
  loses the key and keeps the rest, so a JSON or YAML file keeps its
  shape with an empty value.
- **Databases.** An SQLite (an embedded database kept in one file) copy
  loses the key from every text cell, then is rebuilt with secure delete
  and its log folded in, so no freed page keeps it.
- **The check after.** Once every step is done, `migrate` reads every
  file of the copy for each key it took. A file still holding one, in a
  form Local Link can't edit, such as a binary, stops the migration: a
  table names each file and the key's variable, never its value, and
  `lnk agent delete <name>` clears what it did.

A key Local Link takes is the agent's model provider API key, a key
given sealed, a bot's token, and each key a harness's own store keeps. Any other
variable of the `.env` is left in the original and taken out of the
copy's `.env` alone, since Local Link doesn't know it's a secret.

## What Each Harness Keeps Apart

Some state has no place in another harness, so the state stays with the agent
under Local Link or in the original.

### Notes in Agent Files

A move out to OpenClaw copies the notes in the `memory` folder of its files
into OpenClaw's memory, over none that says anything else. When both wrote one
on the same day, yours goes in beside it, as `2026-01-03-from-link.md`.

### DeepSeek Tool Servers

DeepSeek takes Local Link's tool servers only
with each session, so those stay with the agent under Local Link. Those
in DeepSeek's own settings go with its install, unless the agent could have
changed them in its sandbox.

### What the Harness Would Start Alone

A move out leaves some state with the agent under Local Link, and the
plan names each part before anything is done. What the agent made goes with it: its workspace, media, and memory. What its
harness, Git, or a shell would run by itself, such as a plugin, a hook, or a
checkout's `.git`, stays in the agent's home under Local Link. In the agent's
files, such things are [set aside](../more/security.md#set-aside-at-the-switch).
The plan names both before you confirm.

### Conversations a Harness Never Held

Going out to OpenClaw's or DeepSeek's own install, the agent keeps the
conversations that harness held itself. Under Local Link the others are
sent from Local Link's archive, which an install of its own doesn't
have, so they stay with the agent under Local Link, and the plan says so.

### Compare Harness Limits

[Compare Harnesses](../../../../../../interop/agents/harnesses/docs/agents/harnesses/adapters/compare.md)
lists what each harness keeps, takes and leaves when an agent moves to it.

## Moving Out

A move out writes a native install from the agent's home under Local Link.
The copy under Local Link is stopped and kept.

### Write the Native Install

If the agent runs Link Harness or another harness than the
destination's, `migrate` first switches it, as `lnk agent harness set` does.
Then it rewrites every path back into the native home, leaving out Local Link's
own files, and writes the model's key where the harness reads it: its own
`.env`, or DeepSeek's store of keys. It installs the native program at the
version Local Link pins, or uses the one already there, whatever its release.
DeepSeek's `dsh` you install yourself first.

### Start a Native Harness by Hand

A machine without a service manager of your own, as over SSH without
lingering, in WSL or in a container, can't run the native service. There
the move out writes the install all the same, turns no service on, and
says the command that starts the harness by hand, as `hermes gateway run`
with the home it wrote.

### Write Only the Harness's Own Home

A move out writes the harness's own home (`~/.hermes`, `~/.openclaw`, or
`~/.dsh`), its program, and its service file. Those are the only
places outside `~/Link` and `~/.lnk` that Local Link writes.

### Land Beside an Install

Where Hermes is already installed, the agent becomes a new profile,
`~/.hermes/profiles/<name>`, and runs on the program already there. OpenClaw keeps its agents in one
settings file and DeepSeek keeps one agent, so neither takes a second.

### Run DeepSeek Harness Outside Local Link

DeepSeek Harness runs as `dsh`, which npm installs, and has no service.
A move out to DeepSeek is refused until `dsh` is installed, and the plan
names the `npm install` that installs it. Start it with `dsh web`, or
whichever profile you use: `~/.dsh` is its home.

### Keep Chats Going in `dsh`

The agent's model becomes a provider named `link` in
`~/.dsh/cordis.patch.yml`, its key in `dsh`'s store of keys, so the chats
held under Link go on. A profile with no model of its own that `dsh` can
still reach is set to use it. The `headless` profile takes keys from its
environment, so it keeps its own model.

## Move Between Frameworks

A move from one native framework to another passes through Local Link.
`migrate` brings the agent in, switches its harness, and writes the new native
install, as one move with one plan. It says both stages, then asks once before
anything is made, and refuses before anything when the new place can't take the
agent. The passing agent never starts, and Local Link deletes it, all but its files
folder, once the new install is written. Where that delete fails, running the move again finishes it
and leaves the new install as it is. The original install is kept with its
service off.

## Keep One Install of Each Harness

A harness is installed once where an agent runs it. A move in installs
Local Link's pinned harness in `~/.lnk/exec`, and the original keeps its
own program only until `--clean` sets the original aside. A move out, and a
move through Local Link, removes Local Link's copy of a harness once no
agent here runs it, and reuses a native program that's already installed.

## Sources Kept and Cleared

A migration keeps what it copied from until `--clean` sets the source aside or
deletes the source.

### Keep the Source

`migrate` copies a home that is a link to a folder elsewhere, as a dotfiles
repository keeps one, from that folder. The service file of an original is kept
in `~/.lnk/safe/agents/stopped-services`, by its path in your home folder.
Going out, a start, or a move to a machine, turns the native install's service
off.

### Changes to an Original

Its installer's program stays there, as Local Link installs its own. Moving
back to OpenClaw renames the original `~/.openclaw.before-link`, to keep. What the
program keeps in that home, its launcher and runtime, is copied to the new one.

### What Cleaning Leaves in Place

`--clean` sets an original aside in its keeping rather than deletes the
original, so nothing is lost at once. An original another of its agents runs
now is left instead, named with how to stop it.

### Know What Cleaning Keeps

`--clean` sets the original aside and names what stays and why. An agent
you left out keeps its folders, one that moved out keeps its files folder,
and one still running keeps the home and settings OpenClaw's agents share,
the harness's program, and the stopped service file. The record stays with
the source, so `--clean` clears the rest once nothing needs it. Where a home
is a link to a folder elsewhere, as a dotfiles repository keeps one,
`--clean` sets aside the link alone and says so, leaving that folder as it is.

### When a Shared Service Runs Again

A service that runs several agents is off while any is under Local Link.
Cleaning the last of those turns it back on for the ones you left out.

### Find Where the Original Is Kept

`--clean` moves the original into `~/.lnk/data/agents/move/`, a folder of
Local Link's own that keeps a file as private as it was. What is only in
the original, a secret kept nowhere else or a file changed since the copy,
it names by no value, and `--yes` won't answer for it, so a typed yes sets
the original aside with it. The line says where it is, how to put it back,
and that Local Link deletes it on the `keep_moved` date (30 days by
default, unless that is `never` or you delete the folder first).

### Know What a Move Out Leaves

Cleaning after a move out deletes the stopped agent; its files stay where
its new framework works. A secret whose last copy it holds is named first,
and `--yes` won't clear the agent while the list has one.

### Clean Up Later

`--clean` works any time after a migration, alone or with the move. Each
finished migration records its kept source in
`~/.lnk/safe/agents/migrations/`, and `lnk agent migrate --clean` lists
every kept source and asks which to remove. A record follows the harness
the agent runs now, found after `lnk agent harness set` and a move through
Local Link; it goes once its source is removed, or its migration undone.

### Find What Was Kept

Local Link reminds you of kept sources and never removes one for you.
`lnk agent migrate`, run again, names each source a migration kept, such
as Hermes at `~/.hermes` with its service off, and suggests `--clean`;
`lnk agent show <name>` says the same for one agent.
