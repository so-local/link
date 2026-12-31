# In a Chat

**Your agent shows its work, trades files with you, and survives a restart.** Connect one from [Connections](README.md) first.

## Tool Calls While Your Agent Works

While your agent works, Telegram, Slack and Discord show each tool it
calls on a line above the answer being written, with what the call works
on. A line names the tool and then its subject, such as the file read,
the command run, the page fetched, or the query searched.

```text
› file read: notes/plan.md
› run command: cargo test --package web
› web fetch: https://example.com/changelog
› web search

Here's what changed since Friday…
```

### Keep or Hide Those Lines

Your agent normally shows its latest eight lines, then replaces them with
the finished answer. This command restarts your agent and keeps every line
above its answers from then on. Use `off` to show none, or `replace` to go
back. In a chat, [`/chat:verbose`](../../../../harnesses/link/docs/agents/harnesses/link/commands/chats.md#show-its-tool-calls) turns them off and on for that
conversation.

```sh
lnk agent restart --connections.activity keep
```

### Choose for One App

Open your agent's specification, `~/Link/Safe/Agents/link-up/agent.toml` for
your first agent, Link Up. A setting under `[connections]` covers every app, and one under
`[connection.telegram]` covers Telegram alone. Restart your agent after
you change it.

```toml
schema = 1
[connections]
activity = "replace"

[connection.telegram]
activity = "keep"
```

Two more opinions set how a line looks. `activity_mark` leads it, `"›"`
by default, and an empty mark leads with nothing. `activity_separator`
stands between the call and its detail, `": "` by default. A call with
no detail shows no separator, as `› web search` above.

```toml
schema = 1
[connection.slack]
activity_mark = "🔧"
activity_separator = " → "
```

Each of Link's tools names the arguments that say what its call works
on, so a line shows them as the agent gave them. A command shows as
typed, its program and then its arguments. An argument a tool declares
sensitive is never shown, and a harness that sends no detail shows the
tool's name alone.

## Reactions While Your Agent Works

Slack and Discord can mark the message being answered with a reaction,
`working`, and a message that joined a running answer with another,
`steered`. Each names its emoji as Slack does, such as `"eyes"`, and an
empty name turns it off. Slack and Discord both mark with 👀 by default.

```toml
schema = 1
[connection.discord]
working = "hourglass"
steered = "wave"
```

## Photos and Documents

Attach a file to your message. It's saved in the `received` folder of the agent's
`work` folder, under the file's name after a few random characters, and the
message tells the agent where it is and how large. This works with every
harness. Only someone who may talk to the agent can send one.

### What the Model Also Sees

Most harnesses also hand the model your pictures and text files, and only Link
Harness hands it PDFs. [Send Pictures and Files](../../../../../../interop/agents/harnesses/docs/agents/harnesses/adapters/compare.md#send-pictures-and-files)
shows what each one takes. A message carries up to 8: PNG, JPEG, GIF or WebP
images, PDFs and UTF-8 text. A PDF or image goes up to
10 MiB, and a message's text files up to 200 KB
together. Past that, the agent works from the saved file.

### Voice Notes

Voice notes are off at first, and your agent says when it leaves one out.
This turns them on for an agent on Link Harness with an OpenAI model. With
another provider's model, [choose what hears them](../../../../harnesses/link/docs/agents/harnesses/link/media/README.md#choose-the-transcription-model)
too.

```sh
lnk agent restart --connections.voice true
```

### How Large a File May Be

`[connections] file_max` sets the largest file saved, 2 GB unless you change
it. A larger one is left out, and you're told. Your chat app may allow less.
With `documents = false` or `images = false`, those files aren't saved.

#### When the Disk Is Short

No file is saved that would leave the machine less than 1 GB of disk free,
and the chat is told. A download is given up once nothing arrives for a
minute, however long it has taken.

## Files Your Agent Sends

Ask your agent for a chart, a report or any other file, and it can send it to
you with `agent__send`. It sends only a file in its files folder, no larger
than `file_max`, and only to you. A name starting with a dot, or a link, is
refused.

### In Each App

Telegram takes up to 50 MB from a bot, and Discord about 10 MB on most
servers. Slack and Signal take larger files. In your terminal and in Link's
own chat, the message gives the file's path instead.

## Messages Sent While Your Computer Is Off

Telegram holds messages for up to a day and Signal holds them too, so your
agent answers once your computer is back. Slack tries again only a few
times and Discord not at all, so a message sent there while your computer
is off or asleep is usually lost. Send it again, or [move your agent to
the cloud](../../../../agent/docs/agents/move/README.md) so it's always on.

## Messages When Your Agent Stops

When your agent stops with messages waiting, each person who sent one is
told so in their chat, and your agent answers them once it's back. The
same holds after a crash or a power cut, which nobody is told of. A
message your agent had begun isn't started over, since some of it may be
done: its answer follows, or you're told to ask about it. An answer your
agent couldn't send, as while your network is down, is sent once it can be.

### What Isn't Kept

Pausing or deleting your agent keeps nothing, nor does connecting an app
again while it runs, and whoever waited is told to send it again. A move
leaves what waits behind, so let your agent answer first. A message that
waited for more than a day reaches your agent with the time it came.

### Messages That Wait

Waiting messages stay in a file on your machine that only you can read, and never
reach a sandbox. Each connection's
[page on waiting](../../../contract/docs/agents/connections/more/protocol/waiting.md#what-a-crash-can-still-lose)
says what a crash can still lose.
