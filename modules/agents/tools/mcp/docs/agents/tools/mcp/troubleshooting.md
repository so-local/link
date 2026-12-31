# Troubleshooting

What to do when [Link MCP](README.md) answers a call with an error. Start by checking that the agent has the tool, then use the symptom below to choose the next check.

```sh
lnk agent tool list
```

## Unclosed Quote

Link prints "the command line has an unclosed quote". The call's `command` has a quote with no partner. Link MCP splits the line as a shell splits words, so every quote must close. Send the command again with its quotes paired, or without quotes when no word holds a space.

## Empty Command Line

Link prints "the command line is empty". The call's `command` held nothing, or only `lnk`. Link MCP drops a leading `lnk`, so the line must name a command after it. Send a command such as `agent list`, or `man` to read the manual.

## Command Fails With "(exit status 1)"

The command ran and refused, and the answer ends with the exit status after what the command printed. Read the message above the status, then run the command's help to see its flags. A failed command's answer is marked as an error, so the agent knows to change its call.

```sh
lnk agent create --help
```

## Pipe, Semicolon, or Dollar Sign Does Nothing

Link MCP runs one command per call, with no shell. A `|`, `;`, `$`, or backquote reaches `lnk` as an ordinary word, so the command usually refuses it. Make one call for each command, and use the `stdin` argument to feed a command its input.

## Command Stopped at the Time Limit

Link prints "the command passed its time limit and was stopped". The command ran for more than an hour, so Link MCP told it to stop, as Ctrl-C does, then ended its whole process group. Moving an agent or making a box takes minutes, so a command this slow is worth running yourself in a terminal to see where it waits.

## Command Printed More Than the Tool Keeps

The answer ends with "(the first 1048576 of 2097152 bytes it printed there)". The command ran to its end, and its exit status is its own, so don't run it again for the change it made. To see the rest, ask for less, such as one resource's `show` instead of a whole `list`.

## "Request capacity exceeded or duplicate ID"

Eight calls were already running, or a call reused the ID of one that had not finished. Wait for a running call to end, then send the call again with a new ID. [How Link MCP Runs](README.md#how-link-mcp-runs) gives the limit.

## MCP Message Too Large

The call is refused with "the message is over 1048576 bytes, the most one holds, so nothing was run". Other calls go on. Send less in `command` and `stdin`, and put a large value in a file the command reads by its path.

## Command Waits for a Confirmation

A call has no terminal, so a command that asks you to confirm cannot be answered. Add `--yes` to the command when you agree to what it would ask. [When Link MCP Asks](README.md#when-link-mcp-asks) says when Link MCP itself asks you first.

## Command Is From No Conversation

The call is refused with "this call is from no conversation the agent is answering". Someone else has talked to the agent since it started, and the turn that made the call is over, or a subagent of the harness's own made it. Ask for the command again in a chat of your own with the agent, then answer the question it asks.
