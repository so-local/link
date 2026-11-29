# Tool Details

> Understand Tools and Their Boundaries

Tool Details says which harnesses run which tools and how a harness's own
tools sit beside Link's. Learn who owns each provider, how a team shares
one tool, and how delegated work is kept in [Decisions](decisions.md), and
put the tools to work in the [Tools Guide](guide.md).

## Which Harness Has Which

Memory, Web, Browser, Desktop, and Link MCP work in any harness.
Scheduler works in any harness that reads who a message is from, as
every harness that comes with Local Link does. Run, File, and Code work
in a harness that keeps to the files folder's layout, which today is
Link Harness, since other harnesses bring files, a shell, and code of
their own. Desktop works only on Linux, and every other tool works on
Linux and macOS.

### Tools Know No Harness

A tool knows nothing of the harness that calls it. What a tool reads of
an agent, such as a conversation's folder, it reads in a documented
format, so any harness that speaks MCP reaches any tool.

## Harness's Own Tools

A harness may bring tools of its own, such as a shell and a file editor,
and Link's tools sit beside them. Local Link turns off a harness's own
scheduler so no job fires twice, as with Hermes and OpenClaw. Local Link
adds its tools in the harness's own MCP settings and removes only its
own. Each harness's page says what the harness keeps:
[Harnesses](../../../../../agent/docs/agents/harnesses/use/README.md).

<!-- docs-tree:start -->

## Docs

### Pages

- [Tools Guide](guide.md): Combine Link's tools to finish real work, such as a cited report, a tested fix, a daily digest, or an answer about Local Link itself

### More

- [Decisions](decisions.md): Where Link's tools live, why they are named and shared as they are, how a team's tool runs once for the team, and how a coordinator's delegated work is kept

<!-- docs-tree:end -->
