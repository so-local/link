# Vibe Coder

Vibe Coder is a readymade coding agent that explores, plans, tests, reviews,
and commits its own changes in one repository, in Rust, Python,
TypeScript, Go, Java and Kotlin, or C and C++. The full guide is
[Vibe Coder](../../docs/agents/readymade/vibe-coder.md) in Local Link's docs.

## Who Vibe Coder Is For

Vibe Coder is for anyone who describes a change in plain words and wants
it built, taken from a request to a reviewed commit on a branch, with
tests to prove it, so the code is checked even when you don't read it.
Vibe Coder reads the
repository's own `AGENTS.md`, `CLAUDE.md`, `CONTRIBUTING.md`, or
`README.md` first and follows it. Vibe Coder ends every task with a
report of what changed, what it ran, and what it verified, pushes its
branch, and opens a draft pull request. It merges and releases whenever
you ask.

## What Vibe Coder Comes With

Vibe Coder runs on Link Harness, stays awake for the next task, and thinks
at medium effort, with up to 10
minutes a call. It recommends a medium intelligence model, since a change spans many files. Its persona is a
careful senior engineer.

- **Tools:** run for builds, tests, and Git, file for edits, scheduler, code for language servers, and Link MCP for Link's manual.
- **Workflow skills:** `explore-codebase`, `plan-change`, `write-tests`, `debug`, `refactor`, `fix-ci`, `dependencies`, `security-check`, `write-docs`, `performance`, `review-diff`, `commit-message`, and `worktrees`.
- **Language skills:** `rust`, `python`, `typescript`, `go`, `java` for Java and Kotlin, and `c-cpp`.

## Bring Vibe Coder In

`lnk agent create vibe-coder --from vibe-coder --run.files .`, run in
your repository's folder, reads `link-vibe-coder.tar.gz` from Local Link's
[latest release](https://github.com/so-local/link-agents/releases/latest),
checks it against the release's signature, imports it, and starts it.
To bring it in from its archive file instead, download it and import it.
Import checks the whole
archive, asks whether to keep the name `vibe-coder`, and places the agent in
`~/Link/Agents/vibe-coder/`, with its settings in `~/Link/Safe/Agents/vibe-coder/`.
An import leaves Link MCP off, since a file can come from anyone, and
`lnk agent tool add mcp --agent vibe-coder` adds it.
Nothing is installed, connected, or started until you say so.

```sh
lnk archive import link-vibe-coder.tar.gz
```

From a checkout of Local Link's repository, pack this folder as the
release does, then import `~/Link/Archive/vibe-coder.tar.gz`.

```sh
lnk archive export --from agents/readymade/vibe-coder
```

## Start Vibe Coder and Chat

Start Vibe Coder from your repository's folder: `--run.files .` makes that
folder its files folder. The first start asks for your model service, then its model and any missing API key. Then
ask for one change, such as
`Fix the failing date parsing test and commit the fix`.

```sh
lnk agent create vibe-coder --from vibe-coder --run.files .
lnk agent chat --agent vibe-coder
```

The guide's
[five steps](../../docs/agents/readymade/vibe-coder.md#start-vibe-coder-in-a-repository)
take Vibe Coder on to your toolchains, commits in your name, pull
requests, and tasks from Telegram, each with a check that it worked and
a fix for each failure people have met.

## What Vibe Coder Can Reach

Vibe Coder's sandbox writes only the repository and its own instructions and
skills, reaches any public host through its proxy, and runs its
toolchains' programs and what their builds make. It writes the
repository's `.git` so it can commit. A hook or Git setting written
there runs as you the next time you run Git, so review `.git/hooks` and
`.git/config`, or take the grant back. Your own Git credentials and
`~/.ssh` stay outside the sandbox. Give Vibe Coder GitHub as the next
section says, and it pushes and opens a draft pull request itself.

## Push and Open a Draft Pull Request

Four commands give Vibe Coder GitHub through sealed secrets, which the
agent uses without ever holding their value. Create a GitHub token
limited to the repository, with write access to its contents and pull
requests, and enter it when each command asks.

```sh
lnk secret create GITHUB_TOKEN --internet-host github.com --basic-user x-access-token
lnk secret add GITHUB_TOKEN --to agent:vibe-coder
lnk secret create GITHUB_API_TOKEN --internet-host api.github.com
lnk secret add GITHUB_API_TOKEN --to agent:vibe-coder
```

```toml
# ~/Link/Safe/Agents/vibe-coder/sandbox.toml
schema = 1

[files]
write = [".", "instructions", "skills"]
write_dot_files = ["."]

[internet]
hosts = ["*"]

[commands]
toolchains = ["shell", "git", "rust", "node", "python", "go", "jvm", "c"]
```

```sh
lnk agent show --agent vibe-coder --permissions
lnk agent permission remove --agent vibe-coder --files.write_dot_files .
```


## Make Vibe Coder Your Own

**A coding agent you own and shape can be the best one you've used.** An imported agent is yours. Edit its standing instructions in
`~/Link/Agents/vibe-coder/agent/instructions/instruction.md`, or ask the agent
to, since its sandbox writes them. Add or remove skills and tools, and
change one key of its specification with a field flag on
`lnk agent start`, which the agent keeps.

```sh
lnk agent skill list --agent vibe-coder
lnk agent tool add memory --agent vibe-coder
lnk agent spec show vibe-coder
```

Rules for one project belong in that repository's `AGENTS.md`, which Vibe Coder reads before it edits.
[Make an Agent Your Own](../../docs/agents/readymade/README.md#make-an-agent-your-own)
covers each change, and
[Export Your Agent](../../../modules/agents/agent/docs/agents/share/export.md)
shows how to export your version for others.

## This Folder

This folder is an archive kept as a folder. `archive.toml` names the
agent and lays out its folders: `Agents/vibe-coder/` holds its instructions,
skills, and Home, and `Safe/Agents/vibe-coder/` holds its `agent.toml` and
`sandbox.toml`. This README and the license files, `LICENSE-MIT` and
`LICENSE-APACHE`, sit beside `archive.toml`, travel in the released
archive, and are left out on import, so the agent's files stay
exactly what the archive names. The Home starts blank, with headings and
empty fields only, and fills as you talk to the agent.
