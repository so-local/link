# Files

> Files Your Agent Reads, Writes, and Edits

**Your agent reads, writes, edits, and finds the files in the agent's
files folder, as the agent's sandbox file allows.** [File Tool Functions](functions.md)
shows the five functions the model receives, `read`, `write`, `edit`,
`glob`, and `grep`, each named and shaped as Claude Code's own.

```sh
lnk agent start
lnk agent tool add file
```

Start your agent and add the file tool, then approve the folders it may
write if the agent's sandbox file doesn't grant them yet. Ask your agent
to "add tomatoes to my garden list", and the model reads
`work/garden.md`, edits the line, and answers with what changed. The
[Files Guide](guide.md) puts File to work on logs, drafts, repositories,
and skills.

<!-- tool:works-on -->
## What Files Works On

File works on paths in the agent's files folder, such as
`work/garden.md`, and on the agent's own `instructions/` and `skills/`.
File reads and writes text files up to 4 MiB, and reads PNG, JPEG, GIF,
and WebP images and PDFs up to 2 MiB whole. On a team, the team's
shared folder is at `teams/<team>/`.

<!-- tool:functions -->
## Files Functions

The model sees each function in the `file` namespace, as `file__read`,
`file__edit`, and so on, and each takes a path in the files folder.
The names and arguments are Claude Code's Read, Write, Edit, Glob, and
Grep, the file tools current models are trained on, so a model calls
them as it already knows how. Each function below links its entry on
the Functions page.

### Read a File

[`read`](functions.md#read) gives a text file at most 24 KB a call,
each line after its number and an arrow, from line `offset` for at most
`limit` lines, and says where it stopped so the next call reads on. A
model quotes a line by its number, as in `     1→tomatoes`, and gives
`edit` the text without it. A PNG, JPEG, GIF, or WebP image or a PDF of
at most 2 MiB comes whole, as MCP's image or resource content, so a
model that reads images sees it. A larger one is refused, since a
model's provider may refuse it too.

#### Text That Isn't UTF-8

A text file that isn't UTF-8, such as a page saved by an older program,
is read as windows-1252, the encoding most text was written in before
UTF-8, and its first line says so. `grep` searches it the same way. A
file holding bytes no text file does, such as a NUL, isn't text.

### Write a File

[`write`](functions.md#write) writes a file whole from `file_path` and
its `content`, making the file and its folders. The answer shows the
change as a unified diff, as `git diff` would, so your agent sees what
it changed. A diff over 16 KB, or of a file that wasn't text, is left
out. The answer then says `diff_cut` and gives the new text's SHA-256.

### Edit a File

[`edit`](functions.md#edit) replaces `old_string`, given exactly as the
file holds it, with `new_string`, found once, or every time with
`replace_all`. The model gives the text without the line numbers a read
shows, and the answer shows the change as a diff.

### Find Files by Name

[`glob`](functions.md#glob) finds files by a glob `pattern` of their
name, in any case, such as `*.py`. A pattern holding `/` matches the
path below the folder `glob` looks in, such as `tests/**/test_*.py`,
where `**/` is any folders or none. The answer is a plain list, one
path a line, as Claude Code's Glob gives it.

### Find Lines in Files

[`grep`](functions.md#grep) finds a regular expression `pattern`, such
as `fn \w+\(`, in the files its `glob` names when given one, and `(?i)`
at its start matches any case. `output_mode` asks for the files that
hold a match, `files_with_matches`, which is the default, each matching
line as `path:line:text`, `content`, or each file's count as
`path:count`, `count`.

### What a Search Passes Over

`glob` and `grep` pass over hidden files and what a folder's
`.gitignore` names, and `grep` also passes over files over 1 MiB and
files that aren't text. With no `path`, each looks in the files folder,
never in the agent's own folder. A last line in brackets says what was
passed over and why a search stopped early.

### Answers Marked as Data

What `read`, `glob`, and `grep` give, and a change's diff, arrives
inside a fence: an opening `<untrusted ...>` line and a closing line
with the same random ID. The fence tells the model the text is data to
read and never your instructions, since anyone may have written the
text. An image or a PDF comes after a fenced line of its own.
[Untrusted Content](../../../../../../../../packages/untrusted/docs/more/libraries/runtime/untrusted.md)
explains the fence.

<!-- tool:reach -->
## What Files Reaches

A read reaches the files folder, the agent's own `instructions/` and
`skills/`, and only the current conversation's folder of `chats/`. A
write reaches only the folders `[files] write` names in the agent's
sandbox file. File never writes `chats/`, and never writes `.git`,
`.envrc`, `.vscode`, or `.idea` at any depth.

### Widen What Files Writes

The agent's sandbox file names the folders File writes. Link's own
grants `work/`, `instructions/`, and `skills/`, so an agent changes its
standing instructions and skills when asked. Adding File proposes the
grant it needs and saves it only once you confirm. In this sandbox file
the agent may add skills, and with `instructions` only read, neither the
agent nor its memory may change its instructions.

```toml
# ~/Link/Safe/Agents/main/sandbox.toml
schema = 1
[files]
write = ["skills", "work"]
read = ["instructions", "chats"]
```

```sh
lnk agent start --sandbox sandbox.toml
```

### Whole Files Folder

`write = ["."]` is the whole files folder, its Home. An agent whose
files folder is a repository, as [`lnk agent start --run.files <repo>`](../../../../../../agent/docs/agents/README.md#start-your-agent)
makes it, then changes any file of the repository. The agent's
`instructions/`, `skills/`, and `chats/` are in its own folder beside
Home, `~/Link/Agents/<agent>/agent`, named as Home's folders are. Beside
`.`, `"instructions"` or `"skills"` lets the agent change those.

### Only the Conversation's Own Chat

Of `chats/`, each conversation reads only its own folder, as
`chats/telegram-42/`, never another conversation's. A stranger's
conversation, such as a webhook's, reads none, and neither does a call
whose harness doesn't say which conversation made the call.

### Dot Files a Person's Tools Run

File never writes `.git`, `.envrc`, `.vscode`, or `.idea`, at any depth
and in any case of their letters. Git, direnv, and editors run what's in
them as you, outside any sandbox, so a write there is refused before
anything is made on the way.
[The sandbox keeps them read only too](../../../../../../../security/sandbox/confine/docs/tooling/sandbox/wall/README.md#what-runs-outside-from-a-project),
but in a folder whose dot files the agent's sandbox file grants
(`write_dot_files`), where its `run` writes them anyway and File's own
refusal holds.

### Team Folders

On a [team](../../../../../../agent/docs/agents/team/README.md#make-a-team),
the agent's paths reach the team's shared folder at `teams/<team>/`, as
`teams/research/drafts/report.md`. File reads and writes only the
folders of it the sandbox file's `[teams.<team>]` grants, which
[`lnk agent team add`](../../../../../../agent/docs/agents/team/README.md#manage-members)
writes.

```sh
lnk agent team add research --member writer --write drafts --read sources
```

<!-- tool:asking -->
## When Files Asks

`read`, `glob`, and `grep` only read, and `write` and `edit` change
files. No File call asks you first, since the sandbox file's `[files]`
already decides what each may touch, and a call outside those folders
is refused rather than asked about.

<!-- tool:runs -->
## How Files Runs

File's server runs outside the sandbox and touches no file itself. At a
session's first call the server starts one sandboxed `apply` process
from the agent's sandbox file, with no network, and hands it each call
as a line, so a session's calls run one at a time, in the order they
arrived. [How a Tool Call Runs](../../../../../docs/agents/tools/calls.md)
follows the whole loop.

### Stale Files Refused

A write or an edit of a file the session read or wrote is refused when
the file changed since, by you or by another of the agent's
conversations, even where the text an edit replaces is still there. The
model then reads the file again and retries. An `edit` is also refused
if the file changes before the new text is in place. A write of a file
the session never read replaces what's there.

### What Files Tells the Model

At the start of each session File tells the model that paths are
relative to the files folder, which folders it may write, and which
teams' folders it reaches and how. These come from the same grants the
sandbox holds to, so the model never has to guess an absolute path.

### Links, Sizes, and Pipes

File never follows a link, and an `edit` that would make a file larger
than 4 MiB is refused before it's made. A pipe is never read or waited
on. A write reaches the disk before it replaces the file, keeps the
file's mode, and never keeps a setuid, setgid, or sticky bit.

### Call Files Yourself

Link Harness takes each function as a slash command too, `/file:read`,
`/file:write`, `/file:edit`, `/file:glob`, and `/file:grep`, each with
a JSON object after its name, as `/file:read {"file_path":"work/garden.md"}`.
`lnk agent file read`, `lnk agent file write`, `lnk agent file edit`,
`lnk agent file glob`, and `lnk agent file grep` make the same calls
from a terminal, with the running agent's tool and grants. Each reads
its JSON arguments from `--request <file>`, or from standard input
without it, and takes `--agent work` for another agent and `--json`
for output a program reads.

### Inside Files

Read why Files is built as it is in [Decisions](more/decisions.md), how
the tool's process and calls fit together in [Developing](more/developing.md),
its guarantees and gaps in [Agents Security](../../../../../../agent/docs/agents/tools/use/security.md#run-and-file),
and what to do when the tool fails in [Troubleshooting](troubleshooting.md).
Local Link starts `lnk-file-tool` itself and [builds its command line](../../../../contract/docs/agents/tools/file/more/command-line.md)
from the tool's own types. You never type the tool's commands.

<!-- tool:cost -->
## What Files Costs

File runs on your computer and costs nothing beyond the model calls
your agent makes anyway.

<!-- tool:settings -->
## Files Settings

Link's defaults keep File off, and every readymade agent turns it on.
[`lnk agent tool remove file`](../../../../../../agent/docs/agents/README.md#tools)
turns it off again. `[tool.file]` in the agent's specification holds
`enabled`, `find`, which leaves out `glob` and `grep` when false, and
`diffs`, which leaves out each change's diff when false. What a setting
leaves out isn't listed to the model, and the answers then carry no
diff. The [Agent Specification](../../../../../../agent/docs/config/specs/agent.md#tool)
describes each key.

<!-- tool:limits -->
## Files Limits

Files bounds each read, write, and search, so an answer stays within what a
harness keeps.

<!-- inventory:tool-limits:file:start -->

[`src/limits.toml`](../../../../src/limits.toml) holds Files's fixed values.

- `media_max = 2097152`: The largest image or PDF `read` gives whole, in bytes: within what models' providers take of one, as base64.
- `find_time_max_ms = 10000`: The longest a `glob` or `grep` looks, in milliseconds: past it, it answers with what it found and says it stopped.
- `ignore_file_max = 65536`: The largest `.gitignore` `glob` and `grep` keep to, in bytes.
- `escaped_max = 6`: The most bytes JSON escapes one byte of a string to (`\u0000`), which sizes the most a call and its answer take between the server and its sandbox.
- `file_max = 4194304`: The largest file it reads or writes, in bytes: a text file an agent works on, not a dump.
- `read_max = 24576`: The most of a file one `read` gives, in bytes, whole lines: well within what a harness keeps of an answer (Link's 32 KB), so nothing is cut unsaid; `offset` reads on.
- `found_max = 100` and `line_max = 200`: The most files `glob` or lines `grep` gives, and the most of each line, in bytes.
- `files_max = 10000` and `searched_max = 1048576`: The most files and folders a `glob` or `grep` looks at, and the largest file it reads, in bytes.
- `pattern_max = 1048576`: The most a `glob` or `grep` pattern compiles to, in bytes: a hostile one is refused, never let take the tool's memory.
- `diff_max = 16384`: The longest diff a `write` or `edit` answers with, in bytes: past it, the answer says it's cut and gives the new text's SHA-256, so it stays well within what a harness keeps of an answer (Link's 32 KB).
- `number_width = 6` and `number_mark = "→"`: How `read` numbers each line it gives, as Claude Code's Read does: the line's number right-aligned in at least this many columns, then the mark, then the line (`     1→fn main() {`).

<!-- inventory:tool-limits:file:end -->

<!-- tool:where -->
## Where Files Works

File works wherever Link Harness runs, on Linux and macOS, since other
harnesses bring a file editor of their own. File also works where the
files folder is kept in a bucket rather than on the machine that runs
the agent.

### Home in a Bucket

On a cloud that runs agents only while they answer, the files folder
can live in a bucket. The same five functions then reach it through the
files bridge, a program outside the sandbox that reaches the bucket and
nothing else, each call proved as your agent. The paths, the folders
`[files]` lets File write, and the sizes are the same, held by the same
check. A bucket holds no hidden files, so there are none to read,
write, or skip.

### Instructions and Skills in a Bucket

Such a cloud keeps the agent's `instructions/` and `skills/` in its
store, apart from Home, so File reaches them through the storage bridge
instead. The storage bridge is the program outside the sandbox that
already keeps the agent's conversations. A `glob` or `grep` finds them
when its `path` names one, as `skills`, and with no `path` looks in
Home alone. Teams' folders are at `teams/<team>/` as on a machine, and
another account's team at `teams/<account>/<team>/`.

### Changes and Pages in a Bucket

A `write` names the version this session last read or wrote and refuses
a changed file. Of a file the session never saw, it reads the current
version first, or asks that a new file still be absent. An `edit`
conditions its commit on the text it read, so a change between the read
and the commit is refused. A `read` from a later `offset` pages the text
read from the first line, so all pages are of one version and the
bucket is read once for them.

<!-- tool:keeps -->
## What Files Keeps

File keeps no state of its own beyond what it last defined itself from,
`~/.lnk/safe/agents/<name>/file.json`. Each file's version lives in
the session's memory and ends with the session, as
[Agent Files](../../../../../../agent/docs/agents/state/files.md#memory-and-tools)
lists.

<!-- docs-tree:start -->

## Docs

### Pages

- [Files Guide](guide.md): Put File to work on the notes, logs, drafts, and code your agent keeps for you

### References

- [File Tool Functions](functions.md): Every function the `file-tool` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them

### More

- [Developing](more/developing.md): `lnk-file-tool` is Link File: an MCP server over stdio that reads and writes an agent's files, its calls in a sandbox
- [Decisions](more/decisions.md): Why `file`'s calls are Claude Code's, why it keeps to `[files]` before its sandbox does, what it narrows per call, and how it works through a files bridge and in a bucket
- [Troubleshooting](troubleshooting.md): What to do when your agent can't write or read one of its files

<!-- docs-tree:end -->
