# Vibe Coder

Vibe Coder is a readymade coding agent that explores, plans, tests, reviews, and commits its own changes in one repository. Vibe Coder works in Rust, Python, TypeScript, Go, Java and Kotlin, or C and C++, and pushes each finished branch with a draft pull request.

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

Bring Vibe Coder in as [Readymade Agents](README.md#bring-one-in) describes,
from your repository's folder: `--run.files .` makes that folder its
files folder, which Vibe Coder keeps for later starts. Its first start asks
for your Anthropic API key.

```sh
lnk agent create vibe-coder --from vibe-coder --run.files .
lnk agent chat --agent vibe-coder
```

### Give Vibe Coder a Task

Ask for one change, such as
`Fix the failing date parsing test and commit the fix`. Vibe Coder reads
`git status` and the recent log, explores the code, states a plan, and
works on a branch of its own, each step building and passing the tests.
Its report says what changed with the commit hashes, the commands that
verified it, and anything not verified or still failing.

## What Vibe Coder Comes With

Vibe Coder runs on Link Harness with `claude-sonnet-5-5` on Anthropic, the
current Sonnet, at medium thinking. Its settings allow 40 rounds and 80
tool calls a turn, and let each call wait up to 10 minutes, since a
build or a test suite outlasts Link's defaults. Its tools are run, for
builds, tests, and Git, file, scheduler, code, which answers from language
servers, and Link MCP, which reads Link's manual.

### Browser and Desktop

Vibe Coder has a browser and a desktop of its own, to see the page or
program it built running. The browser
needs Chromium, Google Chrome, Microsoft Edge, or Brave, and the desktop
needs Linux with Xvfb, so it's off on a Mac.

### Workflow Skills

Twelve skills cover the work itself, in any language, each read when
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

### Language Skills

Six skills hold each toolchain's commands and idioms: `rust`, `python`,
`typescript`, `go`, `java` for Java and Kotlin, and `c-cpp`. Vibe Coder picks
the one the repository's files call for and checks the toolchain's
version first.

## What Vibe Coder Can Reach

Vibe Coder's sandbox writes only the repository and Vibe Coder's own instructions
and skills, and reaches any public host through its proxy, since
package registries and documentation vary by project. It runs its
toolchains, `shell`, `git`, `rust`, `node`, `python`, `go`, `jvm`, and
`c`. A toolchain in your home folder, such as rustup's, is found on
the `PATH` of its last start.

### Build Folders

Coder runs the programs a build makes only in that toolchain's build
folder: `target/` beside `Cargo.toml`, `build/` beside `CMakeLists.txt`
or a `Makefile`, `node_modules/`, and `.venv/`. A program built anywhere
else in the repository never runs, so Coder builds into those folders.

### Commits and the Repository's Dot Files

To commit, Vibe Coder's sandbox file grants the repository's `.git`
(`write_dot_files`). A hook or Git setting written there would run as
you the next time you run Git, as
[What It Opens](../../../../modules/agents/agent/docs/agents/more/settings/README.md#what-it-opens) explains,
so review a change's `.git/hooks` and `.git/config`, or take the grant
back and Vibe Coder leaves its finished commit message to you. Your own Git
credentials and `~/.ssh` stay out of the sandbox, and a sealed GitHub token
gives Vibe Coder what it needs to push, as the next section shows.

```sh
lnk agent permission remove --agent vibe-coder --files.write_dot_files .
```

### Push and Open a Draft Pull Request

**Vibe Coder pushes its branch and opens a draft pull request when the work
is done.** Four commands give it GitHub through
[sealed secrets](../../../../modules/security/secret/docs/config/secrets/README.md#seal-a-secret-for-one-host):
the proxy adds each token to requests for its host, so Vibe Coder never
holds a value. Create a token limited to the repository, with write
access to its contents and pull requests, and enter it when each command
asks. Merging, tagging, and releasing wait for you.

```sh
lnk secret create GITHUB_TOKEN --internet-host github.com --basic-user x-access-token
lnk secret add GITHUB_TOKEN --to agent:vibe-coder
lnk secret create GITHUB_API_TOKEN --internet-host api.github.com
lnk secret add GITHUB_API_TOKEN --to agent:vibe-coder
```

## Make Vibe Coder Your Own

**A coding agent you own and shape can be the best one you've used.**
Vibe Coder's instructions, skills, and sandbox are files you can change,
so Vibe Coder can work the way your team works.
The repository's own `AGENTS.md` or `CLAUDE.md` reaches Vibe Coder before it
edits, so rules for one project belong there. A skill for your team's
toolchain or review habits goes in Vibe Coder's skills folder, as
[Make an Agent Worth Sharing](../../../../modules/agents/agent/docs/agents/share/worth-sharing.md) describes.

## Contribute Here

**A skill for planning, testing, or reviewing in your language makes
Vibe Coder better for everyone.** Vibe Coder's instructions, skills, and
sandbox are files in `agents/readymade/vibe-coder/`, packed on every
release, so an improvement is an ordinary pull request. Send us the
skill that made your copy better.
