# Slack

> Slack’s Newest Coworker Never Logs Off

**Text your agent on Slack through an app in your workspace, with no public address.** The app answers only you until you share it with a channel.

<!-- quickstart -->

## Connect Your Agent

You need an agent, and a Slack workspace where you may install apps. The
second command walks you through making the app, then pairs it with you.

```sh
lnk agent start
lnk agent connect slack
```

### Make the App

`lnk` opens Slack's page for a new app, already filled in. Pick your
workspace, press Next, then Create. If the page asks for a manifest, paste
the one your terminal prints. If you made the app on an earlier try, open
it at [api.slack.com/apps](https://api.slack.com/apps) instead of making
another.

### Copy the Two Tokens

On Basic Information, under App-Level Tokens, press **Generate Token and
Scopes**. Add `connections:write` and generate a token, which starts with
`xapp-`. On Install App, press Install to Workspace, then Allow, and copy
the Bot User OAuth Token, which starts with `xoxb-`. Paste each when `lnk`
asks. Your terminal hides what you paste.

### Pair the App With You

`lnk` then prints a code and the app's name. Find that name under Apps in
Slack's sidebar and send the code in its Messages tab within ten minutes, so it knows you're its owner. Once the
terminal says that only you can talk to it, send it a message, and your
agent answers. If the code expires, run [`lnk agent connect slack`](../../../../../../../../modules/agents/connections/docs/agents/connections/README.md#connect-an-app) again.
If the app never
answers your code, or Slack refuses a token, see [Troubleshooting](troubleshooting.md).

## Chat With Your Agent

You can close the terminal now, but [leave your computer on](../../../../../../../../modules/agents/connections/docs/agents/connections/README.md#keep-your-agent-reachable).
Slack marks your message with 👀 and shows a line for each tool your agent
uses. The finished answer replaces those lines, unless you [keep them](../../../../../../../../modules/agents/connections/docs/agents/connections/in-a-chat.md#tool-calls-while-your-agent-works),
and you can [pick another reaction or none](../../../../../../../../modules/agents/connections/docs/agents/connections/in-a-chat.md#reactions-while-your-agent-works).
An answer over 4,000 characters arrives as several messages.

### Send Photos and Files

Attach a file, and your agent gets it with your message. If it says it
can't, your app was made without the `files:read` or `files:write` scope.
Add both at [api.slack.com/apps](https://api.slack.com/apps) under OAuth &
Permissions, then reinstall the app. [Photos and Documents](../../../../../../../../modules/agents/connections/docs/agents/connections/in-a-chat.md#photos-and-documents)
says where your agent saves a file and which kinds its model can read.

## What Works on Slack

Your agent can use most of what you'd send a person on Slack, but not all.

| What You Do | What Happens |
|---|---|
| Attach a photo or a document | Works |
| Send a video | Saved, but most models can't watch one |
| Send a voice clip | Off until you [turn them on](../../../../../../../../modules/agents/connections/docs/agents/connections/in-a-chat.md#voice-notes) |
| Share someone else's message | Not read, so paste the text |
| Edit a message, or react to one | Not seen, so send a new message |
| Ask for a file | Uploaded to the same chat or thread |
| Approve something it asks | Type the code it shows, since there are no buttons |
| Write in a channel without a mention | Not read, in threads too |
| Call your agent, or write from another workspace | Doesn't work |

### Type a Command on Slack

Slack keeps a message that starts with `/` for itself. In a channel, mention
the app first, as in `@work /new`. In a direct message, type a space before
the `/`. [Commands](../../../../../../../../modules/agents/harnesses/link/docs/agents/harnesses/link/commands/README.md) lists every command.

## Use Your Agent in a Channel

Type `/invite` with the app's name in a channel, then mention the app. It
answers you in a thread on your message and ignores everyone else until you
share the channel. Your agent remembers what was said in that thread when
you mention it there again. A mention in a new message starts fresh.

### Share a Channel

Everyone in a shared channel can ask your agent for anything it can do.
That includes reading what it remembers about you and every file it can
reach, which is its own folder and any other you gave it. You pay for the
answers, with no limit. People
from other companies in a Slack Connect channel are never answered. [Share a Conversation](../../../../../../../../modules/agents/agent/docs/agents/connections/connect/share/README.md)
says more about what people get.

#### Post the Code

Add the app to the channel first. This command then stops your agent and
prints a code. Within ten minutes, post it in the channel with a mention of
the app, such as `@work 4K7P2QXM`, and your agent starts again. An
agent on Hermes or OpenClaw can't be shared.

```sh
lnk agent share add slack
```

#### Share a Second Agent Instead

To keep yours private, share a second agent. It has its own files,
memory, and app, so the channel never reaches yours. `create` starts the
agent, and `connect` walks you through its app. From then on, add
`--agent work` to each command on this page that's meant for it.

```sh
lnk agent create work
lnk agent connect slack --agent work
```

### Stop Sharing a Channel

List the chats your agent is shared with, then remove one by its name,
such as `general`.

```sh
lnk agent share list
lnk agent share remove general --connection slack
```

## Connect From a Script

Set `LNK_SLACK_APP_TOKEN` to the token that starts with `xapp-` and
`LNK_SLACK_BOT_TOKEN` to the one that starts with `xoxb-`, and
`lnk agent connect slack` asks for neither. You still send the app its code
yourself, since that proves the app is yours.

## Disconnect

If you shared any channels, stop sharing them first, which also ends
anything other people scheduled there. Disconnecting then makes your agent
forget the app's tokens. The app stays in your workspace, so delete it at
[api.slack.com/apps](https://api.slack.com/apps) if you're done with it. If you made a second agent, [`lnk agent delete work`](../../../../../../../../modules/agents/agent/docs/agents/start/create.md#delete-an-agent) removes
it.

```sh
lnk agent disconnect slack
```

## Understand How Slack Works Here

[Decisions](decisions.md) says why each agent has its own app, and
[Security](security.md) says who can reach your agent and how that's
checked. If you
host agents that run only while they answer, the [Delivery Protocol](more/delivery.md)
says how Slack's messages reach them. The
[command reference](../../../../../../../../modules/agents/agent/docs/more/reference/modules/agents/agent.md#lnk-agent-connect) lists every flag of `connect`.

<!-- docs-tree:start -->

## Docs

### Pages

- [Delivery Protocol](more/delivery.md): The Slack adapter’s delivery commands connect a shared hosting process to its native service

### More

- [Decisions](decisions.md): Why the Slack module gives each agent an app of its own, and how it hears messages
- [Security](security.md): How a push from Slack is checked on a machine that packs agents, beyond what every webhook's secret gets, which Link's Credentials page covers
- [Troubleshooting](troubleshooting.md): What to do when your agent's Slack app doesn't connect, or its messages don't arrive

<!-- docs-tree:end -->
