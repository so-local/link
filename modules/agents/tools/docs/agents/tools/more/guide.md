# Tools Guide

Combine Link's tools to finish real work, such as a cited report, a tested
fix, a daily digest, or an answer about Local Link itself. Each use case
names its tools and links to the page that explains each one.

## Write a Cited Research Report

A question takes an afternoon of reading to answer well, and the answer
needs a source for every claim. [Web](../../../../web-tool/docs/agents/tools/web/README.md)
reads the sources, [Files](../../../../file-tool/docs/agents/tools/file/README.md)
keeps the report, and [Memory](../../../../memory-tool/docs/agents/tools/memory/README.md)
finds the earlier reports that bear on the question.

```sh
lnk agent tool add web --agent researcher
lnk agent tool add memory --agent researcher
```

### Ask for the Work

Ask in plain words, and name where the result goes.

> Compare heat pumps and gas boilers for a cold climate, cite every source, and save the report in reports.

### See What the Tools Do

The agent searches with [`search`](../../../../web-tool/docs/agents/tools/web/functions.md#search),
reads each source whole with [`fetch`](../../../../web-tool/docs/agents/tools/web/functions.md#fetch),
and writes the report with [`write`](../../../../file-tool/docs/agents/tools/file/functions.md#write). Before
searching, it can ask Memory to [`search`](../../../../memory-tool/docs/agents/tools/memory/functions.md#search)
the reports already in its files, and afterward it can
[`remember`](../../../../memory-tool/docs/agents/tools/memory/functions.md#remember)
what the report settled.

### Get the Most Value

Get the most from the combination by putting your own documents in the
agent's files folder and naming them in the question, so the report
cites a path where no web source exists. Without a search credential,
Web still fetches the pages you name, as [Web Functions](../../../../web-tool/docs/agents/tools/web/README.md#web-functions)
says. [Web Researcher](../../../../../../../agents/docs/agents/readymade/researcher.md)
is this use case as a readymade agent.

## Fix and Test a Project

A bug report arrives and the fix needs reading code, changing it, and
proving the change. [Files](../../../../file-tool/docs/agents/tools/file/README.md)
reads and edits the project, [Run](../../../../run-tool/docs/agents/tools/run/README.md)
builds and tests it, and [Code](../../../../code-tool/docs/agents/tools/code/README.md)
asks the project's language servers what is wrong and where a name lives.

### Ask for the Work

Ask in plain words, and name where the result goes.

> The parser rejects a trailing comma. Find the cause, fix it, and run the tests until they pass.

### See What the Tools Do

The agent finds the code with [`grep`](../../../../file-tool/docs/agents/tools/file/functions.md#grep),
follows a name with [`references`](../../../../code-tool/docs/agents/tools/code/functions.md#references),
and changes the file with [`edit`](../../../../file-tool/docs/agents/tools/file/functions.md#edit). Then
[`diagnostics`](../../../../code-tool/docs/agents/tools/code/functions.md#diagnostics)
shows what the edit broke, and [`command`](../../../../run-tool/docs/agents/tools/run/functions.md#command)
runs the tests inside the agent's sandbox.

### Get the Most Value

Get the most from the combination by granting the project's toolchain
once, as [Grant a Toolchain](../../../../run-tool/docs/agents/tools/run/README.md#grant-a-toolchain)
and [Grant the Server's Toolchain](../../../../code-tool/docs/agents/tools/code/README.md#grant-the-servers-toolchain)
say, so the same tests that pass for the agent pass for you. These tools work
in [Link Harness](README.md#which-harness-has-which) alone, since other
harnesses bring a shell and an editor of their own.
[Vibe Coder](../../../../../../../agents/docs/agents/readymade/vibe-coder.md)
is this use case as a readymade agent.

## Send a Digest on a Schedule

A page changes every day, and a summary should land in the conversation
without a prompt from you. [Scheduler](../../../../scheduler-tool/docs/agents/tools/scheduler/README.md)
fires the prompt, [Web](../../../../web-tool/docs/agents/tools/web/README.md)
reads the page, and [Files](../../../../file-tool/docs/agents/tools/file/README.md)
keeps each day's digest.

### Ask for the Work

Ask in plain words, and name where the result goes.

> Every weekday at 8 read the release notes page, summarize what changed since yesterday, and save the digest in digests.

### See What the Tools Do

The agent saves the schedule with [`cron__create`](../../../../scheduler-tool/docs/agents/tools/scheduler/cron/README.md#schedule-a-prompt).
Each time the schedule fires, the agent's bridge starts a turn that
fetches the page and writes the digest, as [Scheduled Messages](../calls.md#scheduled-messages)
follows.

### Get the Most Value

Get the most from the combination by asking for one digest by hand
first, so the prompt is right before it repeats. A recurring schedule
asks you before it starts, as [When Scheduler Asks](../../../../scheduler-tool/docs/agents/tools/scheduler/README.md#when-scheduler-asks)
says. [Fitness Coach](../../../../../../../agents/docs/agents/readymade/fitness-coach.md)
uses schedules the same way.

## Ask About Local Link

A question about a command, a box, or the agent's own status has an
answer in the offline manual. [Link MCP](../../../../mcp/docs/agents/tools/mcp/README.md)
offers Local Link's commands as tools, so the agent reads the manual and
checks its own state without a guess.

```sh
lnk agent tool add mcp --agent start-me
```

### Ask for the Work

Ask in plain words, and name where the result goes.

> How do I move this agent to another machine, and is it running now?

### See What the Tools Do

The agent reads the manual, checks its status, and answers with the
exact commands. A command that changes something, such as starting or
stopping a box, asks you first, as [When Link MCP Asks](../../../../mcp/docs/agents/tools/mcp/README.md#when-link-mcp-asks)
says. [Start Me](../../../../../../../agents/docs/agents/readymade/start-me.md)
starts with Link MCP on for this reason.

### Get the Most Value

Get the most from Link MCP by pointing another client at it too: any
program that speaks the Model Context Protocol can add Link MCP as a
server. [Manage Tools](../../../../../agent/docs/agents/tools/use/README.md)
adds, removes, and lists the tools of any agent.
