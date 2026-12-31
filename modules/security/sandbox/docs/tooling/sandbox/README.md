# Sandbox

> Sandbox Any Program to Only What You Allow

**The sandbox runs any program with only the access you give.** A sandboxed program changes only the folders you give, reaches only what you allow, and never reads Local Link's settings.
Link Agents use the sandbox by default, and you can use it for your own
commands. It's free and needs no account.

<!-- quickstart -->

## Check the Sandbox on This Machine

You need a Mac, whose Seatbelt is built in, or Linux with bubblewrap. The
sandbox module comes with every harness, and [`lnk mod add sandbox`](../../../../../../docs/more/modules/guide.md#add-or-remove-a-module) installs
it alone. This checks the machine can run the sandbox and installs any
support it needs.

```sh
lnk sandbox check --ready
```

### Fix Machine Setup

On Ubuntu 23.10 and newer, `check --ready` offers to add an AppArmor profile
with sudo, or prints the two commands. A missing bubblewrap is refused with
your system's install command. Where the kernel or a container stops
bubblewrap, the check says what to change. Where sudo asks no password, such
as on a box, `--yes` installs bubblewrap with apt. [`lnk agent start`](../../../../../agents/agent/docs/agents/README.md#start-your-agent)
checks this first, once a boot on Linux. Nix and Homebrew installs
are found [in set places](security.md#which-bubblewrap-runs), never on `PATH`.

```sh
lnk sandbox check --ready --yes
```

## Run a Program in the Sandbox

The program reads system programs and libraries, has no network and gets a
cleared environment, so no tokens or `SSH_AUTH_SOCK` reach it. Open folders
with `--files.write` and `--files.read`, and name what may run. `run` exits
with the command's status. For agents, your grants combine with what a harness
asks, as [Permissions](../../../../../agents/agent/docs/tooling/sandbox/permissions/README.md) explains.

```sh
lnk sandbox run --commands.toolchains shell --files.write . -- bash
lnk sandbox run --commands.toolchains node --files.write ~/Projects/site -- npm run build
lnk sandbox run --commands.allow ./tool --files.read '~' --localhost.ports 5432 -- ./tool
lnk sandbox run --commands.toolchains shell --internet.hosts '*' -- curl --head https://example.com
```

### Folders a Program Sees

Both folder flags repeat. `--files.read '~'` reads your home except Link's
settings, and your home folder itself is never writable (`.` there is refused,
exit 3; a write reaching Link's settings or programs exits 2). The program
starts where you typed, or in `/` (macOS) or an empty home (Linux) if that
folder isn't open. A written folder that's missing is made as the run starts.

### Hide Files From a Program

`--files.hide <path>` closes a folder or file even inside an open folder,
except folders you give with `--files.write` or `--files.read`. A path that
doesn't exist yet is hidden once made. Agents' folders in `~/Link/Agents` and
`~/Link/Archive` are always hidden.

### Hide the Folder, Not the File, on Linux

Editors often replace a file on save, and a reader can catch the new one in
the moment before it's hidden, or read an editor's backup copy. So keep a
secret file in its own folder and hide the folder. A run hiding a single file
says so as it starts.

### Let a Program Commit

At the top of each folder it writes, [dot files that run outside the
sandbox](../../../confine/docs/tooling/sandbox/wall/README.md#what-every-sandbox-keeps-closed), such as `.git`, `.envrc`, `.vscode` and `.idea`,
are read only, because what's written there would later run as you. `git
status` works, but commits and hooks need `--files.write_dot_files`. Only the
top is protected, so give one project's folder, not the one holding all.

```sh
lnk sandbox run --commands.toolchains git --files.write . -- git status
lnk sandbox run --commands.toolchains git --files.write . --files.write_dot_files . -- git commit --all --message fix
```

### Work Behind a Company Proxy

If your network re-signs TLS with its own certificate authority, set
`SSL_CERT_FILE` as usual. The sandbox keeps the variable and reads only [that
one file](security.md#its-ca-file), never its folder or `SSL_CERT_DIR`.

## Describe a Sandbox in a File

A TOML file holds the only grants: `[files]`, `[internet]`, `[lan]`,
`[localhost]`, `[tools]`, `[browser]` and `[commands]`. A missing section
stays closed. `spec show` prints a first file from flags, and [the
specification](../../config/specs/sandbox.md) lists every key.
[Sandbox Access](reach.md) covers each permission.

```sh
lnk sandbox spec show --files.write ~/code/app --internet.hosts '*' --commands.allow node
```

### Run a Program From a File

Save what `spec show` prints as `app.toml`. This one writes `~/code/app`
alone, reaches any public host and runs only `node`.

```toml
# app.toml
schema = 1

[files]
write = ["~/code/app"]

[internet]
hosts = ["*"]

[commands]
allow = ["node"]
```

```sh
lnk sandbox run --spec app.toml -- node app.js
lnk sandbox check --spec app.toml
lnk sandbox spec show --spec app.toml
lnk sandbox permission list
```

### Approve a New Specification

A file can come from anyone, so one you haven't run here, or one that now
opens something different, shows what it opens and asks first. `--yes`
answers for you. A flag beside `--spec` replaces that key, except
`--files.hide`, which adds. A file can't open Link's settings, agents' folders
or [a way out of the sandbox](../../config/specs/guides/sandbox.md#refused-in-a-file).

```sh
lnk sandbox run --spec app.toml --yes -- node app.js
```

## Answer a Sandbox Request

A call that asks you first, such as a tool's or a page to open, waits for a
yes or no. List what waits, then answer with its code. Replace `k7m2pq` with
that code. [Questions](tools/questions/README.md) covers every way to answer.

```sh
lnk sandbox question list
lnk sandbox answer k7m2pq yes
```

## Test What the Sandbox Blocks

`check` plants bait such as secrets and a local server, tries to reach each
from inside, removes them, and reports `blocked`, `allowed`, `failed`,
`missed` or `open` (a known gap). `leaked` means something nothing allows got
through: it exits 1, so please [report it](../../../../../../docs/more/vulnerabilities.md). The Link folders every
sandbox hides stay afterwards. [`lnk agent harness check`](../../../../../agents/agent/docs/agents/harnesses/use/harness/README.md#inspect-the-sandbox) tests an agent's.

```sh
lnk sandbox check --files.write .
lnk sandbox check --files.write . --internet.hosts '*'
lnk agent harness check --harness link
```

## See What a Sandbox Reached

The log lists each call through the sandbox's proxy, allowed or refused,
without paths, headers or bodies. `show` totals what each running sandbox sent
and received; [`lnk measure`](../../../../../tooling/measure/docs/tooling/measure/README.md#measure) reads it as an agent's network.

```sh
lnk sandbox log show
lnk sandbox log show --refused
lnk sandbox show
lnk sandbox show --json
```

## Stop a Sandbox

`stop` closes every proxy connection (the wire) within a second and stops the
programs sandboxed here; `start` opens the wires again. With a name, such as
`main-link`, `stop` only closes that sandbox's wire and leaves its program
running. The log stays. `list` names every sandbox, and `--paused` shows
closed ones and why, as [`lnk agent show`](../../../../../agents/agent/docs/agents/models/agent/README.md#set-its-model-and-how-hard-it-thinks) does for an agent.

```sh
lnk sandbox stop
lnk sandbox start
lnk sandbox list
lnk sandbox stop main-link
lnk sandbox list --paused
lnk sandbox start main-link
```

### When a Wire Pauses Itself

A proxy pauses its wire and notifies you on calls unlike normal work: 30
refused in a minute, 20 different refused targets in 10 minutes, or any call
to a cloud metadata service. A sandbox with no wire, such as an agent with
`--network.mode host`, stops only with its program. An agent with no sandbox
keeps a wire that closes only the calls it sends through the proxy.

### Stop Box Users' Sandboxes

On a box, its owner (root, or whoever installed the worker launcher) stops,
opens and lists every user's sessions by user name, through `sudo` with no
password, and `stop` names any it couldn't reach. A user added later isn't
stopped until you run it again. Others reach only their own.

### Let Someone SSH Into a Sandbox

[Box Users](../../../../../compute/box/docs/services/boxes/user/README.md) gives each person a Linux login and sandbox on a box. The
sandbox's commands must allow `/bin/bash`.

## Limits and Fixes

[Security](security.md) states what every sandbox guarantees and [Gaps and
Limits](security/gaps.md) what stays open. [Features](security/features.md)
compares what can be opened, and [Tools and Asking](tools/README.md) covers
tools that run outside. [Files](files.md) locates saved policies under
`~/.lnk/safe/sandboxes/`, [Troubleshooting](troubleshooting.md) fixes common
failures, and [Decisions](decisions.md) explains why.

### Build on the Sandbox

The sandbox confines programs with [the operating system's own tools](../../../confine/docs/tooling/sandbox/wall/README.md)
and filters traffic through [a proxy outside it](../../../proxy/docs/tooling/sandbox/more/proxy/README.md).
[More](more/README.md) gathers the references for callers, and a box
controller uses [sandboxed SSH sessions](more/sessions.md).

## Share the Sandbox Boundaries

Callers and implementers share the [Sandbox Contract](../../../contract/docs/tooling/sandbox/more/contract.md),
[Client Interface](../../../contract/client/docs/tooling/sandbox/more/contract/client.md),
[Bridges](../../../bridge/docs/tooling/sandbox/more/bridges.md) and
[Routes](../../../contract/route/docs/tooling/sandbox/more/contract/routes.md).
[Worker maintenance](more/workers.md) refreshes a box's launcher.

<!-- docs-tree:start -->

## Docs

### Pages

- [Sandbox Access](reach.md): Choose what a sandboxed program can run, reach, and call
- [Tools and Asking](tools/README.md): Tools run outside every sandbox, and the sandbox asks you before a tool's call or a page goes through
- [Sandbox Files](files.md): The files `lnk sandbox` keeps, and what each one holds

### More

- [More](more/README.md): Every side that builds or calls a sandbox shares three boundaries
- [Decisions](decisions.md): Why the sandbox works the way it does
- [Security](security.md): What every sandbox guarantees, what can cross it, and how a specification is checked
  - [Features](security/features.md): Every feature of the sandbox, one row each, grouped by what it opens or closes
  - [Gaps and Limits](security/gaps.md): What the sandbox leaves open, what `check` reports as `open`, and where it can't run
  - [Sandbox Log](security/log/README.md): Every call a sandbox makes past its walls goes through its proxy, on a wire
  - [Sandbox Permissions](security/permission/README.md): A sandbox opens nothing of this machine until its specification or a flag asks: no files, no network, and no program beyond the system's own
- [Troubleshooting](troubleshooting.md): What to do when the sandbox can't start here, a program in it can't write, run or reach what it needs, or your agent's grants don't hold

<!-- docs-tree:end -->
