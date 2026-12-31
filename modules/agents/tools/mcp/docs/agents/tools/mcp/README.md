# Link MCP

> One Tool That Runs Any Local Link Command

**Link MCP gives an agent one tool, `lnk`, that runs any Local Link command as you.** The agent can do everything you can do with Local Link. A Link agent gets it as a tool, any other client that speaks the
Model Context Protocol (MCP) can add it as a server, and
[MCP Functions](functions.md) shows its one function as the model
receives it.

```sh
lnk agent start
lnk agent tool add mcp
```

Start your agent and add Link MCP. Link Up, the agent your first
[`lnk agent start`](../../../../../../agent/docs/agents/README.md#start-your-agent) creates, has it already. Then ask your agent to make
a new agent, import a team, or make a box.

<!-- tool:works-on -->
## What Link MCP Works On

**Link MCP works on everything Local Link does.** Agents, teams, boxes,
clouds, secrets, permissions and tools are all reached by `lnk`
commands, and Link MCP runs every one of them. No command is left out.

<!-- tool:functions -->
## One Function, `lnk`

**Link MCP has one function, `lnk`.** It takes a command line exactly
as you'd type it after `lnk`, such as `agent create gardener --from
vibe-coder`, and answers with what the command printed, marked as
[words that aren't yours](security.md#words-that-arent-yours). A failed
command's answer ends with its exit status and is marked as an error.
The function also takes an optional `stdin`, for a command that reads
its standard input, such as a secret's value.

### Learning a Command

**The agent learns a command by running it.** `man` reads Local Link's
manual, and `--help` on any command shows its flags. The function's own
description is a few lines, so Link MCP adds almost nothing to the
agent's context however many commands Local Link has.

### Splitting the Command Line

**Link MCP splits the command line as a shell splits words, with no
shell.** Quotes group words, and a leading `lnk` is dropped, since a
model often writes it. A pipe, a `;` or a `$` is an ordinary word, so a
call runs exactly one command.

<!-- tool:reach -->
## What Link MCP Reaches

**Link MCP runs outside the agent's sandbox, as you.** Your agent's own
commands stay inside its sandbox. Its `lnk` calls run with your
authority, so they reach Link Safe, where agents, permissions and
secrets live. An agent with Link MCP can change any agent's permissions,
its own included. [Security](security.md) describes the boundary.

<!-- tool:asking -->
## When Link MCP Asks

**Link MCP asks nothing while only you talk to your agent.** An agent
with Link MCP is an administrator, as you are at your terminal. A
command that asks you to confirm takes `--yes` from the agent. To run
Local Link a different way, make an agent without Link MCP.

### Once Others Talk to Your Agent

**Link MCP asks you before each command once someone else has talked to
your agent.** A teammate, a member of a shared chat, and a webhook all
count, and so does your own message in a chat others write in. The
question shows the exact command and whose turn wants it, and reaches
only your own chats and your desktop. A no covers that very call for the
rest of the turn. Starting the agent again begins anew.

### On Link Harness

**Link Harness keeps your own chats free of questions.** Nothing its
model runs can make a call for it, so Link MCP takes its word for whose
turn a call is from. A command asks only when it's from someone else's
turn or a chat others write in.

<!-- tool:runs -->
## How Link MCP Runs

Link MCP runs each call as its `lnk` command with no terminal, up to 8
at once. Cancelling a call or passing its time limit tells the command to
stop, as Ctrl-C does, so it can stop what it began, such as the turn
[`lnk agent chat send`](../../../../../../agent/docs/agents/chat/README.md#send-one-message-from-a-script) waits on. Its whole process group is ended once it
has stopped, or after 15 seconds. When the client itself goes, each command
still running is told to stop the same way, and has a second and a half.

### Another Agent's Question

When your agent sends another agent a message with `lnk agent chat send` and that one asks
you something, [the question shows in your agent's own chat](../../../../../../agent/docs/agents/chat/how-it-works.md#answer-a-question-of-a-message-your-agent-sent).
[How a Tool Call Runs](../../../../../docs/agents/tools/calls.md)
follows the whole loop.

<!-- tool:cost -->
## What Link MCP Costs

Link MCP costs nothing of its own. A command it runs, such as creating a
box in a cloud account, costs what that command costs when you run it.

<!-- tool:settings -->
## Link MCP Settings

`[tool.mcp]` in the agent's specification holds `enabled`, false in
Link's. The [Agent Specification](../../../../../../agent/docs/config/specs/agent.md#tool)
describes the key.

<!-- tool:limits -->
## Link MCP Limits

A message is at most 1 MiB. A command runs at most an hour, since moving
an agent or making a box takes minutes. Link's specification gives the
tool the same hour (`[tool.mcp] timeout`), so the agent's harness doesn't
cut a command short first. At most 1 MiB of its output and its errors
each is kept, and the answer says when there was more.

<!-- inventory:tool-limits:mcp:start -->

Link MCP has no fixed limits of its own in a `limits.toml` file.

<!-- inventory:tool-limits:mcp:end -->

<!-- tool:where -->
## Where Link MCP Works

Link MCP works on Linux and macOS, in any harness and in any MCP client,
such as Claude Code or Claude Desktop, that starts `lnk mcp` over
standard input and output.

```sh
lnk mcp
```

<!-- tool:keeps -->
## What Link MCP Keeps

Link MCP keeps nothing of its own. A Link agent's definition of it is
kept with the agent's other sandbox tools, owned by you and never
writable by the agent. [Troubleshooting](troubleshooting.md) says what each error means and how to fix it.

<!-- docs-tree:start -->

## Docs

### References

- [MCP Functions](functions.md): Every function the `mcp` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them

### More

- [Security](security.md): Link MCP is an administrator's tool: its one call runs any Local Link command with the authority of whoever started the server, and asks once anyone but the owner may have told the agent to run it
- [Troubleshooting](troubleshooting.md): What to do when Link MCP answers a call with an error

<!-- docs-tree:end -->
