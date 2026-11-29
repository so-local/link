# Tools

> Tools for Browsing, Coding, and More

Tools let your agent work with files, programs, web pages, and screens,
keep searchable memory, and delegate or schedule work. Each tool is a
program outside your agent's sandbox that reaches only what you grant.

- [Files](../../../file-tool/docs/agents/tools/file/README.md)
- [Run](../../../run-tool/docs/agents/tools/run/README.md)
- [Code](../../../code-tool/docs/agents/tools/code/README.md)
- [Web](../../../web-tool/docs/agents/tools/web/README.md)
- [Browser](../../../browser-tool/docs/agents/tools/browser/README.md)
- [Desktop](../../../desktop-tool/docs/agents/tools/desktop/README.md)
- [Memory](../../../memory-tool/docs/agents/tools/memory/README.md)
- [Scheduler](../../../scheduler-tool/docs/agents/tools/scheduler/README.md)
- [Link MCP](../../../mcp/docs/agents/tools/mcp/README.md)

## Add a Tool

Desktop works only on Linux. Every other tool works on Linux and macOS.
Link's defaults keep every tool off, and one command saves the tool's
switch, asks for any grant the tool needs, and restarts your agent so its model receives the tool's functions.

```sh
lnk agent start
lnk agent tool add web
```

## Work with Files and Code

[Files](../../../file-tool/docs/agents/tools/file/README.md) reads,
writes, edits, and finds files in your agent's granted folders.
[Run](../../../run-tool/docs/agents/tools/run/README.md) runs shell
commands with the programs of the toolchains your agent's sandbox
grants, such as Python, Node.js, or Rust.
[Code](../../../code-tool/docs/agents/tools/code/README.md) asks a
project's language servers what's wrong in a file and where a name is
defined and used.

## Work with Pages and Screens

[Web](../../../web-tool/docs/agents/tools/web/README.md) fetches a page
as Markdown and searches with your own search API key.
[Browser](../../../browser-tool/docs/agents/tools/browser/README.md)
opens, reads, clicks, and fills in pages in a browser of its own.
[Desktop](../../../desktop-tool/docs/agents/tools/desktop/README.md)
gives your agent a virtual screen on Linux, worked with a mouse and
keys.

## Remember and Plan

[Memory](../../../memory-tool/docs/agents/tools/memory/README.md)
searches your agent's documents and past conversations by their words
and their meaning, and keeps notes your agent reads at every message.
[Scheduler](../../../scheduler-tool/docs/agents/tools/scheduler/README.md)
starts subagents, schedules messages, and messages your agent's team.

## Ask About Local Link

[Link MCP](../../../mcp/docs/agents/tools/mcp/README.md) offers Local
Link's commands as tools, so your agent can read the offline manual,
check its own status, and start or stop a box after asking you. Any
other agent or client that speaks the Model Context Protocol (MCP) can
add Link MCP as a server too.

## Follow a Call

A model's tool call goes through the harness, the sandbox, and the
tool's program, then back. [How a Tool Call Runs](calls.md) follows one
call end to end, says what waits for you, and says in what order a
turn's calls run.

## Manage an Agent's Tools

Switches, grants, and what each readymade agent starts with are the
same for every tool. [Manage Tools](../../../../agent/docs/agents/tools/use/README.md)
adds, removes, and lists an agent's tools, and each tool's page owns
that tool's tasks and limits.

## Compare Tools and Harnesses

[Tool Details](more/README.md) says which harness runs which tool and
how a harness's own tools sit beside Link's. The
[Tools Guide](more/guide.md) puts the tools to work together, and
[Decisions](more/decisions.md) says why the tools share one design.

<!-- docs-tree:start -->

## Docs

### Pages

- [How a Tool Call Runs](calls.md): A tool call travels from your agent's model to a program outside its sandbox and back

### More

- [Tool Details](more/README.md): Tool Details says which harnesses run which tools and how a harness's own tools sit beside Link's

<!-- docs-tree:end -->
