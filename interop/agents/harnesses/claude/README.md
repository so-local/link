# Claude Code for Link

The Claude Code adapter, `lnk-claude`: Link installs, sandboxes and
runs Claude Code over its Agent Client Protocol (ACP) adapter.

<!-- docs-tree:start -->

## Docs

### Pages

- [Claude Code](docs/agents/harnesses/claude/README.md): Claude Code is Anthropic's coding agent, which Link runs as a harness
  - [Runtime](docs/agents/harnesses/claude/more/runtime.md): The Claude Code adapter installs, configures, and runs the native harness for Link

### More

- [Developing](docs/agents/harnesses/claude/more/developing.md): Build and inspect the claude adapter from its workspace package
- [Decisions](docs/agents/harnesses/claude/decisions.md): Why `lnk-claude` runs Claude Code the way it does
- [Security](docs/agents/harnesses/claude/security.md): What `lnk-claude` installs and runs, beyond what Link's sandbox guarantees every harness
- [Troubleshooting](docs/agents/harnesses/claude/troubleshooting.md): What to do when Claude Code doesn't install, start or answer

<!-- docs-tree:end -->

## Code

- [`externals.json`](externals.json): the pinned Node and adapter
- [`main.rs`](src/main.rs): the adapter's commands
