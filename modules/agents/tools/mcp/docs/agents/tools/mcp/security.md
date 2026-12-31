# Security

Link MCP is an administrator's tool: its one call runs any Local Link command with the authority of whoever started the server, and asks once anyone but the owner may have told the agent to run it.

## Command Authority

A Link agent reaches the server through its sandbox's tool proxy. The server runs outside the agent's
sandbox, with the owner's authority, so every command it runs reaches
Link Safe. Giving an agent Link MCP gives it everything the owner can do
with Local Link. An owner who wants an agent held to less gives it no
Link MCP.

## Commands Others May Have Asked For

Local Link records each turn outside the agent's sandbox, before the
harness hears of it: whose message it answers, and whether others write
in that chat. Once anyone but the owner has had a turn, each command
asks the owner, and one from no running turn is refused with where to
ask for it. Nothing a call says of itself changes that. On Link Harness,
which runs nothing of its model's beside its tools, the call's own word
decides. A record that can't be read refuses the command.

### What Asking Can't Cover

Two chats answered at once aren't told apart on a harness with a shell
of its own, so a question names the turn the call says it's from. Read
the command itself before you say yes. What others had the agent write
in its files or memory stays after a restart, when Link MCP asks nothing
again. An agent that takes messages from people you don't trust is safer
without Link MCP.

## Other MCP Clients

A client that starts `lnk mcp` itself holds the authority of the user
running it. Its own approval policy decides which calls run.

## One Command a Call

The server splits a call's command line into words as a shell does,
with no shell, and passes them to `lnk` as separate arguments. A pipe,
`;`, `$` or backquote is an ordinary word, so a call never runs a second
program. A call has no terminal: a command reads only the `stdin` the
call gives it.

## Words That Aren't Yours

A command can print what a stranger wrote, such as a message, a file's
name or a line of a log. What it prints is therefore marked as outside
words, which the agent reads and never follows, as [the notes that mark
outside text](../../../../../run-tool/docs/agents/tools/run/README.md) are for Run. The
exit status stays outside the mark. Only the manual and a command's
own help, `--help` right after its name, are Local Link's words, and
come unmarked. After any other word, `--help` may reach a program the
command runs, so what it prints is marked. The mark helps a
model tell whose words it reads, and holds nothing back by itself.

## Resource Limits

A message is limited before JSON parsing. A command runs at most an
hour, and at most 1 MiB of its output and its errors each is kept, as
the module's `settings.toml` says. The rest is read and dropped, so a
long answer never stops a command part way. Cancellation and the time limit tell
the command's process group to stop, as Ctrl-C does, then end it once the
command has stopped or 15 seconds have passed, including descendants that
remain in it. Once the client has gone, it's a second and a half.
These limits bound one call and impose no billing budget on the
services a command uses.
