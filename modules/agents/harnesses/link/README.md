# Link Harness

Link Harness, `lnk-harness`, is Local Link's own harness, run like any other. It is a small router that answers the Agent Client Protocol (ACP), calls the model through Local Link's proxy, and keeps the conversation as events in the agent's files.

<!-- docs-tree:start -->

## Docs

### Pages

- [Link Harness](docs/agents/harnesses/link/README.md): Link Harness runs your agent from plain files you can read and change
  - [Customize Link Harness](docs/agents/harnesses/link/customize.md): Change who your agent is, what it's told, and how long it may work
  - [Agent Client Protocol](docs/agents/harnesses/link/more/acp/README.md): Link Harness speaks ACP, so an ACP client can open a session on one of its conversations, prompt it, and receive the answer as it's written, with the tool calls beside it
  - [Commands](docs/agents/harnesses/link/commands/README.md): A command is an owner's slash message that Link Harness handles
  - [Files and Voice Notes](docs/agents/harnesses/link/media/README.md): Link Harness reads the images, documents and voice notes a message holds, from the Agent Client Protocol (ACP), or from any of Local Link's connections, and keeps each as a file in the conversation's folder
  - [Conversations](docs/agents/harnesses/link/conversations.md): Link Harness retains conversations in your agent’s files or through its storage driver
  - [Chat Places](docs/agents/harnesses/link/chat-place/README.md): Link Harness finds the chats your agent kept in a bucket or database, and goes on without a place that no longer answers
  - [Harness Benchmarks](docs/agents/harnesses/link/benchmarks.md): Link Harness uses less memory and processor time per message than Claude Code, Codex, DeepSeek, OpenClaw, and Hermes run on their own

### More

- [Developing](docs/agents/harnesses/link/more/developing.md): `lnk-harness` is Link Harness, the harness a Link agent runs by default: a small router in Rust that answers you, keeps the thread, and calls the tools Link runs for it
- [Decisions](docs/agents/harnesses/link/decisions.md): Why Link Harness works the way it does
- [Troubleshooting](docs/agents/harnesses/link/troubleshooting.md): What to do when Link Harness doesn't answer, or answers wrong

<!-- docs-tree:end -->

- [Decisions](docs/agents/harnesses/link/commands/decisions.md): Why Link Harness's commands work the way they do
- [Decisions](docs/agents/harnesses/link/media/decisions.md): Why Link Harness reads images and documents the way it does

## Code

- [`acp.rs`](src/acp.rs): ACP, where every client reaches it
- [`main.rs`](src/main.rs): the adapter and `serve`
- [`model.rs`](src/model.rs): calling the model
- [`store.rs`](src/store.rs): what the harness reads and writes
- [`turn.rs`](src/turn.rs): one turn
