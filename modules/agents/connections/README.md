# Connections

Connections are how you reach your agent. This folder holds the webhook module and the shared rules every connection module follows.

<!-- docs-tree:start -->

## Docs

### Pages

- [Connections](docs/agents/connections/README.md): Text your agent from the apps you already use
  - [In a Chat](docs/agents/connections/in-a-chat.md): Your agent shows its work, trades files with you, and survives a restart

### Modules

- [Webhooks for Link](webhook/README.md): The webhook module, `lnk-webhook-connection`, checks each post to an agent's own webhooks (`lnk agent webhook`)

### Packages

- [Connection Contract](contract/README.md): `link-connection-contract` is the shared agreement between the agent module and each connection module

<!-- docs-tree:end -->
