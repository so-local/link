# Harnesses

Harness adapters let Local Link install, configure, and run other
projects' agent harnesses. Each adapter is a module you install.

<!-- docs-tree:start -->

## Docs

### Pages

- [Harness Adapters](docs/agents/harnesses/adapters/README.md): Run a third-party harness through Local Link's agent commands, with your model, files, tools, and messaging connections
  - [Compare Harnesses](docs/agents/harnesses/adapters/compare.md): Compare the harnesses Link can create and control, the existing installations it can adopt, and the state each adapter can transfer

### Modules

- [Claude Code for Link](claude/README.md): The Claude Code adapter, `lnk-claude`: Link installs, sandboxes and runs Claude Code over its Agent Client Protocol (ACP) adapter
- [Codex for Link](codex/README.md): The Codex adapter, `lnk-codex`: Link installs, sandboxes and runs Codex over its Agent Client Protocol (ACP) adapter
- [DeepSeek Harness for Link](deepseek/README.md): The DeepSeek Harness adapter, `lnk-deepseek`, lets Local Link install, sandbox, and run DeepSeek Harness (`dsh`)
- [Hermes Agent for Link](hermes/README.md): The Hermes Agent adapter, `lnk-hermes`, lets Local Link install, sandbox, and run Hermes Agent
- [OpenClaw for Link](openclaw/README.md): The OpenClaw adapter, `lnk-openclaw`, lets Local Link install, sandbox, and run OpenClaw

### More

- [Decisions](docs/agents/harnesses/adapters/decisions.md): Why Link integrates third-party harnesses through shared contracts while keeping their native differences in adapters

<!-- docs-tree:end -->
