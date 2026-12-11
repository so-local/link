# Browser Tool Contract

`link-browser-tool-contract` holds Link Browser's command line, which the agent module builds and `lnk-browser-tool` reads.

<!-- docs-tree:start -->

## Docs

- [Browser Tool Command Line](docs/agents/tools/browser/more/command-line.md): `link-browser-tool-contract` gives the callers of `lnk-browser-tool` its runtime arguments as types, `BrowserToolServeArgs`, and the command line each one's `argv` writes, generated from the tool's `actions.toml`, as the parser the tool…
- [Finding Chromium](docs/agents/tools/browser/more/contract.md): `link-browser-tool-contract` finds the Chromium program on this machine, so the browser and the agent module start the same program

<!-- docs-tree:end -->

## Code

- [`cli.rs`](src/cli.rs): its runtime arguments and their command line, generated from the tool's declarations
- [`find.rs`](src/find.rs): finding the Chromium program on this machine, and the launcher scripts that start it
- [`lib.rs`](src/lib.rs): the crate's root
- [`program.rs`](src/program.rs): the Chromium program an agent's specification names, checked: an executable program by its absolute path, never a script
