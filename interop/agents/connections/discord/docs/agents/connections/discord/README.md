# Discord

> Discord’s Quietest Member Does the Most

**Text your agent on Discord through a bot in a server of yours.** The bot answers only you until you share it with a channel.

<!-- quickstart -->

## Connect Your Agent

You need an agent, and a Discord server where you may add bots. The second
command walks you through making the bot, then pairs it with you.

```sh
lnk agent start
lnk agent connect discord
```

### Make a Bot

`lnk` opens Discord's [developer portal](https://discord.com/developers/applications).
Press New Application and name it. On its Bot page, turn on Message Content
Intent under Privileged Gateway Intents and save, because the bot won't
connect without it. Then press Reset Token and paste the token into your
terminal, which hides what you paste.

### Pair the Bot With You

`lnk` opens a Discord page that adds the bot to a server of yours, because
Discord only lets you message a bot you share a server with. Choose the server,
then press Authorize. In that server's member list, click the bot, and message
it the code from your terminal within ten minutes. Once the terminal says that only you can talk
to the bot, send it a message, and your agent answers. If the code expires,
run [`lnk agent connect discord`](../../../../../../../../modules/agents/connections/docs/agents/connections/README.md#connect-an-app) again. [Troubleshooting](troubleshooting.md)
covers a bot that won't connect.

## Chat With Your Agent

You can close the terminal now, but [leave your computer on](../../../../../../../../modules/agents/connections/docs/agents/connections/README.md#keep-your-agent-reachable).
Discord marks your message with 👀 and shows a line for each tool your
agent uses. The finished answer replaces those lines, unless you [keep them](../../../../../../../../modules/agents/connections/docs/agents/connections/in-a-chat.md#tool-calls-while-your-agent-works),
and you can [pick another reaction or none](../../../../../../../../modules/agents/connections/docs/agents/connections/in-a-chat.md#reactions-while-your-agent-works).
An answer over 2,000 characters arrives as several messages.

### Send Photos and Files

Attach a file, and your agent gets it with your message. [Photos and Documents](../../../../../../../../modules/agents/connections/docs/agents/connections/in-a-chat.md#photos-and-documents)
says where your agent saves a file and which kinds its model can read.

## What Works on Discord

Your agent can use most of what you'd send a person on Discord, but not all.

| What You Do | What Happens |
|---|---|
| Attach a photo or a document | Works |
| Send a video | Saved, but most models can't watch one |
| Send a voice message | Off until you [turn them on](../../../../../../../../modules/agents/connections/docs/agents/connections/in-a-chat.md#voice-notes) |
| Send a sticker or a poll | Not read |
| Forward a message | Not read, so paste the text |
| Reply to a message | Your agent sees your reply, not the original |
| Edit a message, or react to one | Not seen, so send a new message |
| Ask for a file | Attached, up to the size Discord allows |
| Approve something it asks | Type the code it shows, since there are no buttons |
| Write in a channel without a mention | Not read, nor is a role mention |
| Write in a thread | Its own conversation, for you alone |
| Talk in a voice channel | Doesn't work |

### Type a Command on Discord

Mention the bot before a command in a server, as in `@work /new`. Discord's
own menu doesn't list them, so [Commands](../../../../../../../../modules/agents/harnesses/link/docs/agents/harnesses/link/commands/README.md) does.

## Use Your Agent in a Channel

Mention the bot in a channel it can see. Friends have to join your server
to talk to it. The bot answers you there and
ignores everyone else until you share the channel.

### Share a Channel

Everyone in a shared channel can ask your agent for anything it can do.
That includes reading what it remembers about you and every file it can
reach, which is its own folder and any other you gave it. You pay for the
answers, with no limit. Only
that channel is shared, not its threads or the rest of the server. [Share a Conversation](../../../../../../../../modules/agents/agent/docs/agents/connections/connect/share/README.md)
says more about what people get.

#### Post the Code

Add the bot to the channel first. This command then stops your agent and
prints a code. Within ten minutes, post it in the channel with a mention of
the bot, such as `@work 4K7P2QXM`, and your agent starts again. An
agent on Hermes or OpenClaw can't be shared.

```sh
lnk agent share add discord
```

#### Share a Second Agent Instead

To keep yours private, share a second agent. It has its own files,
memory, and bot, so the channel never reaches yours. `create` starts the
agent, and `connect` walks you through its bot. From then on, add
`--agent work` to each command on this page that's meant for it.

```sh
lnk agent create work
lnk agent connect discord --agent work
```

### Stop Sharing a Channel

List the chats your agent is shared with, then remove one by its name,
such as `team`.

```sh
lnk agent share list
lnk agent share remove team --connection discord
```

## Connect From a Script

Set `LNK_DISCORD_TOKEN` to the bot's token, and `lnk agent connect discord`
doesn't ask for one. You still send the bot its code yourself, since that
proves the bot is yours.

## Disconnect

If you shared any channels, stop sharing them first, which also ends
anything other people scheduled there. Disconnecting then makes your agent
forget the bot's token. The bot still exists on Discord, so delete it at the
[developer portal](https://discord.com/developers/applications) if you're
done with it. If you made a second agent, [`lnk agent delete work`](../../../../../../../../modules/agents/agent/docs/agents/start/create.md#delete-an-agent) removes
it.

```sh
lnk agent disconnect discord
```

## Understand How Discord Works Here

[Decisions](decisions.md) says why each agent has its own bot. If you host
agents that run only while they answer, the [Delivery Protocol](more/delivery.md)
says how Discord's messages reach them. The
[command reference](../../../../../../../../modules/agents/agent/docs/more/reference/modules/agents/agent.md#lnk-agent-connect) lists every flag of `connect`.

<!-- docs-tree:start -->

## Docs

### Pages

- [Delivery Protocol](more/delivery.md): The Discord adapter’s delivery commands connect a shared hosting process to its native service

### More

- [Decisions](decisions.md): Why the Discord module gives each agent a bot of its own, and how it sees a code arrive
- [Troubleshooting](troubleshooting.md): What to do when your agent's Discord bot doesn't connect or doesn't answer

<!-- docs-tree:end -->
