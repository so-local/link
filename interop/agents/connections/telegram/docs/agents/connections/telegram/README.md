# Telegram

> Telegrams Your Agent Answers in Seconds

**Text your agent on Telegram, from your phone or your computer.**
Your agent gets a Telegram bot of its own, and the bot answers only you
until you share it.

<!-- quickstart -->

## Connect Your Agent

You need a Telegram account and an agent. The second command walks you
through making a bot, then pairs the bot with you.

```sh
lnk agent start
lnk agent connect telegram
```

### Make a Bot

`lnk` opens BotFather, Telegram's own bot for making bots. Send BotFather
`/newbot`, then choose a name and a username, which has to end in `bot`.
BotFather replies with a token that looks like `123456:ABC-...`. Paste
the token into your terminal, which hides what you paste.

### Pair the Bot With You

`lnk` then prints a link to your new bot. Open the link in Telegram and
press Start within ten minutes, so the bot knows you're its owner. You can
send the bot the printed code instead. Once the terminal says that only
you can talk to the bot, send it a message, and your agent answers.

### When Connecting Fails

If the code expires, run [`lnk agent connect telegram`](../../../../../../../../modules/agents/connections/docs/agents/connections/README.md#connect-an-app) again for a new one.
If `lnk` says another program reads the bot's messages, stop that program,
or make another bot with `/newbot`. Two agents can't share one bot,
because [Telegram gives a bot's messages to one program at a time](decisions.md).

## Chat With Your Agent

You can close the terminal now, but [leave your computer on](../../../../../../../../modules/agents/connections/docs/agents/connections/README.md#keep-your-agent-reachable).
Telegram shows your agent typing, and a line for each tool it uses, such as
`› file read: notes/plan.md`. The finished answer replaces those lines,
unless you [keep them](../../../../../../../../modules/agents/connections/docs/agents/connections/in-a-chat.md#tool-calls-while-your-agent-works).
A message on Telegram holds 4,096 characters, so a longer answer arrives
as several.

### Send Photos and Files

Attach a photo or a document, and your agent gets it with your message.
Telegram lets a bot receive files up to 20 MB and send files up to 50 MB.
[Photos and Documents](../../../../../../../../modules/agents/connections/docs/agents/connections/in-a-chat.md#photos-and-documents)
says where your agent saves a file and which kinds its model can read.

## What Works on Telegram

Your agent can use most of what you'd send a person on Telegram, but not all.

| What You Do | What Happens |
|---|---|
| Send a photo or a document | Works, up to 20 MB |
| Send a voice note | Off until you [turn them on](../../../../../../../../modules/agents/connections/docs/agents/connections/in-a-chat.md#voice-notes) |
| Send a video, sticker, location, contact, or poll | Not read, so send a video as a file |
| Forward a message | Read as someone else's words |
| Reply to a message | Your agent sees your reply, not the original |
| Edit a message, or react to one | Not seen, so send a new message |
| Ask for a file | Sent as a document, up to 50 MB |
| Approve something it asks | Type the code it shows, since there are no buttons |
| Write in a group topic | Each topic is its own conversation |
| Call your agent, or add it to a broadcast channel | Doesn't work |

### Type a Command on Telegram

Type `/new` for a fresh conversation, or `/stop` to stop an answer. Mention
the bot first in a group. Telegram's own menu stays empty, so
[Commands](../../../../../../../../modules/agents/harnesses/link/docs/agents/harnesses/link/commands/README.md) lists the rest.

## Use Your Agent in a Group

Add the bot to a Telegram group, then mention the bot by its username or
reply to one of its messages. The bot answers you there and ignores
everyone else until you share the group. Your agent keeps each group
apart from your direct chat, and in a group with topics it keeps each
topic apart too.

### Share a Group

Everyone in a shared group can ask your agent for anything it can do.
That includes reading what it remembers about you and every file it can
reach, which is its own folder and any other you gave it. You pay for the
answers, with no limit. [Share a Conversation](../../../../../../../../modules/agents/agent/docs/agents/connections/connect/share/README.md)
says more about what people get.

#### Post the Code

Add the bot to the group first. This command then stops your agent and
prints a code. Within ten minutes, post it in the group with a mention of
the bot, such as `@mybot 4K7P2QXM`, and your agent starts again. An
agent on Hermes or OpenClaw can't be shared.

```sh
lnk agent share add telegram
```

#### Share a Second Agent Instead

To keep yours private, share a second agent. It has its own files,
memory, and bot, so the group never reaches yours. `create` starts the
agent, and `connect` walks you through its bot. From then on, add
`--agent work` to each command on this page that's meant for it.

```sh
lnk agent create work
lnk agent connect telegram --agent work
```

### Stop Sharing a Group

List the chats your agent is shared with, then remove one by its name,
such as `research`.

```sh
lnk agent share list
lnk agent share remove research --connection telegram
```

### Every Message, With No Mention

Your agent can answer everything you write in a group. In a group with
topics, that gives you a separate chat in each. First
make the bot an admin of the group, because Telegram otherwise shows a bot
only mentions and replies. Then restart your agent with this setting,
which covers every group the bot is in. Other people in a shared group
still have to mention the bot. To go back, restart with `mention` in place
of `all`.

```sh
lnk agent restart --connections.groups all
```

### When the Bot Stays Quiet in a Group

Send the bot a direct message first. If it doesn't answer there either,
[`lnk agent show`](../../../../../../../../modules/agents/agent/docs/agents/models/agent/README.md#set-its-model-and-how-hard-it-thinks) says whether your agent is running. If it does, one of
these is usually why the group is quiet:

- The message didn't mention the bot or reply to it.
- You turned on every message, but the bot isn't an admin of the group.
- Someone else wrote it, and the group isn't shared.
- Your agent's `groups` setting is `never`, which keeps it out of groups.

#### Look at the Log

[`lnk agent spec show`](../../../../../../../../modules/agents/agent/docs/config/specs/agent.md#use-it) prints your agent's settings, `groups` among them.
[The agent's log](../../../../../../../../modules/agents/agent/docs/agents/start/log/README.md#read-the-log)
says when the bot isn't an admin and needs to be, and when it ignored a
group because of `never`.

```sh
lnk agent show
lnk agent spec show
lnk agent log
```

## Connect an Agent on a Box

An agent you [move to a box](../../../../../../../../modules/agents/agent/docs/agents/move/README.md)
takes its Telegram connection along. To connect one that already lives on
a box, [open a shell there](../../../../../../../../modules/compute/box/docs/services/boxes/ssh.md#open-a-shell-on-a-box)
and connect it the same way.

```sh
lnk box ssh gcp-1
lnk agent connect telegram
```

## Connect From a Script

Set `LNK_TELEGRAM_TOKEN` to the bot's token, and `lnk agent connect telegram`
doesn't ask for one. You still open the link and press Start yourself,
since that proves the bot is yours.

## Disconnect

If you shared any groups, stop sharing them first, which also ends anything
other people scheduled there. Disconnecting then makes your agent forget
the bot's token. The bot still exists on Telegram, and in any group you
added it to, so send BotFather `/deletebot` if you're done with it. If you made a second agent, [`lnk agent delete work`](../../../../../../../../modules/agents/agent/docs/agents/start/create.md#delete-an-agent) removes
it.

```sh
lnk agent disconnect telegram
```

## Understand How Telegram Works Here

[Decisions](decisions.md) says why each agent has its own bot, and
[Security](security.md) says who can reach your agent and how that's
checked. If you host agents that run only while they answer, the
[Delivery Protocol](more/delivery.md) says how Telegram's messages reach
them. The
[command reference](../../../../../../../../modules/agents/agent/docs/more/reference/modules/agents/agent.md#lnk-agent-connect) lists every flag of `connect`.

<!-- docs-tree:start -->

## Docs

### Pages

- [Delivery Protocol](more/delivery.md): The Telegram adapter’s delivery commands connect a shared hosting process to its native service

### More

- [Decisions](decisions.md): Why the Telegram module gives each agent a bot of its own
- [Security](security.md): How a push from Telegram is checked on a machine that packs agents, beyond what every webhook's secret gets, which Link's Credentials page covers

<!-- docs-tree:end -->
