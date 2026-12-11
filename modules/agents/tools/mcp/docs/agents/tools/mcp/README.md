# Link MCP

> Local Link's Commands as Tools for Any Agent

**Link MCP lets an agent read Local Link's documentation and call the
Local Link commands that installed modules expose to agents.** A Link
agent gets Link MCP as a tool, any other client that speaks the Model
Context Protocol (MCP) can add it as a server, and
[MCP Functions](functions.md) lists every command it offers.

```sh
lnk agent start
lnk agent tool add mcp
```

Start your agent and add Link MCP, which is off by default and on in
the [Start Me](../../../../../../../../agents/docs/agents/readymade/start-me.md)
and Vibe Coder readymade agents. Then ask your agent
what it can do, or how to turn on a capability.

<!-- tool:works-on -->
## What Link MCP Works On

Link MCP works on Local Link's own commands: each one an installed
module declares as a tool for agents, routed as a command and offered
on the `tool` surface, never a hidden one. [MCP Functions](functions.md)
is generated from those declarations, so its list is always the set
Link MCP serves. Login, credentials, permission grants, and tool
installation are never offered.

<!-- tool:functions -->
## Link MCP Functions

Each function is its command's words joined by two underscores, so
[`lnk box list`](../../../../../../../compute/box/docs/services/boxes/guide.md#list-your-boxes) is [`box__list`](functions.md#box__list), and takes the
command's declared arguments by name and type. A Link agent sees them
as `mcp__manual__show` and so on, and Link MCP fills in the agent itself
on every agent command, so the model never names one.

### Read the Manual and the Agent's Status

[`manual__show`](functions.md#manual__show) reads the offline manual,
and [`agent__tool__list`](functions.md#agent__tool__list) lists the
agent's tools, so the agent says what it can do and how to turn on
more. Installing a module alone turns nothing on, and the agent can't
grant itself more access.

### Results

A command that answers JSON comes back as text and as structured
content, with a list or a single value under `result`. The manual and
other text commands come back as text. A failed command is a tool
error, and an unknown name or bad input is refused before anything
runs.

<!-- tool:reach -->
## What Link MCP Reaches

Link MCP runs outside the agent's sandbox, with Local Link's own
command authority, and passes checked arguments straight to `lnk`, with
no shell and no terminal input. The agent's definition binds the agent's
ID outside the model's inputs, so a Link agent's reads show only its own
capabilities. [Security](security.md) describes the boundary.

<!-- tool:asking -->
## When Link MCP Asks

A function whose command only reads runs without asking, and every
other, such as [`box__start`](functions.md#box__start), asks you first
through the agent's sandbox. `lnk mcp --read-calls` prints the
read-only names as a JSON array, which Local Link gives the sandbox as
the calls it allows. A question waits as long as `[connections]
ask_wait` says, ten minutes in Link's specification.

### Another MCP Client

A client that starts `lnk mcp` itself holds the command authority of
the user running it. Local Link's sandbox asks nothing there, so the
client's own approval policy decides which calls run, and may allow the
read-only names without asking.

```sh
lnk mcp --read-calls
```

<!-- tool:runs -->
## How Link MCP Runs

Link MCP runs each call as its `lnk` command, up to 8 at once, each
held to the time limit and answer size its command declares. Cancelling
a call or passing its deadline stops the command's whole process group.
[How a Tool Call Runs](../../../../../docs/agents/tools/calls.md)
follows the whole loop.

<!-- tool:cost -->
## What Link MCP Costs

Link MCP costs nothing of its own. A command it runs, such as starting
a box in a cloud account, costs what that command costs when you run
it.

<!-- tool:settings -->
## Link MCP Settings

`[tool.mcp]` in the agent's specification holds `enabled`, false in
Link's. The [Agent Specification](../../../../../../agent/docs/config/specs/agent.md#tool)
describes the key.

<!-- tool:limits -->
## Link MCP Limits

A message is at most 1 MiB, and at most 16 KB of a command's error
output is kept. Each command's own deadline and answer size bound a
call, and no limit here bounds what an outside service bills.

<!-- inventory:tool-limits:mcp:start -->

Link MCP has no fixed limits of its own in a `limits.toml` file.

<!-- inventory:tool-limits:mcp:end -->

<!-- tool:where -->
## Where Link MCP Works

Link MCP works on Linux and macOS, in any harness and in any MCP client, such as Claude
Code, Codex, or Claude Desktop, that starts `lnk mcp` over standard
input and output.

```sh
lnk mcp
```

<!-- tool:keeps -->
## What Link MCP Keeps

Link MCP keeps nothing of its own. A Link agent's definition of it is
kept with the agent's other sandbox tools, owned by you and never
writable by the agent.

<!-- docs-tree:start -->

## Docs

### References

- [MCP Functions](functions.md): Every function the `mcp` module's program offers a model once an agent's harness adds the tool: each command an installed module offers its agent as a tool, named by its words joined with `__`, with its description and input schema as the…

### More

- [Security](security.md): Command tools retain the calling client's approval boundary and bind agent reads to the selected agent

<!-- docs-tree:end -->
