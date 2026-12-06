# Codex for Link

The Codex adapter, `lnk-codex`: Link installs, sandboxes and runs Codex
over its Agent Client Protocol (ACP) adapter.

<!-- docs-tree:start -->

## Docs

### Pages

- [Codex](docs/agents/harnesses/codex/README.md): Codex is OpenAI's coding agent, and Link runs it as a harness over its Agent Client Protocol (ACP) adapter, in Link's sandbox, with your OpenAI or OpenRouter key
  - [Codex Guide](docs/agents/harnesses/codex/guide.md): Run Codex with an OpenAI or OpenRouter API key, or a compatible local Responses API runtime
  - [Runtime](docs/agents/harnesses/codex/more/runtime.md): The Codex adapter installs, configures, and runs the native harness for Link

### More

- [Developing](docs/agents/harnesses/codex/more/developing.md): Build and inspect the codex adapter from its workspace package
- [Decisions](docs/agents/harnesses/codex/decisions.md): Why `lnk-codex` runs Codex the way it does
- [Security](docs/agents/harnesses/codex/security.md): What `lnk-codex` installs and runs, beyond what Link's sandbox guarantees every harness
- [Troubleshooting](docs/agents/harnesses/codex/troubleshooting.md): What to do when Codex doesn't install, start or answer

<!-- docs-tree:end -->

## Code

- [`externals.json`](externals.json): the pinned Node and adapter
- [`main.rs`](src/main.rs): the adapter's commands
