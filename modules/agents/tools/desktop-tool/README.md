# Link Desktop

Link Desktop (`lnk-desktop-tool`) gives an agent a virtual desktop of its own, which the agent sees as screenshots and works with the mouse and keys.

<!-- docs-tree:start -->

## Docs

### Pages

- [Desktop](docs/agents/tools/desktop/README.md): Your agent works a virtual desktop, seen as screenshots and worked with the mouse and keys, so the agent can use programs with no command line or API
  - [Desktop Guide](docs/agents/tools/desktop/guide.md): Use Desktop on Linux to work programs that have no command line or API, by screenshot, mouse, and keyboard

### References

- [Desktop Tool Functions](docs/agents/tools/desktop/functions.md): Every function the `desktop-tool` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them

### Packages

- [Desktop Tool Contract](contract/README.md): `link-desktop-tool-contract` holds Link Desktop's command line, which the agent module builds and `lnk-desktop-tool` reads

### More

- [Developing](docs/agents/tools/desktop/more/developing.md): `lnk-desktop-tool` is Link Desktop: an MCP server over stdio whose calls see and work an `Xvfb` display, for any harness to reach as a tool
- [Decisions](docs/agents/tools/desktop/more/decisions.md): Why Link Desktop gives an agent a virtual desktop of its own
- [Troubleshooting](docs/agents/tools/desktop/troubleshooting.md): What to do when your agent's desktop doesn't start, stays black, or a program can't open it

<!-- docs-tree:end -->

## Code

- [`lib.rs`](src/lib.rs): the desktop, on `Xvfb`
- [`main.rs`](src/main.rs): the program
- [`mcp.rs`](src/mcp.rs): the MCP server and its tools
