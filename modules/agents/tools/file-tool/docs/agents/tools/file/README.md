# Files

> Files Your Agent Reads, Writes, and Edits

**Files lets your agent read, write, edit, and find files in the folders you allow.** It runs in Link Harness on Linux and macOS. [File Tool Functions](functions.md) shows the five functions, `read`, `write`, `edit`, `glob`, and `grep`, each named and shaped as Claude Code's own.

```sh
lnk agent start
lnk agent tool add file
```

Adding File asks you to confirm the folders it may write, if the agent's sandbox file doesn't grant them yet. Every readymade agent has File on. Link's own sandbox file lets it write `work/`, `instructions/`, and `skills/`, and [Change What Files Writes](#change-what-files-writes) changes that. [`lnk agent tool remove file`](../../../../../../agent/docs/agents/README.md#tools) takes File away.

<!-- tool:works-on -->
## What Files Works On

File works on paths in the agent's files folder, such as
`work/garden.md`, and on the agent's own `instructions/` and `skills/`.
File reads a text file of any size on this machine by its lines, writes
and edits text files up to 4 MiB, and reads PNG, JPEG, GIF, and WebP
images and PDFs up to 2 MiB whole. On a team, the team's
shared folder is at `teams/<team>/`.

### Keep a Log in Plain Files

Tell [Fitness Coach](../../../../../../../../agents/docs/agents/readymade/fitness-coach.md) `Ran 10 km easy in 58 minutes, felt good`, and it adds a row to `endurance/sessions.csv`, a file you can open, sort, and fix yourself. Later ask `How far did I run this month?`, and it reads the whole log rather than recalling the chat. A `README.md` in the files folder that names each log's file, columns, and units keeps the logs consistent.

### Draft a Document Together

Ask `Draft a one-page proposal in work/proposal.md`, edit the file in your own editor, then ask `Tighten the second section`. The agent replaces only that text. Your edits are safe: a write to a file you changed since the agent read it is [refused](#stale-files-refused), and the agent reads your version first.

### Work in a Whole Repository

Give your agent the [whole files folder](#whole-files-folder), with your repository as that folder, and ask `Where is the date parser, and what calls it?`. It finds files by name and lines by pattern, and reads the matches before it edits. It never writes `.git`, so commits go through Run and a grant of its own.

### Teach Your Agent a Skill

After a good result, ask `Save how you just planned my week as a skill`. The agent writes `skills/plan-week/SKILL.md` and reads it whenever the task comes up again, in every conversation.

### Share Drafts on a Team

[Grant each member](#team-folders) its folders of the team's shared folder. Then ask one agent `Collect three sources on heat pumps in the team's sources folder`, and another `Draft the report from the team's sources`.

### Read a Scan or a PDF

Put the file in the files folder and ask `What's the total on work/receipts/march.pdf?`. A model that reads images sees the whole file, up to 2 MiB. File writes only text, so ask the agent to record what it found in a Markdown or CSV file.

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

#### Large Files

A text file past 4 MiB is read through once for its lines and version,
and only the lines asked for are kept. An agent whose files are kept
off this machine reads files up to 4 MiB, since that store sends each
file whole.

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
`.gitignore` names, and `grep` also passes over files that aren't text. With no `path`, each looks in the files folder,
never in the agent's own folder. A last line in brackets says what was
passed over, why a search stopped early, and how to look in less.

#### Large Files and Projects

A search reads each file on this machine line by line, whatever its
size. A file over 4 MiB is searched after the rest, so it never takes
their time. Files kept off this machine arrive whole, so a search passes
over one past 4 MiB. A search looks at up to a million files and folders, and
10 seconds of work usually stops it first.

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

### Change What Files Writes

Save the folders File may write as `sandbox.toml` in the folder you're in,
then start your agent with that file. This one takes the place of every grant you've
made, so [see them first](../../../../../../agent/docs/tooling/sandbox/permissions/README.md).
Here the agent may write its skills and work, and only read its instructions.

```toml
# sandbox.toml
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

#### Files Named `HEAD`

A file named `HEAD` that names a branch or a commit is refused too. With a
few folders beside it, git takes its folder for a repository, and then runs
what the folder's settings name. File asks for another name, such as
`HEAD.md`. A `HEAD` that holds anything else is written as any file.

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

A write or an edit of a file the conversation read or wrote is refused
when the file changed since, by you or by another of the agent's
conversations, even where the text an edit replaces is still there. The
model then reads the file again and retries. An `edit` is also refused
if the file changes before the new text is in place. A write of a file
the conversation never read replaces what's there. Calls whose harness
names no conversation are held to this together, as one.

### Locked Folders

A write or an edit locks its file's folder while it works, and waits up
to 3 seconds for a lock another program holds. Past that the call is
refused, saying the folder is in use, and nothing is changed. A read
waits for no lock.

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

### Read What a File Says

`lnk agent file read` and `grep` show you the file's text, inside the
marks a model is given, which call it data. [Agents Security](../../../../../../agent/docs/agents/tools/use/security.md#run-and-file)
lists File's guarantees and gaps.

<!-- tool:cost -->
## What Files Costs

File runs on your computer and costs nothing beyond the model calls
your agent makes anyway.

<!-- tool:settings -->
## Files Settings

Link's defaults keep File off. `[tool.file]` in the agent's
specification holds `enabled`, `find`, which leaves out `glob` and
`grep` when false, and `diffs`, which leaves out each change's diff when
false. What a setting leaves out isn't listed to the model, and the
answers then carry no diff. The
[Agent Specification](../../../../../../agent/docs/config/specs/agent.md#tool)
describes each key.

<!-- tool:limits -->
## Files Limits

Files bounds each read, write, and search, so an answer stays within what a
harness keeps.

<!-- inventory:tool-limits:file:start -->

[`src/limits.toml`](../../../../src/limits.toml) holds Files's fixed values.

- `media_max = 2097152`: The largest image or PDF `read` gives whole, in bytes: within what models' providers take of one, as base64.
- `find_time_max_ms = 10000`: The longest a `glob` or `grep` looks, in milliseconds: past it, it answers with what it found and says it stopped.
- `lock_wait_ms = 3000`: The longest a `write` or `edit` waits for its folder's lock, in milliseconds: two changes at once take turns well within it, and a program that keeps the lock is said, never waited on.
- `ignore_file_max = 65536`: The largest `.gitignore` `glob` and `grep` keep to, in bytes.
- `escaped_max = 6`: The most bytes JSON escapes one byte of a string to (`\u0000`), which sizes the most a call and its answer take between the server and its sandbox.
- `file_max = 4194304`: The largest file held whole, in bytes: what it writes and edits. A larger one on this machine is read by its lines, never held whole.
- `read_max = 24576`: The most of a file one `read` gives, in bytes, whole lines: well within what a harness keeps of an answer (Link's 32 KB), so nothing is cut unsaid; `offset` reads on.
- `found_max = 100` and `line_max = 200`: The most files `glob` or lines `grep` gives, and the most of each line, in bytes.
- `files_max = 1000000`, `searched_max = 4194304`, and `line_held_max = 1048576`: The most files and folders a `glob` or `grep` looks at (its time bounds the work first), and the largest file it reads through the files bridge, which sends each whole, in bytes. On this machine a file is read by its lines, whatever its size, a line past `line_held_max` in pieces.
- `reads_max = 3` and `held_max = 4194304`: The most files an agent's `grep`s through the files bridge read at once between them, one fewer than the calls the bridge serves an agent at once (4), so its other calls get through; and the most bytes of them one holds.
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

### Search in Buckets

Each file `grep` searches in a bucket is a round trip, so it reads
up to three at once, shared by all the agent's searches, and gives what
it finds in the order of the paths. When the bridge is busy, it reads one
at a time. A `glob` or `grep` that stops early says its
answer is partial, and how many of the files it was to look at it did,
so your agent can name a smaller folder in `path` and look again.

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

### Fix or Study Files

[Troubleshooting](troubleshooting.md) fixes Files when it fails, and
[Decisions](more/decisions.md) says why it works this way. To work on its code,
read [Developing](more/developing.md) and the [command line](../../../../contract/docs/agents/tools/file/more/command-line.md) Local Link starts it with.

<!-- docs-tree:start -->

## Docs

### References

- [File Tool Functions](functions.md): Every function the `file-tool` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them

### More

- [Developing](more/developing.md): `lnk-file-tool` is Link File: an MCP server over stdio that reads and writes an agent's files, its calls in a sandbox
- [Decisions](more/decisions.md): Why `file`'s calls are Claude Code's, why it keeps to `[files]` before its sandbox does, what it narrows per call, and how it works through a files bridge and in a bucket
- [Troubleshooting](troubleshooting.md): What to do when your agent can't write or read one of its files

<!-- docs-tree:end -->
