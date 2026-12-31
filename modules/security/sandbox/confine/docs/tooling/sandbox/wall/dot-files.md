# Dot Files That Run Outside

A project holds files that your own tools run outside the sandbox, such as
git's hooks. [The sandbox](README.md) keeps them read only at the top of
each folder it writes.

## Which Folders Keep Dot Files

Each folder a sandbox writes keeps them, unless its specification names the
folder (`--files.write_dot_files`, `[files] write_dot_files`). An agent's own
folder and a session's are theirs to write. An agent's files folder is
yours, and keeps them read only.
[`lnk sandbox check`](../../../../../docs/tooling/sandbox/README.md#sandbox)
tries each.

### Folders Every User Writes

A folder the whole machine writes, such as `/tmp`, is no project and keeps
none. It's sticky and open to everyone, and another user's, or where root
runs the sandbox, one of those known by name. Its mode alone never decides,
since a program can change the mode of its own folder.

## Dot Files That Stay Read Only

`.git` stays whole: its settings run on any git command, its hooks on a
commit or a checkout, and a file in it can point git at settings elsewhere.
So do `.envrc`, which direnv runs on `cd`, and `.vscode` and `.idea`, an
editor's tasks, settings and run configurations.

### Folders That Are Repositories

With no `.git` at its top that git can read, git takes a folder for a
repository itself where it holds a `HEAD`, as a bare one does. So where there's none, a program
can't make one: on Linux an empty folder named `HEAD` stands there for the
run, and git goes on past it.

#### One That Already Is

Where the folder is a repository itself, what git reads and runs from it
is read only: `HEAD`, `config`, `config.worktree`, `commondir`, `hooks`, and
`worktrees` and `modules` where they're there. The rest is written, so a
program can push to it.

### Hooks Folders and Included Settings

The hooks folder that git's settings name is read only, and so is each
settings file they include. Git's settings are the project's, yours and the
machine's. In a worktree or a submodule, `.git` is a file, and the
project's settings are those of the repository it names.

### Writes in Other Folders

Each is kept in whichever folder the sandbox writes holds it. Where
`app`'s settings name `../tools/hooks` and the sandbox writes `tools` too,
`tools/hooks` is read only. Naming `app` in `write_dot_files` opens it.

### One You Give by Name

A hooks folder or settings file you give the sandbox to write is
written, and so is a folder inside one. The repository's own `.git/hooks` is
one too. What it writes there runs outside when you next use git, so each
run says so.

### Which Settings Are Read

The machine's are `/etc/gitconfig`, those of Homebrew's git and Apple's, and
the file `GIT_CONFIG_SYSTEM` names. Yours are `~/.gitconfig`,
`~/.config/git/config` and the file `GIT_CONFIG_GLOBAL` names. Each is read
where it's there, since any git may be the one you run.

#### What Stops Nothing, and What Refuses

Those included for some condition only (`includeIf`) are kept
whatever the condition. One that can't be read is said, and stops nothing,
since git stops at it too. Past 4096 files, or 4 MiB in one, the sandbox is
refused, naming the file.

### Settings Behind a Link

Each is kept where it really is, so your `~/.gitconfig` may be a link into
the folder. A link on the way that's in the folder itself could be pointed
elsewhere, so on Linux it refuses the sandbox. A `.git` linked to a
repository kept elsewhere can be a file holding `gitdir: <repository>`
instead, which Git reads the same and the sandbox keeps.

### Repositories Beside `.git` Files

Where `.git` is a file naming a repository in the folder, as `git init
--separate-git-dir` leaves it, that repository is kept whole as `.git` is,
and so is a worktree's main one. Git works there as in any other: it reads,
and commits where the folder's dot files are opened.

### Folders Inside a Repository

A folder granted inside a repository keeps what that repository's settings
name in the folder. Nothing outside the folder is kept, since the sandbox
can't write there.

### Hook Managers

What a hook manager reads there is read only: husky's `.husky`,
`.pre-commit-config.yaml`, lefthook's `lefthook.yml` and its other names,
and `.lefthook`. Where lefthook's settings are there and its second file,
read over them, isn't, `lefthook-local.yml` is held empty, unless you keep that
file by another name. [Any other name lefthook reads that appears is put
aside](#what-is-put-aside-in-your-own-folders). A link there refuses the sandbox on Linux, but for one a
program made while a sandbox ran: that one isn't kept, and each run says so
until you remove it.

#### What a run leaves there

What a program leaves in a folder only ever adds to what the next run keeps.
A link, a file or a folder it made takes the hold off nothing else, whatever
the link leads to.

### `.husky`, and Folders Below the Top

`.husky` is kept whole, since the stubs in `.husky/_` run the scripts
beside them. A hooks folder or included file below the top is read only,
and each folder above it, such as `scripts` for `scripts/hooks`, can't
be renamed or removed, though what else is in it is written. Where one
of those folders isn't there, that one is kept whole instead. Each folder
between one it writes and one you give or hide inside it is held the same way,
where that one isn't there yet too. A file you give to read there may still be
replaced, since the folder it's in is written.

## Missing Dot Files

A hook manager's settings are held only where they're there, and on
Linux [a missing `.envrc` isn't either](../../../../../docs/tooling/sandbox/security/gaps.md#known-gaps).
On macOS, Seatbelt refuses writing each other path, there or not, in any
case of its letters. On Linux, one is made empty for the run, [but in
Link's data folders](#in-links-data-folders).

### Read-Only Mounts on Linux

Each is mounted read only; one that isn't there is made empty for the
run (a folder, or a file for settings) and removed when it ends, and a link in its place refuses the sandbox. A mount can't be
renamed, removed or linked to, and a folder above one below the top is
bound over itself, so `.git`, `.husky` or `scripts` can't be moved aside
and made again. In Link's data folders, one gone by launch is left out.

### Saved Commands

A service's command is saved once and started many times. What's saved is
only what its policy says of each path, and a hidden one by the name you gave.
Each start looks at what's there, once, while no other sandbox starts or ends,
and decides every mount by that: the system's folders, `/etc`, sockets,
placeholders and sweeps. So what you add between two starts is read only from
the next one, and is never put aside.

### Mount Order

Every folder is mounted from the outermost in, so none covers what's read
only or hidden inside it, whatever order you name them in. Before your
program starts, the first program inside looks at each hidden path and
each read-only one, and runs nothing where one is open. It passes over a
path that isn't there, and one in another user's folder that's closed to the
program too.

### One That's Hidden Too

Hiding a dot file that isn't there still makes it empty for the run, and an
empty folder covers it. So a program can't make it at all, where another
hidden path is covered [once it's made](README.md#a-hidden-path-that-isnt-there).

### Placeholder Files

Placeholders are made and removed by name in their folder, opened without
following a link, so another sandbox swapping a folder for a link
meanwhile can't point them elsewhere. Each is [listed](../../../../../docs/tooling/sandbox/files.md#lnksafesandboxesplaceholdersjson-600)
before it's made, so what a killed run left goes with the next.
The folder is held open meanwhile, so they go from a project you move too.

### Owners of Dot Files

A run holds a file of its own locked while it lasts, and a placeholder goes
once no such run holds it. So two containers that share your home leave each
other's in place. A run that waits more than three seconds for another to
be done starting or ending says so, since one paused then stops the rest.

## Closed Folders

A program may close its folder, or one in it on the way to a hooks folder
or to something else it's given or that's hidden from it. The next run opens it to you again
(`u+rx`, and `u+w` where a placeholder goes) before it looks, so nothing
there is taken for missing. A run that's refused opens none, and neither
does [`lnk sandbox check`](../../../../../docs/tooling/sandbox/README.md#sandbox),
which names it. No link is followed on the way.

### One That Stays Closed

One that another user owns can't be opened to you. On Linux the sandbox is
refused then, and names the closed folder, since what's in it can't be
kept. On macOS it starts: each path is refused by name, seen or not.

## In Link's Data Folders

An agent's sandbox lasts as long as the agent, so a placeholder in its
Home, team folder or chats would stay in sight. No person's project is
in `~/Link/Agents` or `~/Link/Teams`, so on Linux nothing is made there.
[The file tool](../../../../../../../agents/tools/file-tool/docs/agents/tools/file/README.md#dot-files-a-persons-tools-run) never writes the names,
and when each run ends, `lnk-sandbox` [keeps what a program made in their
place for the next](#repositories-at-the-top-of-an-agents-folder). What a run
killed outright left is kept as the next one that keeps dot files starts or
ends. One there before the run is read only, and stays. The names and folders
are one list, the contract's `dot_files.toml`.

### Repositories at the Top of an Agent's Folder

An agent starts a project in its `work` folder with `git init` or `git clone
<url> .`, and goes on with it in its next command, history, branches, and
hooks whole. As the first command ends, `.git` moves to `work/.lnk/kept`,
under a name no tool looks for. Each later command mounts it, writable, at
`work/.git`, inside its sandbox alone. So does an `.envrc`, a `.vscode` and an
`.idea`. One that's empty is removed, and so is a link, itself and never what
it leads to.

#### What You See of That Repository

While a command runs you see an empty `.git`, and none after, so your git and
editor run nothing an agent wrote. The command that made it says where it's
kept, and the `git clone --no-local` that copies its history, with none of its
hooks or settings. Run that in a folder of your own, since an agent could
leave a link in its own. A copy, a move or a delete of the
folder takes `.lnk` along.

#### What the Agent Sees of That Repository

`.lnk/kept` is empty in the sandbox. `.git` can't be removed or renamed there,
since it's a mount. Emptied, as `rm -rf .git` leaves it, it's gone when the
command ends. [The `run`
tool](../../../../../../../agents/tools/run-tool/docs/agents/tools/run/README.md)
says so where a command tries.

#### Commands at Once

Every command that starts once it's kept shares it, and none takes it from
another. One that finds a `.git` another is just making reads it, and leaves
it there. One that was running before can't tell who made it, so a long `git
clone` beside it may lose its `.git` halfway. What was cloned is kept.

#### Repository of Yours There

One you make while no command runs is yours: read only to the agent, and shown
in place of the kept one. One you make while any runs can't be told from the
agent's, and is kept as the agent's is. With the folder in `write_dot_files`,
`.git` stays where it's made, and one kept before is copied back by the same
`git clone`.

#### When There's One Already

A second one is never put over the first. It goes to
`~/.lnk/safe/sandboxes/set-aside`, in a folder of its own, and the command says
where. So does one that can't be moved, as when `.lnk` is a link.

### Neighboring Files

Where git's settings name something in a folder that isn't there, such as
`tools/git/hooks`, only that is taken away. The rest of a `tools` the program
made stays.

### What Is Put Aside in Your Own Folders

Lefthook reads the first of its files' names that's there. Where its settings
are there, a new one by any other name, or a new folder of its scripts, would
be read before yours. One that appears while a sandbox runs may be yours or its
program's, and `lnk-sandbox` can't tell. As the run ends it goes to
`~/.lnk/safe/sandboxes/set-aside`, whole, and the run says the `mv -n` that
brings it back, over nothing you made there since.

#### One that can't be copied

Where Link's folder is on another disk, it's copied there. One that can't be
copied whole stays beside where it was, under a name no hook manager reads
(`lefthook-local.yml.set-aside-1`), and the run says that name.

#### Two runs at once

A run that starts while another is on the folder can't tell what's there from
what the other's program made. It keeps that read only, and leaves it to the
other, which puts it aside as it ends.

### What Can't Be Removed

A folder the program closed is given back to you first, so closing it
keeps nothing there. What still can't be removed is named as the run
ends, and the next run tries it again, only while it's the same one: what
you make there yourself since is yours.

### Until a Run Ends

A program can keep one there while its run lasts: a `run` call, a
background command, or a tool in the agent's sandbox until the agent
stops. Git or an editor used there meanwhile [runs what it wrote](../../../../../docs/tooling/sandbox/security/gaps.md#links-data-folders-on-linux).
