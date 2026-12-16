# Decisions

Why `link-core` installs, declares and removes modules the way it does.
The [Modules Decisions](../../../../../../docs/more/modules/decisions.md)
explain the choices a person running `lnk` meets.

## Why Are Modules Separate Programs and Not Cargo Features?

Separate programs let a person install one capability without linking
every other module into its executable. Each module has its own
installation and process boundary. Calls between modules use their
documented commands, so callers still depend on those interfaces.

## What a Module Needs

Where what a module needs, or goes with, is declared.

### Where Is What a Module Needs Declared?

The owning `module.toml` declares dependencies and required commands,
including conditions for a feature or platform. The core's registry
derives installation order from those declarations. Repository checks
compare cross-owner calls with their declared requirements, so a new
call updates its owner's declaration rather than a core table.

### Where Is What Goes With a Module Declared?

Beside what it needs, as `recommends` in its `module.toml`, which the
core's `goes_with()` reads: a box goes with `agent`, for example. A
companion is one nearly everyone using the module wants. A module a
command needs, such as a cloud's adapter or a store, installs when the
command first needs it, so it isn't a companion.
[`lnk up`](../../../../../../docs/more/modules/install.md#pick-your-modules) takes a use's modules and what they need, never what goes with
them, so a choice installs only what it names.

### How Are a Module's Companions Offered?

The first command of a module whose companions aren't here offers them
once, each numbered on its own line with what it is. You pick any of them by number or name,
`all`, or `none`, which Enter answers, and what you leave out isn't
offered again. A companion the command itself names, as `gcp` in `lnk
cloud connect gcp`, isn't offered, because that command installs it.
When a command's own module is missing, the offer installs that module
and what it needs, never its companions.

### What Does Starting an Agent Install?

[`lnk agent start`](../../../../../../modules/agents/agent/docs/agents/README.md#start-your-agent) installs
the harness and the tools the agent's specification turns on. [`lnk agent connect slack`](../../../../../../modules/agents/agent/docs/agents/connections/connect/README.md#choose-an-app) installs
Slack, and [`lnk agent move gcp`](../../../../../../modules/agents/agent/docs/agents/move/README.md#move-your-agent-to-the-cloud) installs the cloud modules.
[`lnk agent tool add memory`](../../../../../../modules/agents/agent/docs/agents/README.md#tools) installs Link Memory, and `lnk agent tool add
web` installs Link Web. So the agent module has no companions. A person
who never connects Slack never installs it.

### Why Are a Command's Modules Installed Together?

`link_core::modules::add_all` installs every missing module a command
needs in one [`lnk module add`](../../../../../../docs/more/modules/guide.md#add-or-remove-a-module), so the release is opened and verified
once and the person reads one line. `lnk agent start` installs its
harness and its tools this way, before it needs each one alone.

## What an Uninstall Asks

How the core learns what each module keeps without knowing any
module's files.

### Why Does Each Module Report What Uninstall Deletes?

So the core knows no module's files: it asks each installed module
(`lnk-<module> uninstall --parts --json`) what it keeps, by part, and
has it stop its services and delete each part not kept (`uninstall
--delete <part>`) before its program goes. A module from outside Link
is only told to stop, once you've said yes: its parts are never
offered, so what it keeps in `~/.lnk` or `~/Link` is `rest`.

### How Parts Merge

Parts of one name merge (the
cloud adapters each keep some of `clouds`), and `rest` is what no
installed module claims, which the core deletes itself: a module
removed before keeps its files there. [`lnk mod remove`](../../../../../../docs/more/modules/guide.md#add-or-remove-a-module) takes what
needs a module with it, the reverse of what [`lnk mod add`](../../../../../../docs/more/modules/guide.md#add-or-remove-a-module) brings.

## Why Are Modules zstd and `lnk` gzip?

Each archive is compressed with the format that serves its reader best.

### Why Modules Are zstd

Modules are compressed with zstd because installs are measured in
megabytes. A first agent installs nine programs, about 190 MB on disk.
As gzip they download as 75 MB on Linux x86_64. As zstd at level 19
they download as 52 MB and unpack in about half the time. xz would be a
few megabytes smaller and unpack more than twice as slowly as gzip.
Link's released programs use the `zstd` crate for other work too, so
zstd adds no dependency.

### Why `lnk` Is gzip

`lnk` itself stays gzip. `install.sh` runs before Link is installed and
unpacks `lnk` with the machine's `tar`, and plain `tar` on Linux reads
no zstd without another program. One gzip archive keeps the installer
working on every machine.

### Why the Window Is 128 MiB

Encoding uses a 128 MiB window (`window_log` 27 in
`core/framework/src/release/zstd.toml`) so a match is found across a
whole program. That is the largest window a zstd decoder reads without
a setting, so any zstd reader unpacks a module's archive.

## Why Does a Published Installer Carry a Version Floor?

`latest` in the releases repo has no version to compare with, so
someone with that repo could point it at an older signed release with
a known hole. A published installer can carry its build's minimum
version and refuse an older `latest`. The source script leaves that
floor unset. Signatures authenticate downloaded release files, while
the first script fetched still relies on its host's HTTPS and trusted build.
