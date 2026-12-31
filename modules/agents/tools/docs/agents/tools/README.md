# Tools

> Tools for Browsing, Coding, and More

**Tools let your agent work with files, programs, web pages, and screens.** Tools also keep searchable memory and notes, and delegate or schedule work. Each tool is a
program outside your agent's sandbox that reaches only what you grant.

- [Files](../../../file-tool/docs/agents/tools/file/README.md)
- [Run](../../../run-tool/docs/agents/tools/run/README.md)
- [Code](../../../code-tool/docs/agents/tools/code/README.md)
- [Web](../../../web-tool/docs/agents/tools/web/README.md)
- [Browser](../../../browser-tool/docs/agents/tools/browser/README.md)
- [Desktop](../../../desktop-tool/docs/agents/tools/desktop/README.md)
- [Memory](../../../memory-tool/docs/agents/tools/memory/README.md)
- [Notepad](../../../notepad-tool/docs/agents/tools/notepad/README.md)
- [Scheduler](../../../scheduler-tool/docs/agents/tools/scheduler/README.md)
- [Link MCP](../../../mcp/docs/agents/tools/mcp/README.md)

## Add a Tool

Link's defaults keep every tool off. One command turns a tool on, asks
for any grant the tool needs, and restarts your agent. Desktop works only
on Linux, and every other tool on Linux and macOS.

```sh
lnk agent start
lnk agent tool add web
```

## What Each Tool Does

Each tool's page owns its setup, costs, and limits. [`lnk agent tool remove web`](../../../../agent/docs/agents/README.md#tools)
takes a tool away, and what the tool kept stays.

### Work with Files and Code

[Files](../../../file-tool/docs/agents/tools/file/README.md) reads, writes, edits, and finds files in your
agent's granted folders. [Run](../../../run-tool/docs/agents/tools/run/README.md) runs shell commands, such
as Python, Node.js, or Rust builds. [Code](../../../code-tool/docs/agents/tools/code/README.md) asks a
project's language servers what's wrong in a file and where a name is
defined and used.

### Work with Pages and Screens

[Web](../../../web-tool/docs/agents/tools/web/README.md) fetches a page as Markdown and searches with your
own search API key. [Browser](../../../browser-tool/docs/agents/tools/browser/README.md) opens, reads, clicks, and
fills in pages in a browser of its own. [Desktop](../../../desktop-tool/docs/agents/tools/desktop/README.md) gives
your agent a virtual screen, worked with a mouse and keys.

### Remember and Plan

[Memory](../../../memory-tool/docs/agents/tools/memory/README.md) searches your agent's documents and past
conversations by their words and meaning. [Notepad](../../../notepad-tool/docs/agents/tools/notepad/README.md) keeps
short notes your agent reads at every message. [Scheduler](../../../scheduler-tool/docs/agents/tools/scheduler/README.md)
starts subagents, schedules messages, and messages your agent's team.

## Write a Cited Research Report

Ask `Compare heat pumps and gas boilers for a cold climate, cite every
source, and save the report in reports`. Web reads the sources, Files
saves the report, and Memory finds your earlier reports on the question.
Put your own documents in the files folder and name them, so the report
can cite them. [Web Researcher](../../../../../../agents/docs/agents/readymade/researcher.md) is a readymade agent
for this work.

```sh
lnk agent create researcher --from researcher
lnk agent tool add web --agent researcher
lnk agent tool add memory --agent researcher
```

## Fix and Test a Project

Ask `The parser rejects a trailing comma. Find the cause, fix it, and run
the tests until they pass`. Files edits the code, Code finds where names
live and what broke, and Run runs the tests in the sandbox, once you
[grant the toolchain](../../../run-tool/docs/agents/tools/run/README.md#grant-a-toolchain). Run these from your
repository's folder. [Vibe Coder](../../../../../../agents/docs/agents/readymade/vibe-coder.md) is made for this,
in Link Harness.

```sh
lnk agent create vibe-coder --from vibe-coder --run.files .
```

## Send a Digest on a Schedule

Ask `Every weekday at 8 read the release notes page, summarize what
changed since yesterday, and save the digest in digests`. Scheduler fires
the prompt, Web reads the page, and Files keeps each digest. Ask for one
digest by hand first. A repeating schedule
[asks you first](../../../scheduler-tool/docs/agents/tools/scheduler/README.md#when-scheduler-asks).

```sh
lnk agent tool add scheduler
lnk agent tool add web
lnk agent tool add file
```

## Ask About Local Link

[Link MCP](../../../mcp/docs/agents/tools/mcp/README.md) lets your agent read the offline manual and run
`lnk` commands, so you can ask `Make me a box in Google Cloud, and leave
my notes file on it`. A box costs what Google Cloud charges. Link MCP
[asks you first](../../../mcp/docs/agents/tools/mcp/README.md#when-link-mcp-asks) only once others talk
to your agent. Link Up starts with Link MCP on. Any other client that
speaks the Model Context Protocol (MCP) can add Link MCP as a server.

```sh
lnk agent tool add mcp
```

## Follow a Call

A model's tool call goes through the harness, the sandbox, and the
tool's program, then back. [How a Tool Call Runs](calls.md) follows one
call end to end, says what waits for you, and says in what order a
turn's calls run.

## Manage an Agent's Tools

[Manage Tools](../../../../agent/docs/agents/tools/use/README.md) adds, removes, and lists an
agent's tools, sets their switches and grants, and says what each
readymade agent starts with.

## Compare Tools and Harnesses

[Tool Details](more/README.md) says which harness runs which tool and how
a harness's own tools sit beside Link's, and
[Decisions](more/decisions.md) says why the tools share one design.

<!-- docs-tree:start -->

## Docs

### Pages

- [How a Tool Call Runs](calls.md): A tool call travels from your agent's model to a program outside its sandbox and back

### More

- [Tool Details](more/README.md): Tool Details says which harnesses run which tools and how a harness's own tools sit beside Link's

<!-- docs-tree:end -->
