# Notepad Tool Contract

`link-notepad-tool-contract` holds Link Notepad's command line and its calls, which the agent module builds and `lnk-notepad-tool` reads.

<!-- docs-tree:start -->

## Docs

- [Notepad Tool Command Line](docs/agents/tools/notepad/more/command-line.md): `link-notepad-tool-contract` gives the callers of Link Notepad, `lnk-notepad-tool`, its `serve` command's runtime arguments as a Rust type and the command line that gives them

<!-- docs-tree:end -->

## Code

- [`build.rs`](build.rs): generates the code `cli.rs` includes, and the calls the tool declares, from the declarations
- [`cli.rs`](src/cli.rs): its runtime arguments and their command line, generated from the tool's declarations
- [`lib.rs`](src/lib.rs): the crate's root, and the calls a caller adds the tool with
