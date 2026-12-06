# Link Browser

Link Browser (`lnk-browser-tool`) lets an agent open pages in a Chromium of its own, in a sandbox, then read, click, type into, and screenshot them.

<!-- docs-tree:start -->

## Docs

### Pages

- [Browser](docs/agents/tools/browser/README.md): Your agent uses a browser of its own on Linux and macOS: the agent opens pages, reads them, clicks, types into forms, and sees screenshots
  - [Browser Guide](docs/agents/tools/browser/guide.md): Use Browser to book, fill in, and check pages that need a real browser, and to test your own sites

### References

- [Browser Tool Functions](docs/agents/tools/browser/functions.md): Every function the `browser-tool` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them

### Packages

- [Browser Tool Contract](contract/README.md): `link-browser-tool-contract` holds Link Browser's command line, which the agent module builds and `lnk-browser-tool` reads

### More

- [Developing](docs/agents/tools/browser/more/developing.md): `lnk-browser-tool` is Link Browser: an MCP server over stdio whose calls drive a headless Chromium, for any harness to reach as a tool
- [Decisions](docs/agents/tools/browser/more/decisions.md): Why Link Browser drives a browser of its own, behind one wall on each computer, and leaves the network rule to Link's proxy
- [Security](docs/agents/tools/browser/security.md): What keeps your agent's browser to the agent's hosts on each computer, and what the browser on a Mac gives up for running at all
- [Troubleshooting](docs/agents/tools/browser/troubleshooting.md): What to do when your agent's browser doesn't start, reach a page or keep a sign-in

<!-- docs-tree:end -->

## Code

- [`lib.rs`](src/lib.rs): the browser and its pages
- [`main.rs`](src/main.rs): the program
- [`mcp.rs`](src/mcp.rs): the MCP server and its tools
