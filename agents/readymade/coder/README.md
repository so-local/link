# Coder

Coder is a readymade coding agent that explores, plans, tests, reviews,
and commits its own changes in one repository, in Rust, Python,
TypeScript, Go, Java and Kotlin, or C and C++. The full guide is
[Coder](../../docs/agents/readymade/coder.md) in Local Link's docs.

## Who Coder Is For

Coder is for a developer who wants a task taken from a request to a
reviewed commit on a branch, with tests to prove it. Coder reads the
repository's own `AGENTS.md`, `CLAUDE.md`, `CONTRIBUTING.md`, or
`README.md` first and follows it. Coder never pushes, merges, or
releases unless you ask, and ends every task with a report of what
changed, what it ran, and what it couldn't verify.

## What Coder Comes With

Coder runs on Link Harness, stays awake for the next task, and thinks
at medium effort, with 40 rounds and 80 tool calls a turn and up to 10
minutes a call. Its model is `claude-sonnet-5-5` on Anthropic, the
current Sonnet, since a change spans many files. Its persona is a
careful senior engineer.

- **Tools:** run for builds, tests, and Git, file for edits, scheduler, code for language servers, and Link MCP for Link's manual.
- **Workflow skills:** `explore-codebase`, `plan-change`, `write-tests`, `debug`, `refactor`, `fix-ci`, `dependencies`, `security-check`, `write-docs`, `performance`, `review-diff`, and `commit-message`.
- **Language skills:** `rust`, `python`, `typescript`, `go`, `java` for Java and Kotlin, and `c-cpp`.

## Bring Coder In

Download `link-coder.tar.gz` from Local Link's
[latest release](https://github.com/so-local/link-releases/releases/latest), then import it from the folder you saved it in.
Import checks the whole
archive, asks whether to keep the name `coder`, and places the agent in
`~/Link/Agents/coder/`, with its settings in `~/Link/Safe/Agents/coder/`.
Nothing is installed, connected, or started until you say so.

```sh
lnk archive import link-coder.tar.gz
```

From a checkout of Local Link's repository, pack this folder as the
release does, then import `~/Link/Archive/coder.tar.gz`.

```sh
lnk archive export --from agents/readymade/coder
```

## Start Coder and Chat

Start Coder with `--run.files` naming your repository, which becomes its
files folder. The first start asks for your Anthropic API key. Then
ask for one change, such as
`Fix the failing date parsing test and commit the fix`.

```sh
lnk agent start --agent coder --run.files ~/code/app
lnk agent chat --agent coder
```

## What Coder Can Reach

Coder's sandbox writes only the repository and its own instructions and
skills, reaches any public host through its proxy, and runs its
toolchains' programs and what their builds make. It writes the
repository's `.git` so it can commit. A hook or Git setting written
there runs as you the next time you run Git, so review `.git/hooks` and
`.git/config`, or take the grant back. Your Git credentials and `~/.ssh`
stay outside the sandbox, so you push.

```toml
# ~/Link/Safe/Agents/coder/sandbox.toml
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
lnk agent show --agent coder --permissions
lnk agent permission remove --agent coder --files.write_dot_files .
```


## Make Coder Your Own

**A coding agent you own and shape can be the best one you've used.** An imported agent is yours. Edit its standing instructions in
`~/Link/Agents/coder/agent/instructions/instruction.md`, or ask the agent
to, since its sandbox writes them. Add or remove skills and tools, and
change one key of its specification with a field flag on
`lnk agent start`, which the agent keeps.

```sh
lnk agent skill list --agent coder
lnk agent tool add memory --agent coder
lnk agent spec show coder
```

Rules for one project belong in that repository's `AGENTS.md`, which Coder reads before it edits.
[Make an Agent Your Own](../../docs/agents/readymade/README.md#make-an-agent-your-own)
covers each change, and
[Export Your Agent](../../../modules/agents/agent/docs/agents/share/export.md)
shows how to export your version for others.

## This Folder

This folder is an archive kept as a folder. `archive.toml` names the
agent and lays out its folders: `Agents/coder/` holds its instructions,
skills, and Home, and `Safe/Agents/coder/` holds its `agent.toml` and
`sandbox.toml`. This README and the license files, `LICENSE-MIT` and
`LICENSE-APACHE`, sit beside `archive.toml`, travel in the released
archive, and are left out on import, so the agent's files stay
exactly what the archive names. The Home starts blank, with headings and
empty fields only, and fills as you talk to the agent.
