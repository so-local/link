# Manage Tools

> Tools and Skills for Your Agent

**Choose the tools your agent can call, and add reusable instructions for
recurring work.** What applies to every tool is here: adding, removing,
and listing tools, their switches and grants, and what each agent starts
with.

```sh
lnk agent tool list
```

## Give It Tools

Add one of Local Link's tools to your agent, or take one away, by its
name. Each tool's page in [Tools](../../../../../tools/docs/agents/tools/README.md)
names it and says what the tool does once added.

```sh
lnk agent tool add web
lnk agent tool remove web
```

### Read the List

`lnk agent tool list` shows each tool and its `State`: `on` when the
tool is configured for this agent, and `off` otherwise. An installed
module alone doesn't turn its tool on.

### What Each Agent Starts With

Link's defaults keep every tool off. Each readymade agent turns on what
its work needs in its own settings, so an agent made from one starts
with those tools on. [Readymade Agents](../../../../../../../agents/docs/agents/readymade/README.md)
lists each one's tools and what it needs.

### Questions From a Sandboxed Agent

An agent running in its sandbox is offered the question tool too. Its
harness binds each question to the conversation that asks, through a
route of the agent's own proxy, and the question waits outside the
sandbox for your answer.

### Offered at the First Start

An agent's start in a terminal asks once whether to add each tool the
agent lacks of Memory, Web, Browser, and Desktop, and says which of
Link Harness's own tools are already on. With no terminal to ask in, or
with `--yes`, the first start names those tools and the command that
adds one, and adds none.

### Restart for a Change

A running agent gets a change when it restarts, and each change asks
before restarting the agent. `remove` asks before it saves, then stops the
agent at once, and an agent that can't restart stays stopped. `lnk agent tool add --yes` restarts the
agent without asking. With no terminal to ask in, the agent keeps
running as it was, and `lnk agent restart` gives the agent the change.

### What a Removed Tool Still Does

A call to a tool you removed is refused from the next one on, before any
restart. Until the agent restarts, a command it already started runs on,
which its scheduler, if on, still lists, reads and stops, and the agent is
still told it has the tool. Schedules it set before you removed Scheduler
also go on until then. So with no terminal to ask in, `remove` saves
your choice and ends as a failure that names `lnk agent restart`.

## Set Switches and Grants

For Scheduler, Run, File, Code, Notepad, Browser, Desktop, and Link MCP, `add`
and `remove` save the tool's `[behavior.tool.<name>] enabled` switch in
`~/Link/Safe/Agents/<agent>/agent.toml`, keeping your other opinions and
comments. An agent's specification can say the same, `[tool.<name>]
enabled = true`, and each start then gives the agent that tool.

### Grants Stay in the Sandbox File

The folders or programs each tool needs are granted in the agent's
sandbox file, and a tool refuses a request outside them. Only confirming
a proposal widens those grants, and Notepad writes the notes only where
the agent may write its instructions. [Security](security.md) says what each tool reaches.

### Approve Missing Sandbox Permissions

Adding a tool shows any missing file or program permissions and asks
before saving them in `~/Link/Safe/Agents/<agent>/sandbox.toml`. Without
approval, the tool stays off, and `--yes` approves the proposal shown.
Grants already sufficient are reused. Removing a tool switches it off
without revoking grants that another tool may share.

## Add Particular Tools

Most tools need nothing beyond their switch and grants. Memory, Web, and
a tool of your own each do more as they're added.

### Add Memory

`lnk agent tool add memory` does what [`lnk agent memory start`](../../../../../tools/memory-tool/docs/agents/tools/memory/README.md#start-and-stop-memory)
does: it selects Link Memory as the agent's memory engine and starts
serving the agent's files and conversations. Removing memory stops the
engine and keeps what memory saved.

### Add Web

`add web` installs Link Web if it isn't here, and takes its search
API key from `BRAVE_API_KEY` or `TAVILY_API_KEY`, else asks for it.
With a key, `LNK_WEB_SEARCH_URL` names a search service of your own, and
a renewed key goes where the last one did, which the question says. A
key for the other service isn't sent there unless you say so. Web then
searches with the key you gave.

### Without a Search Key

Without an API key, your agent fetches pages but doesn't search. The
API key stays with Local Link's sandbox, outside your agent.
[`lnk sandbox tool list`](../../../../../../security/sandbox/docs/tooling/sandbox/tools/README.md#tools-and-asking)
shows Web's shared definition, and [`lnk sandbox tool remove web`](../../../../../../security/sandbox/docs/tooling/sandbox/reach.md#call-a-tool-that-runs-outside)
removes Web for every agent.

### Add Web on a New Machine

An agent's sandbox file can name Web on a machine where Web was never
added, such as one you imported the agent to. Its start then adds Web
here, as `lnk agent tool add web` does, asking for a search key only in
a terminal, so the agent starts with what it names. Where Web can't be
added, the agent starts without it and says so once, with `lnk agent
tool add web --agent <agent>` as the step. A tool of your own that was
removed since says instead how to forget the tool.

### What the Tool List Says

`lnk agent tool list` says on only for a tool the agent is handed at its
start. Run is off when the agent's sandbox file allows no shell for its
calls to run in, and its start says so.

### Add a Tool of Your Own

Add a tool of your own, an MCP server that
[`lnk sandbox tool add`](../../../../../../security/sandbox/docs/tooling/sandbox/reach.md#call-a-tool-that-runs-outside)
defines, by its name. Each change says where it's written, and the
agent's sandbox file then names the tool.

### What Your Own Tool Answers

Link Harness gives its model what a tool of your own answers, an error
included, marked as
[untrusted content](../../../../../../../packages/untrusted/docs/more/libraries/runtime/untrusted.md):
an issue or an email read through such a tool may hold a stranger's
instructions. Link's own tools mark what they read themselves. Don't
name your own tool `web`: under that name it's taken for Link's.

## Inspect Available Actions

In Link Harness, `/tool:list` reports the namespaces and action names
offered to the current agent. The command reads capability metadata
without enabling a provider or granting a tool.
[Command rules](../../../../../harnesses/link/docs/agents/harnesses/link/commands/README.md)
explain owner-only slash commands and unavailable commands.

### Follow One Call

What the model receives once a tool is on, and what happens when the
model calls a tool, is the same for every tool.
[How a Tool Call Runs](../../../../../tools/docs/agents/tools/calls.md)
follows one call and says in what order a turn's calls run.

## Add Reusable Skills

Add task instructions your agent can read and reuse with
[Skills](skill/README.md). Skills are ordinary files you can inspect and
edit, and installing one grants no extra permissions.

## Understand Tool Boundaries

What the memory, network, browser, program, and file tools reach is in
[Security](security.md). Scheduled work, bounded delegation, and
retained delivery are in [Decisions](decisions.md).

## Contribute Here

A new tool gives agents something they can't do today, on every harness
that runs them. A tool is a module, and
[Extend Link with a Module](../../../../../../../docs/more/developing/modules.md)
shows how one is declared, built, and tested.

### Test the Tools

The tools are members of the workspace, so a test builds them beside
`lnk`, and some run the core's `lnk` from the workspace's
`target/debug`. [Tests that run inside the sandbox skip without bubblewrap](../../../../../../../packages/test-kit/docs/more/developing/testing/test-environments.md)
unless `LNK_REQUIRE_SANDBOX=1` makes the missing program a failure.

<!-- docs-tree:start -->

## Docs

### Pages

- [Skills](skill/README.md): Skills give your agent reusable instructions for a kind of task

### More

- [Decisions](decisions.md): Why scheduled work and subagents use bounded tools and retained message delivery
- [Security](security.md): What Memory, Notepad, Web, Browser, Run, File, and Desktop can reach, and how their work stays within the agent's grants

<!-- docs-tree:end -->
