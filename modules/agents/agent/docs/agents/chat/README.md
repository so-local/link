# Talk to Your Agent

> Chat Here, Keep the Conversation

**Talk to your running agent in a terminal, send a message from a script, or text your agent from your phone.** If your agent is stopped, start it first with `lnk agent start`.

```sh
lnk agent chat
```

## Talk in Your Terminal

`lnk agent chat` opens a new chat in your terminal, with no account or bot.
Ctrl-C stops the answer being written, and Ctrl-D or `/quit` leaves. Your
model's provider bills each answer, unless the model runs on your computer.
`-m` sends a first message and keeps the chat open. With several agents, add
`--agent <name>`.

```sh
lnk agent chat
lnk agent chat -m "What can you do?"
lnk agent chat --title "Trip planning"
```

## Send One Message from a Script

`lnk agent chat send` sends one message, prints the answer and exits. Give
the message after the command, with `--message`, or piped in. Each send makes
a new chat unless `--chat` names one, and `--json` gives the chat's ID in
`chat`. It exits nonzero for empty input, a stopped or failing agent, or no
answer.

```sh
lnk agent chat send "Plan this week"
lnk agent chat send --json --chat "Trip planning" "Add a day in Rome"
```

## Chats and Messages

Each chat is one conversation, with an ID, `chat:<id>`, that never changes,
and a title if you give it one. The list shows the latest first, by title or
opening words. `--chat` continues a chat by its ID or title. A title two chats
share is refused, so use the ID. `create` makes a chat ahead of time, for a
script to send to.

```sh
lnk agent chat create --title "Trip planning"
lnk agent chat list
lnk agent chat --chat "Trip planning"
lnk agent chat set name "Rome trip" --chat "Trip planning"
```

## Manage History

`show` prints a chat, and `export` writes a readable copy. Sending `/new` in
a chat starts a fresh conversation there, keeping the earlier history but no
longer sending it to the model. `compact` summarizes older turns. To delete a
chat on Link Harness, open the chat and send `/work delete conversation`,
which erases the conversation and ends its schedules.

```sh
lnk agent chat show "Trip planning"
lnk agent chat export --chat "Trip planning"
lnk agent chat compact --chat "Trip planning"
```

## Control a Running Turn

On Link Harness, a message you send while the agent answers joins that answer.
`--queue` gives the message a turn of its own instead, and `--aside` asks a side
question that stays out of the history. `--steer` joins the answer even if you
changed that default.
`stop` ends the answer from another terminal, and ends the chat's goal. A
control the harness doesn't offer doesn't work.

```sh
lnk agent chat send --chat "Trip planning" --queue --message "Then book it"
lnk agent chat send --chat "Trip planning" --steer --message "Skip Milan"
lnk agent chat send --chat "Trip planning" --aside --message "What's left?"
lnk agent chat stop --chat "Trip planning"
```

## Commands Inside a Chat

Type a slash command as a message, on this terminal or any connected app. The
harness decides which exist. On Link Harness, `/help` lists those turned on,
and [Commands](../../../../harnesses/link/docs/agents/harnesses/link/commands/README.md) explains each.
The ones you'll use most are `/new` for a fresh conversation, `/stop` to end an
answer, `/status` for the model and tokens used, and `/quit` to leave.

## Goals and Visibility

A goal keeps your agent taking turns until the condition holds, and each turn
costs like any other. `show --status` shows the chat's model and context, and
`set verbose off` hides tool calls.

```sh
lnk agent chat set goal "the tests pass" --chat "Trip planning"
lnk agent chat get goal --chat "Trip planning"
lnk agent chat set goal --clear --chat "Trip planning"
lnk agent chat show "Trip planning" --status
lnk agent chat set verbose off --chat "Trip planning"
```

## Fork a Conversation

A fork is a new chat that copies an old one up to a message you choose, so you
can take it another way. The old chat stays as it was. `show` gives each
message's ID. [Link Harness Conversations](../../../../harnesses/link/docs/agents/harnesses/link/conversations.md)
explains what a fork copies.

```sh
lnk agent chat show "Trip planning"
lnk agent chat fork <chat> --before <message>
```

## Text Your Agent From Your Phone

Connect a messaging app, and you can text your agent from anywhere.
[Connections](../../../../connections/docs/agents/connections/README.md) helps you pick one and set it up.

```sh
lnk agent connect telegram
lnk agent connect slack
lnk agent connect discord
lnk agent connect signal
```

## Talk Somewhere Else

Ask your agent to message you elsewhere, in your own words, such as "Send me
a message on Slack". Connect that service first. Each place keeps its own
conversation, so say what you're answering when you reply there.
[How Chats Work](how-it-works.md) covers what a terminal chat shows,
questions asked during a script, answers that arrive late, and where chats
are kept. [Security](security.md) says who can read them, and
[Decisions](decisions.md) says why chats work this way. The [command
reference](../../more/reference/modules/agents/agent.md#lnk-agent-chat-start) lists every chat command and flag.

<!-- docs-tree:start -->

## Docs

### Pages

- [How Chats Work](how-it-works.md): A chat keeps going through restarts, long steps and answers nobody waited for

### More

- [Decisions](decisions.md): Why conversation routing, turn handling and terminal chat work this way
- [Security](security.md): How messages from other agents retain their source and authority when delivered to your agent

<!-- docs-tree:end -->
