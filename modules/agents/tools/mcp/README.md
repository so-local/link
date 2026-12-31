# Link MCP

Link MCP gives a client that speaks the Model Context Protocol (MCP) one
tool, `lnk`, which runs any Local Link command as the person who started
it.

<!-- docs-tree:start -->

## Docs

### Pages

- [Link MCP](docs/agents/tools/mcp/README.md): Link MCP gives an agent one tool, `lnk`, that runs any Local Link command as you

### References

- [MCP Functions](docs/agents/tools/mcp/functions.md): Every function the `mcp` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them
- [MCP Commands](docs/more/reference/modules/agents/mcp.md): Look up what each command does and the flags it takes

### More

- [Security](docs/agents/tools/mcp/security.md): Link MCP is an administrator's tool: its one call runs any Local Link command with the authority of whoever started the server, and asks once anyone but the owner may have told the agent to run it
- [Troubleshooting](docs/agents/tools/mcp/troubleshooting.md): What to do when Link MCP answers a call with an error

<!-- docs-tree:end -->

## Code

- [`cli.rs`](src/cli.rs): the server's command line, generated from `actions.toml` and `types.toml`
- [`lib.rs`](src/lib.rs): installed tool discovery, protocol replies and command execution
- [`main.rs`](src/main.rs): command entry point
- [`transport.rs`](src/transport.rs): bounded stdio transport and cancellation
