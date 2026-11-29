# Link MCP

Link MCP offers Local Link commands as tools to a client that speaks the
Model Context Protocol (MCP). The tools include the offline documentation
and the running agent's capabilities.

<!-- docs-tree:start -->

## Docs

### Pages

- [Link MCP](docs/agents/tools/mcp/README.md): Link MCP lets an agent read Local Link's documentation and call the Local Link commands that installed modules expose to agents

### References

- [MCP Functions](docs/agents/tools/mcp/functions.md): Every function the `mcp` module's program offers a model once an agent's harness adds the tool: each command an installed module offers its agent as a tool, named by its words joined with `__`, with its description and input schema as the…
- [MCP Commands](docs/more/reference/modules/agents/mcp.md): Every command the `mcp` module offers, from its declarations, in order of the resource each acts on

### More

- [Security](docs/agents/tools/mcp/security.md): Command tools retain the calling client's approval boundary and bind agent reads to the selected agent

<!-- docs-tree:end -->

## Code

- [`cli.rs`](src/cli.rs): the server's command line, generated from `actions.toml` and `types.toml`
- [`lib.rs`](src/lib.rs): installed tool discovery, protocol replies and command execution
- [`main.rs`](src/main.rs): command entry point
- [`transport.rs`](src/transport.rs): bounded stdio transport and cancellation
