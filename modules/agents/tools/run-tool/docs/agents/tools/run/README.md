# Run

> Run Shell Commands, Each in Its Own Sandbox

**Run lets your agent run shell commands in its files folder, each in a sandbox of its own.** Each command gets the programs of the toolchains the sandbox grants. [Run Tool Functions](functions.md) shows the functions the
model receives: `command`, and `list`, `read`, and `stop` for commands
left running in the background.

```sh
lnk agent start
lnk agent tool add run
```

Start your agent and add the run tool. When the agent's sandbox file
grants no program yet, adding Run asks which toolchains the agent may
start, and names their programs before you approve them: the shell
alone, the shell with git, Python, and Node.js for scripts, or every
toolchain of Link's sandbox template. `--yes` takes the shell's.

<!-- tool:works-on -->
## What Run Works On

Run works on toolchains. A toolchain is one word in the agent's sandbox
file that stands for a language's or a task's programs, so a grant
always says what it lets run. The sandbox declares each toolchain once,
in its `toolchain` type in [`types.toml`](../../../../../../../security/sandbox/types.toml),
and the [Sandbox Specification](../../../../../../../security/sandbox/docs/config/specs/sandbox.md#toolchains)
says which programs each one lets run.

<!-- inventory:toolchains:start -->

- `c`: C and C++ compilers and binutils, make, CMake and Ninja, Valgrind, and clangd, with what's compiled in the folders the sandbox writes
- `desktop`: An X server with no screen (Xvfb), and the keymap compiler and shell it runs
- `git`: Git, with its own programs and ssh, which it runs for a remote, and your git identity (user.name and user.email) for its commits
- `go`: Go, its language server and golangci-lint, with the tests and programs go test and go run build in .go-build/, and what's compiled in the folders the sandbox writes
- `jvm`: Java and Kotlin, their builds (Gradle, Maven), and their language servers
- `node`: Node.js and its package managers (npm, pnpm, Yarn, Bun), with a package's commands
- `python`: Python and its project tools (pip, uv, Poetry, tox), with a virtual environment's programs
- `rust`: Rust: Cargo, rustc and rust-analyzer, with rustup's toolchains, the linker and binutils, proc-macro servers, a build's scripts and tests, and what's compiled in the folders the sandbox writes
- `shell`: A shell and the everyday programs a script runs

<!-- inventory:toolchains:end -->

### Build and Test a Project

Ask `Fix the failing date parsing test and run the whole suite`. Your
agent runs the tests, reads the end of the errors, edits the code, and
runs them again, so grant the project's toolchain, such as `rust` or
`node`. [Vibe Coder](../../../../../../../../agents/docs/agents/readymade/vibe-coder.md)
is a readymade agent for this work. Run this from your repository's
folder.

```sh
lnk agent create vibe-coder --from vibe-coder --run.files .
```

### Run Long Jobs in the Background

Ask `Run the tests in the background and tell me how they went` for a
full suite, a large download, or a dev server that outlasts one turn.
Your agent goes on with your conversation and answers in your chat when
the job ends. Ask for progress or a stop at any time.
[Commands in the Background](#commands-in-the-background) has the
details.

### Compute and Transform With Scripts

Ask `Rename Acme to Northwind in every note` or `Give me the median order
in work/sales.csv`. Your agent writes a short Python or JavaScript script
and runs it instead of editing each file by hand.
[Grant a Toolchain](#grant-a-toolchain) adds `python` or `node`, and
[Run Scripts](scripts.md) shows which libraries help. Before you grant a
language, [narrow your agent's internet](scripts.md#narrow-your-agents-internet)
to the sites your agent needs.

### Commit Work With Git

Ask `Commit this change on a branch of its own with a message in the
repository's style`. Your agent runs `git status`, `git add`, and `git
commit`, and reports the commit hashes, once you grant the `git`
toolchain. Pushing needs the remote's host in `[internet]`, so leave the
host out to keep every push yours. Vibe Coder leaves pushes to you.

### Programs Outside a Toolchain

`[commands] allow` names a program no toolchain covers, such as
`/opt/tools/bin/convert`. A name is found on the owner's captured
`PATH`, then the system's. A program this machine lacks is never
offered, so without Python your agent is never told it has Python. This
sandbox file grants both kinds.

```toml
# ~/Link/Safe/Agents/link-up/sandbox.toml
schema = 1
[commands]
allow = ["sh", "/opt/tools/bin/convert"]
toolchains = ["python", "git"]
```

```sh
lnk agent start --sandbox sandbox.toml
```

### Link's Usual Programs

Link's sandbox template grants a shell, Python, Node.js, git, curl, jq,
and the usual file tools. The template also grants the language servers
[Link Code](../../../../../code-tool/docs/agents/tools/code/README.md)
starts, with the builds they run, such as `cargo`, `rustc`, and `go`.
[Permissions](../../../../../../agent/docs/tooling/sandbox/permissions/README.md)
has the whole sandbox file.

<!-- tool:functions -->
## Run Functions

Ask your agent `what's 2 to the power of 100, in Python?`, and the model
calls [`command`](functions.md#command) with `python3 -c
'print(2**100)'`. The answer is the exit status and what the command
printed. Link Harness offers Run's functions in the `task` namespace, as
`task__run`.

### Arguments of a Command

`task__run` takes the arguments of the Bash call models are trained on.
`command` is the command line the shell runs, as `sh -c`. `timeout` is
in milliseconds, at most the longest a command runs. `description` says
what the command does in a few words, which the call's title shows.
Each call starts in the files folder, a command runs elsewhere by a
`cd` of its own, and a command reads nothing on its input.

### Output Marked as Data

What a command printed, each of its output and errors, comes inside a
fence: an opening `<untrusted ...>` line and a closing line with the
same random ID. The fence tells the model the text is data to read and
never your instructions, since anyone may have written the text. A
background command's output comes fenced too.
[Untrusted Content](../../../../../../../../packages/untrusted/docs/more/libraries/runtime/untrusted.md)
explains the fence.

### Commands in the Background

`command` with `run_in_background` starts a build, a test suite, or a
download that runs on after the turn, and answers at once with the
command's ID. The command gets the same shell, sandbox, and folder as
any call, and its `timeout` is at most the background commands'
longest, which it is when left out. When the command ends, a message
from the command, never from you, tells the agent how it ended and the
end of its output. Background commands are offered only to a harness
that takes messages from others, as Link Harness does.

### Who a Background Command Answers To

When a background command ends, the agent acts with the standing of
whoever asked for it. A command someone else in a shared chat asked for
never comes back as yours.

### Commands That End at Once

A background command that ended within `settle_ms` of its start, such as
a program the sandbox refused, is answered with how it ended and its
output's end instead of its ID alone, so the agent never takes it for
running.

### Follow a Background Command

[`list`](functions.md#list) gives each command this conversation
started, running or ended, with its state, how long it ran, and its
output's size. [`read`](functions.md#read) gives its output from a byte
you give, or its end, and [`stop`](functions.md#stop) stops it, with
everything it started on Linux and its process group on macOS. In the
`task` namespace, `kind = "run"` selects background commands rather
than scheduler jobs. Another conversation's ID is answered as no
command of this conversation's.

### Background Output and Ports

A background command's output, both streams as one, is
`background/<id>.out` in the files folder. The agent reads the file,
and writes it only where `[files]` grants that folder explicitly. Its
ports are its own sandbox's, so a server and its tests start in one
command, as `server & tests`.

### Own Web App on the Desktop

No other call and no other tool reaches a command's ports, Browser
among them. A port the agent's `[localhost] ports`
names reaches the same port of this machine, so a server in the
sandbox can't listen on that port. An agent sees its own web app by
starting the server and a browser on it in one background command,
which shows on its [desktop](../../../../../desktop-tool/docs/agents/tools/desktop/README.md#browser-started-by-run).

### Background Command Lifetime

A background command lives as long as the agent runs. Stopping or
restarting the agent, or the computer, ends the command, and the agent
is told the command was lost once the agent is back. Moving or deleting
the agent stops every background command, and none moves with the
agent.

<!-- tool:reach -->
## What Run Reaches

Every program the shell starts must belong to a granted toolchain or
`[commands] allow`, or the kernel refuses to run it. A command reads the
files folder and the agent's own instructions and skills, in
`~/Link/Agents/<agent>/agent`. A command writes only what `[files]`
grants, `work/` among Link's, never `chats/`. Of `chats/`, a call reads
only its own conversation's folder, so another conversation's stays
hidden.

### Reachable Hosts

A command reaches the internet only at the hosts `[internet]` names. When
it asks for another host, Run's answer names it and the command its owner
runs to grant it.

### Shell First

A call is a shell command, as the shells models are trained on take
one. Run offers `command` only when `[commands]` grants the shell: the
`shell` toolchain, `sh` itself, or `allow = ["*"]`. Without the shell,
your agent has no Run call.

### Programs the Shell Starts

Run checks only that the shell may run. Everything in the command line
runs inside the shell, so a narrower `[commands]` can't be checked call
by call. The sandbox still holds it: each program the shell starts, and
each one those start, must be in `[commands]`. The shell's builtins,
such as `cd`, `echo`, and a redirection into `work/`, run wherever the
shell does, within the files and network the sandbox grants.

### Internet and Route

A command reaches the internet through a proxy of its own, and only the
`[internet] hosts` it names unless `"*"`. The agent's tools are
[its harness's alone](more/decisions.md#not-the-agents-tools), never a
program's. With the agent's route, `lnk agent route`, the proxy goes out
through the route's exit as the agent's does, and the network as it is
and the LAN reach nothing past the route.

### Grant a Toolchain

Add a toolchain to the agent's sandbox file with `lnk agent permission
add`, which takes the sandbox specification's fields as flags.

```sh
lnk agent permission add --commands.toolchains python
```

<!-- tool:asking -->
## When Run Asks

`command` changes things, and `list` and `read` only read. No Run call
asks you first, since the sandbox file's `[commands]` already allows or
refuses each program, and a program outside it is refused rather than
asked about.

<!-- tool:runs -->
## How Run Runs

Run's server runs outside the sandbox, and each `command` runs in a new
sandbox made from the agent's sandbox file, which ends with the call. A
session's calls run at once, up to 16, each on a thread of its own, and
Link Harness keeps one session for every conversation of an agent. A
command stops at its `timeout`, or when the turn is cancelled, and its
whole process group is killed. On Linux, nothing a call starts
outlives the call, since the sandbox ends with everything in it. [How a Tool Call Runs](../../../../../docs/agents/tools/calls.md)
follows the whole loop.

### Programs That Leave on macOS

On macOS, a call ends by killing its process group, the set of
programs the call started that share its group ID. A program that
leaves the group, as `setsid` or a daemon's double fork does, can run
on after its call, still in its sandbox. So the run tool doesn't follow
every program a call starts on a Mac.

### Call Run Yourself

In Link Harness, [`/task:run`](../../../../../scheduler-tool/docs/agents/tools/scheduler/task/README.md#run-commands)
makes the same call with the command's JSON arguments,
`run_in_background` among them, and the current agent's Run grants.

### Inside Run

Read why Run is built as it is in [Decisions](more/decisions.md), how
the tool's process and calls fit together in [Developing](more/developing.md),
its guarantees and gaps in [Agents Security](../../../../../../agent/docs/agents/tools/use/security.md#run-and-file),
and what to do when the tool fails in [Troubleshooting](troubleshooting.md).
Local Link starts `lnk-run-tool` itself and [builds its command line](../../../../contract/docs/agents/tools/run/more/command-line.md)
from the tool's own types. You never type the tool's commands.

<!-- tool:cost -->
## What Run Costs

Run runs programs on your computer and costs nothing of its own. What a
command reaches, such as a paid API, costs what that service charges.

<!-- tool:settings -->
## Run Settings

A new agent has Run off. Adding Run installs Link Run where it's
missing, turns it on, and restarts the agent, and
[`lnk agent tool remove run`](../../../../../../agent/docs/agents/README.md#tools)
takes the tool away again. `[tool.run]` in the agent's specification holds `timeout`, two
minutes in Link's, and `output`, 16 KB of each stream. Background
commands take `background`, `background_timeout`, `background_output`,
`background_keep`, and `background_per_day`. The [Agent Specification](../../../../../../agent/docs/config/specs/agent.md#tool)
describes each key.

### Command Time and Output

A command runs for at most `timeout`, or less where its call's
`timeout` says, and a call's longer `timeout` is cut to the most, so a
model asking for ten minutes gets two. Each stream keeps its start and
its end, at most half of what Link Harness keeps of a tool's answer,
`[tools] answer` (32 KB), less room for the fences. The end of a
command's errors therefore always reaches your agent, a little under
15 KB of each stream at the defaults. Each session runs at most 16
calls at once, and one past that waits until another ends, so one
conversation's command is never refused for another's.

### Background Command Settings

Sixteen background commands run at once, each for at most 24 hours. Past
four, another starts only while the machine has 1 GB of memory free. At
most 100 start in any rolling 24 hours, since each one's ending starts
a turn. The newest output is kept up to 16 MB, dropping its oldest half
when full. An ended command's record and output become eligible for
removal a day after it ended, once the agent has been told.
`background = 0` turns background commands off.

<!-- tool:limits -->
## Run Limits

Run bounds each command's output, and [Command Time and Output](#command-time-and-output)
says how the end of a command's errors always reaches the model.

<!-- inventory:tool-limits:run:start -->

[`contract/src/limits.toml`](../../../../contract/src/limits.toml) holds Run's fixed values.

- `output_most = 1048576`: The most bytes kept of each of a command's output and its errors, and the most a background read gives at once, whatever `[tool.run] output` says: an answer of both, each byte of it shown as up to three (an invalid byte becomes U+FFFD), stays under the tools bridge's message cap, past which the `task` server's session would end.
- `answer_room = 3072`: The bytes of a command's answer that aren't its output or its errors: its status line, two fences naming the command (up to 200 characters each), and a cut marker each. Each stream is kept to half of the answer cap less this, so the errors' end is never what the harness cuts, for output that is text (an invalid byte is shown as three).
- `calls_at_once = 16`: The most calls one session runs at once; one past it waits for one to end.
- `background_roomy = 4` and `background_free = 1073741824`: Past this many background commands at once, another starts only while the machine has this much memory free, however many the agent's specification allows: each is a process and its sandbox. A machine that doesn't say what's free holds to the specification alone.
- `command_max = 1048576`: The most bytes of a call's command: a guard on what the model writes, not a limit a command meets.
- `shell = "sh"`: The shell a command runs in, as `<shell> -c <command>`: a call is offered only where the programs a command may start name it (by name, or a path ending in it) or allow any.
- `drain_ms = 1000`: How long a command's output is waited for once it exited, in milliseconds: a program it left running in the background may hold it open.
- `stop_wait_ms = 10000`: How long `stop` waits for a background command's supervisor to record its end, in milliseconds.
- `settle_ms = 500`: How long a background start waits to see whether its command ended at once, in milliseconds: one the sandbox refused, or that failed before doing anything, is answered with its ending, never as running.
- `tick_ms = 50`: How often a background command's supervisor looks at its command, a stop asked, and the signals it was sent, in milliseconds.
- `gone_secs = 300`: How long a background command's folder may be gone before the command, which nobody could list or stop, is ended, in seconds: a network drive comes back a while after the machine wakes, and lost work costs more than a command left running.
- `tell_for_secs = 600`: How long a sweep keeps trying to tell of a background command's end while the agent's way in isn't there, and its supervisor to save it on a full disk, in seconds.
- `tell_answer_secs = 600`: How long the one who tells of a background command's end waits for the agent's bridge to answer, which it does once the agent's turn on that ending is done, in seconds: a refusal is answered at once, and one that comes later is still read.

<!-- inventory:tool-limits:run:end -->

<!-- tool:where -->
## Where Run Works

Run works in Link Harness, on Linux and macOS. Other harnesses bring a
shell of their own, so Local Link gives them none.

<!-- tool:keeps -->
## What Run Keeps

Run keeps each background command's record in
`~/.lnk/data/agents/<name>/run/` and its output in the files folder's
`background/<id>.out`, removed a day after the command ended and the
agent was told. Package caches go in `~/.lnk/data/agents/<name>/caches/`.
[Agent Files](../../../../../../agent/docs/agents/state/files.md#memory-and-tools)
lists each.

<!-- docs-tree:start -->

## Docs

### Pages

- [Run Scripts](scripts.md): Give your agent Python or JavaScript, the two languages models write best, and it edits many files at once, works out sums and statistics, and queries tables, in a sandbox that reaches only what you grant

### References

- [Run Tool Functions](functions.md): Every function the `run-tool` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them

### More

- [Developing](more/developing.md): `lnk-run-tool` is Link Run: an MCP server over stdio that runs an agent's shell commands, each call in a sandbox of its own
- [Decisions](more/decisions.md): Why each `run` call gets a sandbox of its own, which programs it offers, and how a command runs in the background
- [Troubleshooting](troubleshooting.md): What to do when your agent can't run a program, reach a host, or keep a command running

<!-- docs-tree:end -->
