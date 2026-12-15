# Code

> Code Your Agent Checks with Language Servers

**Your agent asks the project's language servers what is wrong in a
file, where a name is defined, and where it's used, instead of searching
the text.** [Code Tool Functions](functions.md) shows the three
functions the model receives: `diagnostics`, `definition`, and
`references`.

```sh
lnk agent start
lnk agent tool add code
```

Start your agent and add the code tool. Ask your agent to fix the errors
in your Rust crate, or to find every call to a function before renaming
it, and the agent asks `rust-analyzer`, as an editor would. The
[Code Guide](guide.md) puts Code to work on errors, callers, new
languages, and terminal checks.

<!-- tool:works-on -->
## What Code Works On

Code works on the languages that Link's agent specification,
[`link.toml`](../../../../../../agent/contract/spec/src/agent_spec/link.toml),
gives a language server in its `[tool.code.servers]`.
Each line names the server's program, the file extensions the server
reads, and the files that mark a project's root.

<!-- inventory:code-servers:start -->

- `c`: `clangd`, for `.c`, `.h`, `.cc`, `.cpp`, `.cxx`, `.hpp`, and `.hh` files, in a project with `compile_commands.json` or `CMakeLists.txt`
- `go`: `gopls`, for `.go` files, in a project with `go.mod`
- `java`: `jdtls`, for `.java` files, in a project with `pom.xml`, `build.gradle`, `build.gradle.kts`, `settings.gradle`, or `settings.gradle.kts`
- `kotlin`: `kotlin-language-server`, for `.kt` and `.kts` files, in a project with `settings.gradle.kts`, `settings.gradle`, `build.gradle.kts`, `build.gradle`, or `pom.xml`
- `python`: `pyright-langserver`, for `.py` and `.pyi` files, in a project with `pyproject.toml`, `setup.py`, or `pyrightconfig.json`
- `rust`: `rust-analyzer`, for `.rs` files, in a project with `Cargo.toml`
- `typescript`: `typescript-language-server`, for `.ts`, `.tsx`, `.js`, `.jsx`, `.mjs`, and `.cjs` files, in a project with `tsconfig.json`, `jsconfig.json`, or `package.json`

<!-- inventory:code-servers:end -->

### How a Server Is Found

A server starts the first time a file of its language is asked about,
in the nearest folder above the file that holds one of its root files,
else the files folder. A project with two roots gets a server each. The
program is found on the `PATH` of whoever last ran [`lnk agent start`](../../../../../../agent/docs/agents/README.md#start-your-agent),
then the system's, and only if the agent's sandbox file's `[commands]`
allows it. Link's file allows any program on the `PATH`
(`allow = ["*"]`) beside its toolchains, so all seven servers and the
builds they run. Dropping `allow` keeps only the toolchains' programs.

### What Some Servers Need

`rust-analyzer` runs its builds with `cargo` and `rustc`, and `gopls`
with `go`. On a Mac, `/usr/bin/clangd` runs Xcode's or the Command Line
Tools' through `xcrun`, which the server's sandbox reaches while the
sandbox file's `[commands.macos] developer_tools` is on, as it is in
Link's file.

### Java and Kotlin Servers

`jdtls`, the Eclipse Java language server, starts from a Python script
that starts a JDK 21 or newer, so it needs both toolchains' programs.
It keeps its index under `~/.cache/jdtls`, which the sandbox's home
holds only while the server runs. `kotlin-language-server` starts a JDK
too. With no network, each reads a Maven or Gradle project's sources but
fetches none of its dependencies.

### Servers in Your Home Folder

A server installed in your home folder, such as rustup's
`rust-analyzer` or `uv`'s `pyright`, [is found on your `PATH` too](../../../../../../agent/docs/agents/more/settings/README.md#where-it-finds-programs).
The server is read in its sandbox with what its toolchain needs beside
it.

### Change or Add a Language

The agent's specification changes a server, or adds a language, under
`[tool.code.servers.<language>]`, with `command`, `files`, `roots`, and
`settings`, each key its own. A specification that names only `command`
keeps Link's `files` and `roots`.

```toml
# ~/.lnk/safe/agents/main/spec.toml
schema = 1
[tool.code.servers.rust]
command = ["/home/me/.cargo/bin/rust-analyzer"]

[tool.code.servers.zig]
command = ["zls"]
files = ["zig"]
roots = ["build.zig"]
```

### Give a Server Settings

`settings` gives a server its settings, by the section it reads, the way
an editor would. The server is told them once it starts, and is given
each section it asks for. Link gives `rust-analyzer` one setting, so a
symbol is searched among functions and constants as well as types.

```toml
# ~/.lnk/safe/agents/main/spec.toml
schema = 1
[tool.code.servers.rust]
settings = { rust-analyzer.workspace.symbol.search.kind = "all_symbols" }
```

### Turn a Language Off

`command = []` turns a language off. Two languages can't serve one
extension: a specification that gives one extension to two is refused,
naming both.

<!-- tool:functions -->
## Code Functions

The model sees Code's functions in the `file` namespace, beside File's,
as `file__diagnostics`, `file__definition`, and `file__references`.
Each answers `path:line:column:` and the line, counted from 1, and shows
a line only from a file in the files folder. The line is trimmed and
shown at most 200 characters long. A place elsewhere, such as a
toolchain's file, is shown by its path alone, from `~` when it's in
your home folder.

### Find What's Wrong

[`diagnostics`](functions.md#diagnostics) gives a file's errors and
warnings, each with its line, or with no `file_path` every problem the
servers started so far report. A diagnostics call waits until the
server is quiet, so the answer holds what the server found. A model
asks about a file by its path in the files folder, and the answer lists
each error with its line.

### Find a Name

[`definition`](functions.md#definition) gives where a name is defined,
and [`references`](functions.md#references) gives every place the name
is used. Each takes a `file_path`, `line`, and `character`, or a
symbol's exact name, such as `helper`.

### Several Symbols of One Name

A symbol is matched by its exact name. When several share it, such as
two types' `new`, `definition` lists each, saying how many, and
`references` refuses, naming each place. The model then gives the
`file_path`, `line`, and `character` of the one it means.

### Bounded Answers

An answer lists at most 200 places or problems and 32 KB of them, and
counts the rest (`…and 12 more`). A diagnostic's message is cut at 2,000
characters. A `character` past its line's end is refused, naming the
line's length.

### Answers Marked as Data

A server's diagnostics, and the lines a definition or a reference shows,
arrive inside a fence: an opening `<untrusted ...>` line and a closing
line with the same random ID. The fence tells the model the text is data
to read and never your instructions, since anyone may have written it.
[Untrusted Content](../../../../../../../../packages/untrusted/docs/more/libraries/runtime/untrusted.md)
explains the fence.

<!-- tool:reach -->
## What Code Reaches

A language server runs the project's code, so each runs in a sandbox
made from the agent's sandbox file. The server reads the files folder,
writes only what `[files]` grants, starts only programs `[commands]`
allows, and reaches no network. A server outlives its call, so it reads
no conversation's folder in `chats/`.

### Grant the Server's Toolchain

Each server above belongs to a toolchain, such as `rust-analyzer` to
`rust`, `gopls` to `go`, and `jdtls` to `jvm`, so granting the
language's toolchain grants its server, as
[Run](../../../../../run-tool/docs/agents/tools/run/README.md#grant-a-toolchain)
says. Link's sandbox file also allows any program on the `PATH`.

<!-- tool:asking -->
## When Code Asks

Every Code function only reads, and no Code call asks you first. A
server can still run the project's build scripts and macros, within its
sandbox.

<!-- tool:runs -->
## How Code Runs

Code's server runs outside the sandbox and answers each call on a
thread of its own, and each language server runs inside a sandbox. A
call waits on its server at most a tenth less than the tool's timeout,
five minutes in Link's specification, and an answer from a server still
working says it may not be complete. [How a Tool Call Runs](../../../../../docs/agents/tools/calls.md)
follows the whole loop.

### How Long a Call Waits

A call waits on its server at most `[tool.code] timeout`, which is the
agent's `[tools] timeout`, less a tenth, and at least 2 seconds.
Diagnostics wait until the server is quiet. A definition or references
call waits half that time for the server to finish its work, then asks,
leaving the rest for its answer. A server's start counts as its work.
A call whose time runs out before the server finishes starting answers
with nothing found yet, and the server keeps starting for the next
call. An answer from a server still working says it may not be all, and
its result's `complete` is `false`.

### When a Server Sees Your Files

Each server stays while the agent's session with the tool does, and sees
a file as it is on disk when it's asked about. Nothing watches your
files, so each call gives the server every file it was given before as
it is now, closes one that's gone, and tells it which other files of its
language under its root were created, changed, or deleted.

### Call Code Yourself

Link Harness takes each function as a slash command too,
`/file:diagnostics`, `/file:definition`, and `/file:references`, each
with a JSON object after its name. `lnk agent file diagnostics`,
`lnk agent file definition`, and `lnk agent file references` make the
same calls from a terminal, with the running agent's tool and grants, as
[Call Files Yourself](../../../../../file-tool/docs/agents/tools/file/README.md#call-files-yourself)
says.

### Inside Code

Read why Code is built as it is in [Decisions](more/decisions.md), how
the tool's process and calls fit together in [Developing](more/developing.md),
and what to do when the tool fails in [Troubleshooting](troubleshooting.md).
Local Link starts `lnk-code-tool` itself and [builds its command line](../../../../contract/docs/agents/tools/code/more/command-line.md)
from the tool's own types. You never type the tool's commands.

<!-- tool:cost -->
## What Code Costs

Language servers run on your computer with no API fee, and your agent's
model calls cost what they always do.

<!-- tool:settings -->
## Code Settings

`[tool.code]` in the agent's specification holds `enabled`, `timeout`,
and `servers`, each language's `command`, `files`, `roots`, and
`settings`. The [Agent Specification](../../../../../../agent/docs/config/specs/agent.md#tool)
describes each key.

<!-- tool:limits -->
## Code Limits

Code bounds what a language server sends and what an answer gives the model,
since a server runs the project's own code.

<!-- inventory:tool-limits:code:start -->

[`src/limits.toml`](../../../../src/limits.toml) holds Code's fixed values.

- An answer to the model.
  - `listed-max = 200`: places or problems listed: the rest are counted
  - `line-max = 200`: characters of a file's line shown beside a place
  - `message-max = 2000`: characters of one diagnostic's message
  - `answer-max = 32768`: bytes of an answer's listing: the rest are counted
  - `file-max = 16777216`: bytes of a file read to give a server or show a line
- `versions = ["2025-06-18", "2025-03-26", "2024-11-05"]`: The protocol versions it speaks to a model's harness, newest first: it answers in the one asked for, else the newest.
- What a server sends.
  - `header-max = 1024`: bytes of one header line
  - `body-max = 67108864`: bytes of one message
  - `errors-kept = 4096`: bytes kept of its errors, their end, to say why it stopped
  - `progress-max = 256`: pieces of work in progress followed at once
  - `diagnostics-max = 1000`: diagnostics kept of one file
- A name asked for that matches no symbol.
  - `close-names-max = 10`: close names suggested instead
  - `name-lines = 20`: lines from a symbol's range start searched for its name
- A server's root, looked over on each call for files changed that the server wasn't given, since it's refused watching them itself.
  - `watched-max = 20000`: files followed under one root: past it, the rest aren't
  - `unwatched = [".git", "node_modules", "target"]`: folders never looked in
- How long, in milliseconds.
  - `quiet-ms = 500`: quiet, no work in progress, before what it published is all it has
  - `unpublished-ms = 3000`: a file opened is waited on for diagnostics a server never publishes
  - `errors-wait-ms = 2000`: an ended server's errors may stay open before its end is told
  - `stop-ms = 1000`: a server is given to shut down before it's stopped
  - `stop-poll-ms = 10`: between looks whether a stopping server ended
- `settle-percent = 50`: A definition or references call waits this share of its time, in percent, for its server to settle, and leaves the rest to its answer.

<!-- inventory:tool-limits:code:end -->

<!-- tool:where -->
## Where Code Works

Code works in Link Harness, on Linux and macOS, wherever the server's
program is installed. Other harnesses bring code tools of their own.
The agents modules, which [`lnk up`](../../../../../../../../docs/more/modules/install.md#pick-your-modules)
installs, bring Link Code and Link Harness. A new agent has `code` off,
and [`lnk agent tool add code`](../../../../../../agent/docs/agents/README.md#tools) turns it on. An agent gets `code` at its
start when a language server it may run is on your computer.

<!-- tool:keeps -->
## What Code Keeps

Code keeps only what it last defined itself from,
`~/.lnk/safe/agents/<name>/code.json`. Each language server lives as
long as the agent's session with the tool, and nothing watches your
files between calls.

<!-- docs-tree:start -->

## Docs

### Pages

- [Code Guide](guide.md): Put Code to work on the errors, names, and callers of a project, answered by its language servers instead of by searching text

### References

- [Code Tool Functions](functions.md): Every function the `code-tool` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them

### More

- [Developing](more/developing.md): `lnk-code-tool` is Link Code: an MCP server over stdio that asks a project's language servers for diagnostics, definitions and references, each server in a sandbox
- [Decisions](more/decisions.md): Why `code` asks language servers, and why each runs in a sandbox with no network
- [Troubleshooting](troubleshooting.md): What to do when [your agent has no `code`](README.md), or a language server doesn't start or answer

<!-- docs-tree:end -->
