# Link Notepad

Link Notepad (`lnk-notepad-tool`) lets an agent keep notes for itself with one call, `remember`, which its harness puts in every prompt of its owner's conversations.

<!-- docs-tree:start -->

## Docs

### Pages

- [Notepad](docs/agents/tools/notepad/README.md): Notepad lets your agent keep short notes for itself, which its harness puts in every prompt of your own conversations

### References

- [Notepad Tool Functions](docs/agents/tools/notepad/functions.md): Every function the `notepad-tool` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them

### Packages

- [Notepad Tool Contract](contract/README.md): `link-notepad-tool-contract` holds Link Notepad's command line and its calls, which the agent module builds and `lnk-notepad-tool` reads

### More

- [Developing](docs/agents/tools/notepad/more/developing.md): `lnk-notepad-tool` is Link Notepad: an MCP server over stdio whose one call, `remember`, writes an agent's notes
- [Decisions](docs/agents/tools/notepad/more/decisions.md): Why Notepad is a tool of its own, and how it writes, bounds, and keeps the agent's notes

<!-- docs-tree:end -->

## Code

- [`cli.rs`](src/cli.rs): the server's command line, generated from `actions.toml` and `types.toml`
- [`limits.rs`](src/limits.rs): its fixed values, read from `limits.toml`
- [`main.rs`](src/main.rs): command entry point
- [`mcp.rs`](src/mcp.rs): the MCP server on standard input and output, and whose call `remember` takes
- [`notes.rs`](src/notes.rs): the notes file, written whole in one step, one writer at a time
