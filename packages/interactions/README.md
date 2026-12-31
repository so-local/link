# Interactions

Interactions coordinates questions, approvals, and stops, and keeps each agent's in files of its own.

<!-- docs-tree:start -->

## Docs

### Pages

- [Interactions](docs/more/libraries/interactions/interactions.md): Link Interactions asks an agent's owner questions and keeps what the owner stopped
  - [Stop Files](docs/more/libraries/interactions/interactions/stops.md): Each agent has a few small files of what its owner stopped, paused, archived or deleted
  - [Turns](docs/more/libraries/interactions/interactions/turns.md): Link's side keeps which messages an agent is answering, and whether anyone but its owner has had one answered since the agent started
- [Question Files](docs/more/libraries/interactions/questions.md): Each agent has a folder of its own for what it asks its owner, so one agent's questions never slow or block another's

### Packages

- [Interaction Contract](contract/README.md): Interaction Contract holds the stable references that scheduling and interactions share, with no runtime or storage code

### More

- [Interaction Decisions](docs/more/libraries/interactions/interactions/decisions.md): Questions, approvals and stops are small files of one agent's own, while hosts and resource sources keep execution authority
- [Interaction Security](docs/more/libraries/interactions/interactions/security.md): Interaction authority depends on trusted source and owner connections around private files

<!-- docs-tree:end -->

## Code

- [`lib.rs`](src/lib.rs): public engine interface and contract types
- [`questions.rs`](src/questions.rs): an agent's question files
- [`reply.rs`](src/reply.rs): shared targeting and answer grammar
- [`stops.rs`](src/stops.rs): an agent's stop files
