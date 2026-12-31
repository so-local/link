# Vibe Coder

**Vibe Coder is a readymade coding agent for one repository.** Vibe Coder explores, plans, tests, reviews, and commits its own changes. Vibe Coder works in Rust, Python, TypeScript, Go, Java and Kotlin, or C and C++, and pushes each finished branch with a draft pull request.

## Who Vibe Coder Is For

Vibe Coder is for anyone who describes a change in plain words and wants
it built, from a developer to someone who doesn't read code. Vibe Coder
takes each request to a reviewed commit on a branch, with the tests to
prove it, so the code is checked even when you don't read it. It reads the
repository's own `AGENTS.md`, `CLAUDE.md`, `CONTRIBUTING.md`, or
`README.md` first and follows that guide over its own instructions. A
request for a plan, a review, or an audit alone gets that result, with
nothing implemented or committed.

## Start Vibe Coder in a Repository

**Five steps take Vibe Coder from nothing to pull requests you start from
your phone.** [Run Vibe Coder on a Google Cloud Box](#run-vibe-coder-on-a-google-cloud-box)
then moves it where it works while your computer is off. Each step says what to run and how you know it worked, and
[When Something Goes Wrong](#when-something-goes-wrong) names every
failure people have met, with its fix. Run each command from your
repository's folder.

### Step 1: Bring Vibe Coder In

Bring Vibe Coder in as [Readymade Agents](README.md#bring-one-in) describes:
`--run.files .` makes your repository its files folder, which Vibe Coder
keeps for later starts. Its first start asks for your model service, then its model and any missing API key.
It worked when [`lnk agent chat`](../../../../modules/agents/agent/docs/agents/chat/README.md#manage-history) answers your first message.

```sh
lnk agent create vibe-coder --from vibe-coder --run.files .
lnk agent chat --agent vibe-coder
```

### Step 2: Let Vibe Coder Run Your Toolchains

**Vibe Coder runs only the programs of the toolchains its sandbox
grants.** A toolchain is a language's programs: its compiler, its
package manager, and the tools beside them. Vibe Coder comes with
`shell`, `git`, `rust`, `node`, `python`, `go`, `jvm`, and `c`, and
[`lnk agent show --agent vibe-coder --permissions`](../../../../modules/agents/agent/docs/agents/models/agent/README.md#set-its-model-and-how-hard-it-thinks) lists them. Grant
another with one command, from the list in
[Let It Run a Language's Programs](../../../../modules/agents/agent/docs/tooling/sandbox/permissions/README.md#let-it-run-a-languages-programs).

```sh
lnk agent permission add --agent vibe-coder --commands.toolchains rust
```

#### Toolchains Installed in Your Home Folder

A toolchain installed in your home folder, such as rustup's, is found on
the `PATH` of Vibe Coder's last start. Install it first, then start
Vibe Coder again from a shell that finds it.

### Step 3: Let Vibe Coder Commit

**Vibe Coder commits as you, with the name and email of your own Git
settings.** Link reads `user.name` and `user.email` from `~/.gitconfig`
and Git's other settings file, and hands them to every Git command in
the sandbox, which opens neither file. Set them once if
`git config user.email` prints nothing. It worked when Vibe Coder's
first commit shows your name in `git log`.

```sh
git config --global user.name "Your Name"
git config --global user.email you@example.com
```

#### Commits and the Repository's Dot Files

To commit, Vibe Coder's sandbox file grants the repository's `.git`
(`write_dot_files`). A hook or Git setting written there would run as
you the next time you run Git, as
[What It Opens](../../../../modules/agents/agent/docs/agents/more/settings/README.md#what-it-opens) explains,
so review a change's `.git/hooks` and `.git/config`. Take the grant back
and Vibe Coder leaves its finished commit message to you.

```sh
lnk agent permission remove --agent vibe-coder --files.write_dot_files .
```

### Step 4: Let Vibe Coder Push and Open a Draft Pull Request

**Vibe Coder pushes its branch and opens a draft pull request when the work
is done.** Four commands give it GitHub through
[sealed secrets](../../../../modules/security/secret/docs/config/secrets/README.md#seal-a-secret-for-one-host):
the proxy adds each token to requests for its host, so Vibe Coder never
holds a value. Your own Git credentials and `~/.ssh` stay out of the
sandbox. Merging, tagging, and releasing wait for you.

```sh
lnk secret create GITHUB_TOKEN --internet-host github.com --basic-user x-access-token
lnk secret add GITHUB_TOKEN --to agent:vibe-coder
lnk secret create GITHUB_API_TOKEN --internet-host api.github.com
lnk secret add GITHUB_API_TOKEN --to agent:vibe-coder
```

#### Create the Token

Create a GitHub fine-grained token limited to the repository, with read
and write access to its contents and pull requests, and enter it when
each command asks. It worked when a task's report ends with its draft
pull request's link.

### Step 5: Give Vibe Coder Tasks From Telegram

Connect a Telegram bot, make a group of your own with topics turned on,
and add the bot as the group's admin. Each topic is then a chat of its
own, and every message you write there goes to Vibe Coder with no
mention, as its `groups = "all"` says, which
[Telegram's page](../../../../interop/agents/connections/telegram/docs/agents/connections/telegram/README.md#every-message-with-no-mention)
explains. It worked when Vibe Coder answers a plain message in a topic.

```sh
lnk agent connect telegram --agent vibe-coder
```

## Give Vibe Coder a Task

Ask for one change, such as
`Fix the failing date parsing test and commit the fix`. Vibe Coder reads
`git status` and the recent log, explores the code, states a plan, and
works on a branch of its own, each step building and passing the tests.
Its report says what changed with the commit hashes, the commands that
verified it, and anything not verified or still failing.

### Tasks Side by Side

**Open a topic, or a chat, for each task: Vibe Coder works each one in a
worktree of its own.** A Git worktree is a second checkout of the same
repository, on its own branch. Vibe Coder can't see its other chats, so
every task makes one beside the repository, `../worktrees/<branch>/`,
and tasks never touch each other's files. A large task's helpers get
worktrees of their own too, merged into the task's branch at the end.

#### Side by Side or in Turn

Worktrees go beside the repository, inside the files folder. When the
files folder holds the repository in a folder of its own, tasks in
different topics run side by side. With the files folder set to the
repository itself, as `--run.files .` does, tasks take turns on one
checkout.

## Run Vibe Coder on a Google Cloud Box

**Vibe Coder can live on a Google Cloud box, so it works while your
computer is off.** One command makes Vibe Coder here, makes a box on
your Google Cloud account, and moves Vibe Coder there.
[`lnk cloud connect gcp`](../../../../modules/cloud/cloud/docs/services/cloud/README.md#connect-a-cloud-account) connects the account first, once. Google Cloud
bills the box while it runs, so the command asks before it makes one.
[`lnk agent list`](../../../../modules/agents/agent/docs/agents/start/show.md#list-your-agents) then names the box in its `MACHINE` column, as
`gcp-1`.

```sh
lnk cloud connect gcp
lnk agent create vibe-coder --from vibe-coder --cloud gcp
```

### Give Vibe Coder GitHub on the Box

A secret stays on the machine it was made on, so the GitHub tokens of
Step 4 are made on the box, with [`lnk box run`](../../../../modules/compute/box/docs/services/boxes/ssh.md#run-lnk-on-a-box) before each command.

```sh
lnk box run gcp-1 -- secret create GITHUB_TOKEN --internet-host github.com --basic-user x-access-token
lnk box run gcp-1 -- secret add GITHUB_TOKEN --to agent:vibe-coder
lnk box run gcp-1 -- secret create GITHUB_API_TOKEN --internet-host api.github.com
lnk box run gcp-1 -- secret add GITHUB_API_TOKEN --to agent:vibe-coder
```

### Connect Telegram and Clone

[`lnk agent connect telegram --agent vibe-coder`](../../../../modules/agents/connections/docs/agents/connections/README.md#connect-an-app) reaches Vibe Coder on its
box, as Step 5 says. Then ask Vibe Coder, in a topic, to clone your
repository, with the name and email its commits carry, such as
`Clone https://github.com/you/app, and commit as Sam Lee, sam@example.com`.
It clones into a folder of its own in its files folder, so each task's
worktree fits beside it and topics run side by side. The box has no Git
settings of yours, so Vibe Coder keeps the name and email in the clone's
own settings.

## When Something Goes Wrong

**Each failure below is one people have met, with its cause and its fix.**

### Vibe Coder Answers in a Direct Chat but Not in a Group

The bot isn't the group's admin, so Telegram's privacy mode sends it only
mentions and replies, and Vibe Coder's log says so when it starts. Make
the bot the group's admin, as Step 5 says, or mention it in each message.

### Git Can't Read Your Settings

A Git command in the sandbox may not open `~/.gitconfig`, and Link tells
Git to read no settings file of its own, so this error means a Link older
than this guide. Update Link, then set your name and email as Step 3 says.

### Missing Program

The run tool's answer names the program's toolchain and the command that
grants it, `lnk agent permission add --agent vibe-coder
--commands.toolchains <toolchain>`. When it names no toolchain, the
program isn't installed where Vibe Coder's `PATH` reaches, as Step 2 says.

### Built Program Doesn't Run

Vibe Coder runs a program a build makes only in that toolchain's build
folder, as [Build Folders](#build-folders) says, so the build goes there.

### Push Is Refused

The token is missing, sealed for another host, or lacks write access to
the repository. [`lnk secret list`](../../../../modules/security/secret/contract/docs/config/secrets/more/contract.md#listed-for-lnk-secret-list) shows each secret and its host, and
Step 4 lists the four commands.

### Git Can't Connect to `127.0.0.1`

The checkout's origin is an address of Link's proxy, which an earlier Link
left there when an agent cloned. Vibe Coder can still use that checkout in
its sandbox on Linux, and nothing else can. Give the origin its real
address once, in the repository, with
`git remote set-url origin https://github.com/<owner>/<repo>.git`.

## What Vibe Coder Comes With

Vibe Coder runs on Link Harness and recommends medium intelligence,
with medium thinking effort. Its settings let each call wait up to 10 minutes, since a
build or a test suite outlasts Link's defaults. Its tools are run, for
builds, tests, and Git, file, scheduler, code, which answers from language
servers, and Link MCP, which reads Link's manual.

### Browser and Desktop

Vibe Coder has a browser and a desktop of its own, to see the page or
program it built running. The browser
needs Chromium, Google Chrome, Microsoft Edge, or Brave, and is off
without one. The desktop needs Linux with Xvfb, so it's off on a Mac.

### Workflow Skills

Thirteen skills cover the work itself, in any language, each read when
its situation comes up.

- `explore-codebase` finds the entry points, build system, tests, and conventions.
- `plan-change` plans what changes, where, how it's tested, and what could break.
- `write-tests` writes fast, focused tests first, in the repository's framework.
- `debug` reproduces a bug, finds the cause, and adds a regression test.
- `refactor` restructures code in small steps with the tests green between each.
- `fix-ci` reads a failing run's log and reproduces the failing step locally.
- `dependencies` adds, upgrades, or removes a dependency with its lockfile.
- `security-check` looks for injection, leaked secrets, and path traversal.
- `write-docs` updates the README, doc comments, and guides a change makes stale.
- `performance` measures before and after one change at a time.
- `review-diff` reviews the whole diff for correctness, tests, security, and scope.
- `commit-message` commits one logical change in the repository's own style.
- `worktrees` gives each task, and each helper, its own Git worktree and branch, so several chats work on one repository at once.

### Language Skills

Six skills hold each toolchain's commands and idioms: `rust`, `python`,
`typescript`, `go`, `java` for Java and Kotlin, and `c-cpp`. Vibe Coder picks
the one the repository's files call for and checks the toolchain's
version first.

## What Vibe Coder Can Reach

Vibe Coder's sandbox writes only the repository and Vibe Coder's own instructions
and skills, and reaches any public host through its proxy, since
package registries and documentation vary by project. It runs its
toolchains, as Step 2 says.

### Build Folders

Coder runs the programs a build makes only in that toolchain's build
folder: `target/` beside `Cargo.toml`, `build/` beside `CMakeLists.txt`
or a `Makefile`, `node_modules/`, and `.venv/`. A program built anywhere
else in the repository never runs, so Coder builds into those folders.


## Make Vibe Coder Your Own

**A coding agent you own and shape can be the best one you've used.**
Vibe Coder's instructions, skills, and sandbox are files you can change,
so Vibe Coder can work the way your team works.
The repository's own `AGENTS.md` or `CLAUDE.md` reaches Vibe Coder before it
edits, so rules for one project belong there. A skill for your team's
toolchain or review habits goes in Vibe Coder's skills folder, as
[Prepare an Agent](../../../../modules/agents/agent/docs/agents/share/worth-sharing.md) describes.

## Contribute Here

**A skill for planning, testing, or reviewing in your language makes
Vibe Coder better for everyone.** Vibe Coder's instructions, skills, and
sandbox are files in `agents/readymade/vibe-coder/`, packed on every
release, so an improvement is an ordinary pull request. Send us the
skill that made your copy better.
