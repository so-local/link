# Webhook Module

> Webhooks Let Your Apps Nudge Your Agent

**The webhook module checks each post to your agent's webhooks.** `lnk-webhook-connection` is the
module `lnk agent webhook` needs. Your agent's bridge hands the module [each
post](../../../../../../agent/docs/agents/connections/connect/webhook/README.md), and only a post the module accepts reaches your agent.

<!-- quickstart -->

## Add the Webhook Module

Add the module before you make your first webhook. Until you do, your agent
answers every post with a `503`, which tells the sender to try again later.
[Webhooks](../../../../../../agent/docs/agents/connections/connect/webhook/README.md) takes you from here to a working one, with GitHub or a
script of your own.

```sh
lnk mod add webhook-connection
```

## Know What the Module Accepts

A post has to be signed with the webhook's secret, hold JSON or text, and be
at most 1 MiB. A post your agent already took is refused, so nobody can send
it twice. [Security](security.md) covers signatures
and changing a secret, and the [validator protocol](more/protocol.md)
is for people working on the module.

<!-- docs-tree:start -->

## Docs

- [Validator Protocol](more/protocol.md): The webhook validator receives signed posts from the agent bridge and returns an acceptance verdict
- [Security](security.md): How a post to one of your agent's webhooks is checked, beyond what every webhook's secret gets, which Link's Credentials page covers

<!-- docs-tree:end -->
