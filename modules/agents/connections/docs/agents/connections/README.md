# Connections

> Connections for Your Agent’s Chats

**Text your agent from the apps you already use.** Your agent answers you
and no one else until you share it.

- [Telegram](../../../../../../interop/agents/connections/telegram/docs/agents/connections/telegram/README.md)
- [Slack](../../../../../../interop/agents/connections/slack/docs/agents/connections/slack/README.md)
- [Discord](../../../../../../interop/agents/connections/discord/docs/agents/connections/discord/README.md)
- [Signal](../../../../../../interop/agents/connections/signal/docs/agents/connections/signal/README.md)
- [Webhook Module](../../../webhook/docs/agents/connections/webhook/README.md)

<!-- quickstart -->

## Connect an App

Pick the app you already use. `lnk` walks you through giving your agent an
account of its own there, then checks that you're its owner. Your agent
can be on several apps at once.

```sh
lnk agent start
lnk agent connect telegram
```

### Pick an App

[Telegram](../../../../../../interop/agents/connections/telegram/docs/agents/connections/telegram/README.md) is the
quickest, since you only need a Telegram account. [Slack](../../../../../../interop/agents/connections/slack/docs/agents/connections/slack/README.md)
needs a workspace where you may install apps, and [Discord](../../../../../../interop/agents/connections/discord/docs/agents/connections/discord/README.md)
needs a server where you may add bots. Both suit an agent you share with a
team. [Signal](../../../../../../interop/agents/connections/signal/docs/agents/connections/signal/README.md) needs a
second phone number, and only you can use the agent there.

### Connect Again, or Another Agent

Your agent keeps answering elsewhere while you connect a new app, then
restarts with it. Linking Signal, or an app it's already on, stops the
agent until you're done, and `lnk` asks first. Each agent needs its own bot
or app, so pass `--agent` to connect a second one.

```sh
lnk agent connect telegram --agent work
```

## Keep Your Agent Reachable

Your agent runs on your computer, so it answers only while the computer is
on and online. Telegram and Signal hold what you send meanwhile, and your
agent answers once it's back. Slack and Discord don't, so send those
messages again. To reach your agent at any hour, [move it to the cloud](../../../../agent/docs/agents/move/README.md).
[In a Chat](in-a-chat.md) covers files, restarts,
and what you see while your agent works.

## Share Your Agent With Other People

Your agent answers only you until you share it with a group or channel.
Everyone there can then have your agent do anything it can do, and you pay
for the answers. [Share a Conversation](../../../../agent/docs/agents/connections/connect/share/README.md)
says what to think about first.

```sh
lnk agent share add telegram
lnk agent share list
```

## Let a Service Message Your Agent

GitHub, a script, or anything that signs its posts can message your agent
through a [webhook](../../../../agent/docs/agents/connections/connect/webhook/README.md). Your agent
treats each one as a message from a stranger. The [webhook module](../../../webhook/docs/agents/connections/webhook/README.md)
checks each post first.

## Contribute Here

A module for another messaging app lets people reach their agents where they already talk. The [interface](../../../contract/docs/agents/connections/more/protocol/README.md)
lists the commands every connection answers, [Connection Policy](../../../contract/policy/docs/agents/connections/more/protocol/policy.md)
the settings they share, and [Owner Questions](../../../contract/docs/agents/connections/more/protocol/owner-questions.md)
how your agent asks for approval in a chat.

## Understand Who Can Reach Your Agent

[Security](../../../../agent/docs/agents/connections/connect/security.md) says
how your agent knows you, and what people and services you let in can do.
[Decisions](../../../../agent/docs/agents/connections/connect/decisions.md)
says why connections work this way.

<!-- docs-tree:start -->

## Docs

- [In a Chat](in-a-chat.md): Your agent shows its work, trades files with you, and survives a restart

<!-- docs-tree:end -->
