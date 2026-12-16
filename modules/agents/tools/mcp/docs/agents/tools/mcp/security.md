# Security

Link MCP is an administrator's tool: its one call runs any Local Link command with the authority of whoever started the server, and asks nothing.

## Command Authority

A Link agent reaches the server through its sandbox's tool proxy, which
registers it asking for no call. The server runs outside the agent's
sandbox, with the owner's authority, so every command it runs reaches
Link Safe. Giving an agent Link MCP gives it everything the owner can do
with Local Link. An owner who wants an agent held to less gives it no
Link MCP.

## Other MCP Clients

A client that starts `lnk mcp` itself holds the authority of the user
running it. Its own approval policy decides which calls run.

## One Command a Call

The server splits a call's command line into words as a shell does,
with no shell, and passes them to `lnk` as separate arguments. A pipe,
`;`, `$` or backquote is an ordinary word, so a call never runs a second
program. A call has no terminal: a command reads only the `stdin` the
call gives it.

## Resource Limits

A message is limited before JSON parsing. A command runs at most an
hour, and at most 1 MiB of its output and its errors each is kept, as
the module's `settings.toml` says. Cancellation and the time limit stop
the command's process group, including descendants that remain in it.
These limits bound one call and impose no billing budget on the
services a command uses.
