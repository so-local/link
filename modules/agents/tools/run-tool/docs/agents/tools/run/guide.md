# Run Guide

Run lets your agent build, test, script, and commit in your files folder, each command in a sandbox of its own. Five uses show how to put it to work.

## Build and Test a Project

You have a repository, and you want your agent to change it and prove the change with the project's own builds and tests. [Vibe Coder](../../../../../../../../agents/docs/agents/readymade/vibe-coder.md) is the readymade agent for this, and Run is how it builds and tests.

```sh
lnk agent start --agent vibe-coder --run.files ~/code/app
```

### What to Ask

Ask `Fix the failing date parsing test and run the whole suite`. Your agent calls [`command`](functions.md#command) with the test command, reads the exit status and the end of the errors, edits the code, and runs the command again. The sandbox must grant the project's toolchain, such as `rust`, `node`, or `go`, as [What Run Works On](README.md#what-run-works-on) lists.

### Get the Most Out of It

Give builds room to finish. A call stops at its `timeout`, two minutes in Link's settings, and [Command Time and Output](README.md#command-time-and-output) shows how to raise it. Package caches stay between calls, so a second build starts faster than the first.

## Run Long Jobs in the Background

A full test suite, a large download, or a dev server outlasts one turn, and you don't want to wait on it. Your agent starts the command and goes on with your conversation.

### What to Ask

Ask `Run the tests in the background and tell me how they went`. Your agent calls `command` with `run_in_background`, as [Commands in the Background](README.md#commands-in-the-background) describes, and the call answers at once with the command's ID. When the command ends, your agent is told how, with the end of its output, and answers in your chat.

### Check on a Job

Ask for a progress check at any time. Your agent calls [`list`](functions.md#list) to see each command's state, [`read`](functions.md#read) for its output so far, and [`stop`](functions.md#stop) to end one early, as [Follow a Background Command](README.md#follow-a-background-command) explains.

### Get the Most Out of It

Start a server and its tests in one command, as `server & tests`, since ports belong to each command's own sandbox. A background command ends when your agent stops, so [Background Command Lifetime](README.md#background-command-lifetime) says what to expect after a restart.

## Compute and Transform With Scripts

You want an answer worked out or many files changed at once. Your agent writes a short script and runs it, rather than editing each file by hand.

### What to Ask

Ask `Rename Acme to Northwind in every note, but not in Acme's own folder`, or `Give me the median order in work/sales.csv`. Your agent writes a few lines of Python or JavaScript, runs them through `command`, and reports what changed. [Run Scripts](scripts.md) shows which libraries help, how to install them, and which toolchains to grant.

### Set It Up

Grant `python` or `node` first. Your agent's sandbox needs the shell as well, so keep `shell` in the list.

```sh
lnk agent permission add --commands.toolchains python
```

### Get the Most Out of It

Scripts reach what your agent's sandbox reaches. Narrow `[internet] hosts` to the sites your agent needs before you grant a language, as [Narrow Your Agent's Internet](scripts.md#narrow-your-agents-internet) advises.

## Commit Work With Git

You want your agent to keep its changes in version control, a commit for each step. Git is a toolchain, and Run starts it like any other program.

### What to Ask

Ask `Commit this change on a branch of its own with a message in the repository's style`. Your agent runs `git status`, `git add`, and `git commit` through `command`, and reports the commit hashes. Grant the `git` toolchain, which also lets git run `ssh` for a remote.

### Get the Most Out of It

Pushing needs a host. Add the remote's host to `[internet]` only when you want your agent to push, since a sandbox with no host cannot reach a remote. Vibe Coder leaves every push to you.

## Limit What Commands Can Do

You want your agent's commands to touch only what a task needs. The sandbox file holds that, and Run adds nothing beyond it.

### What to Set

Grant the toolchains the task needs, and name one-off programs in `[commands] allow`, as [Programs Outside a Toolchain](README.md#programs-outside-a-toolchain) shows. Name the folders your agent may write in `[files]`, and the hosts it may reach in `[internet]`, as [What Run Reaches](README.md#what-run-reaches) describes. Anything left out is refused by the kernel, so a program outside the list simply fails.

### Get the Most Out of It

When a command fails with a refusal, [Troubleshooting](troubleshooting.md) names the cause. A command that your agent cannot start at all usually means the shell is missing from `[commands]`, as [Shell First](README.md#shell-first) explains.
