# Signal

> Signal Brings Your Agent to Your Phone

**Text your agent on Signal through a number of its own, linked from a phone.** Your agent answers you and no one else, so to share an agent with other people, use Telegram, Slack, or Discord.

<!-- quickstart -->

## Connect Your Agent

You need a second phone number, such as a prepaid SIM, with Signal set up on a
second phone. Your own number won't do, because your agent ignores messages
from the number it runs on. On a Mac, Signal works only if you let the agent
past Link's network filter, so read [what that takes](troubleshooting.md#a-macs-signal-cli-cant-reach-signal)
before you buy a number.

```sh
lnk agent start
lnk agent connect signal
```

### Link the Agent's Number

`lnk` asks for the agent's number and then yours, each with its country
code, such as `+1 555 123 4567`. It then shows a QR code. On the agent's
phone, open Signal's Settings, then Linked Devices, then Link New Device,
and scan the code. The first time, `lnk` also installs `signal-cli`, the
program it talks to Signal with.

### Send the First Message

From your own phone, send the agent's number a message, and your agent
answers. If the code won't link or nothing comes back, [Troubleshooting](troubleshooting.md)
has the fixes.

## Chat With Your Agent

You can close the terminal now, but [leave your computer on](../../../../../../../../modules/agents/connections/docs/agents/connections/README.md#keep-your-agent-reachable).
Signal shows your agent typing, then sends the whole answer at once. A long
answer arrives as several messages.

### Send Photos and Files

Your agent gets whatever you attach along with your message. It saves the
file and can [read most images, PDFs, and text](../../../../../../../../modules/agents/connections/docs/agents/connections/in-a-chat.md#photos-and-documents).

## What Works on Signal

Your agent can use most of what you'd send a person on Signal, but not all.

| What You Do | What Happens |
|---|---|
| Send a photo or a document | Works |
| Send a video | Saved, but most models can't watch one |
| Send a voice note | Off until you [turn them on](../../../../../../../../modules/agents/connections/docs/agents/connections/in-a-chat.md#voice-notes) |
| Send a sticker, a contact, or a poll | Not read |
| Forward a message | Read as your own words |
| Reply to a message | Your agent sees your reply, not the original |
| Edit a message, or react to one | Not seen, so send a new message |
| Ask for a file | Attached to a message |
| Approve something it asks | Type the code it shows, since there are no buttons |
| Mention your agent in a group | Answers you, and nobody else |
| Call your agent, or post a story | Doesn't work |

### Type a Command on Signal

Type `/new` for a fresh conversation, or `/stop` to stop an answer.
[Commands](../../../../../../../../modules/agents/harnesses/link/docs/agents/harnesses/link/commands/README.md) lists the rest.

## Before You Give Up Your Number

Your agent knows you by your phone number alone. Whoever gets that number
after you could talk to your agent as you, and approve what it asks. Before
you give the number up, disconnect Signal, or connect it again with your
new number.

## Connect From a Script

Set `LNK_SIGNAL_NUMBER` to the agent's number and `LNK_SIGNAL_OWNER` to
yours, such as `+15557654321` and `+15551234567`, and
[`lnk agent connect signal`](../../../../../../../../modules/agents/connections/docs/agents/connections/README.md#connect-an-app) asks for neither. You still scan the QR code.

## Disconnect

Disconnecting makes your agent forget the Signal connection. To finish,
unlink it on the agent's phone, under Settings, then Linked Devices.

```sh
lnk agent disconnect signal
```

## Understand How Signal Works Here

[Decisions](decisions.md) says why Link uses `signal-cli`, and
[Native Program](more/native-program.md) says how it's installed and kept in
its sandbox. It also says which files Signal
leaves on your disk. The
[command reference](../../../../../../../../modules/agents/agent/docs/more/reference/modules/agents/agent.md#lnk-agent-connect) lists every flag of `connect`.

<!-- docs-tree:start -->

## Docs

### Pages

- [Native Program](more/native-program.md): The Signal adapter installs and links `signal-cli` for the harness and its bridge

### More

- [Decisions](decisions.md): How the Signal module connects an agent, through `signal-cli`
- [Troubleshooting](troubleshooting.md): What to do when your agent's Signal number doesn't link or doesn't answer

<!-- docs-tree:end -->
