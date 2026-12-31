# Host Fixture

`lnk-agent-place-fixture` demonstrates how a host serves agents, as the [hosted-agent contract](../../../modules/agents/agent/contract/place/docs/agents/more/interface/contract/hosting.md)
describes, using inspectable files instead of running agents. Tests exercise moves,
backups, chat and refusals without a hosting account. It is never shipped.

## Code

- [`call.rs`](src/call.rs): typed calls, a chat streamed as its events and storage's file actions on an agent's folders (`files.rs`), and their controls for tests
- [`declared/`](declared/actions.toml): the agent place contract's `agent-*` commands it implements, which its command line is generated from
- [`host.rs`](src/host.rs): agent records, backups and teams
- [`main.rs`](src/main.rs): request dispatch, logging and failure controls
- [`moves.rs`](src/moves.rs): copy, sealed switch, handover, and abort, for an agent and (`teams.rs`) for a whole team
