# How Chats Work

**A chat keeps going through restarts, long steps and answers nobody waited for.** This page covers what a terminal chat shows and how messages travel.

## Chat on Local Link's Own Connection

`lnk agent chat` talks to your agent on Local Link's own connection, `link`,
with no account or bot. Only you, as the agent's user on its machine, reach
your agent there. In a terminal, each answer shows formatted, a block at a
time: headings and strong text in bold, lists, quotes, code, and tables lined
up. While a block is written, its last line shows faint below the rest.
Piped to another program, the answer is the agent's Markdown as written.

### Stop an Answer

Ctrl-C stops the answer and what your agent is doing for it, as `/stop` does,
and Ctrl-D or `/quit` leaves. Where the harness can't be stopped, the chat says
that the work goes on. A second Ctrl-C stops waiting at once. At a question on
the side or a chat command, Ctrl-C only stops waiting.

### Wait on a Long Step

When nothing new shows for 20 seconds, as while a tool installs, the chat says
that your agent still works, and its last step. It says so again each minute.

### Restart Your Agent Meanwhile

An open chat goes on after `lnk agent restart`. A message the restart cut off
is never sent again by itself, since your agent may have acted on it already.
The chat says so, and shows the answer once your agent finishes it.
`lnk agent chat send` names the chat to read before you ask again.

### Edit the Line

At the prompt, the arrow keys move along the line and recall earlier
messages, and Ctrl-C at an empty prompt leaves too. What you typed is kept
for the next chat with the same agent, in `chat.history` in its logs
folder (`~/.lnk/data/agents/<agent>/logs/`), which no sandbox is given.

### Tool Calls

Each tool call shows above the answer as the agent makes it, faint, as its
specification's `[connections] activity` says, and Link's base
specification shows them. `[connection.link] activity` sets it for this
terminal alone, and `/verbose on` or `off` changes one conversation. Where
the specification says `replace`, only a terminal shows them, because
the finished answer replaces them there. A script's `lnk agent chat send`
and a pipe get the answer alone, and `keep` writes the lines to both.

```text
> what is the git status?
› run: git status
The working tree is clean.
```

### When the Model Doesn't Answer

The chat says why the model didn't answer, with what to do, and the
agent's log keeps what the model's provider or runtime said
(`lnk agent log show`):

| The provider answered | The chat says |
|---|---|
| 429 | over your rate limit: raise it with the provider |
| 503, or Anthropic's 529 | busy, or you've used a lot in a short time |
| any other 5xx | failing: its status page says when it's back |
| 402, or a spent account | which limit is used up, or it can't pay |
| a limit too small for the request | send a shorter message |
| no such model | pick another model |

#### Fall Back to Another Model

A fallback model (`--model.fallback_model`) answers instead when the
model is over its rate limit, busy, failing or out of credit. The chat
says when to try again only when the provider says so, up to 32 days
away.

## Messages

Each message has an ID of its own too, `message:<id>`, minted when it's
said. A message is named on its own, never by its place in its chat. A
chat's history is its messages in the order they were said: what you
said and what your agent answered, never its reasoning, a tool call or
a credential.

### Where Chats Are Listed

`lnk agent chat create --title "Reading list"` makes a chat without talking in
it, and answers it with `--json`. Link Harness, OpenClaw, Hermes, and
DeepSeek Harness list and create chats. Link Harness keeps a chat beside its
conversation in your agent's files, `agent/chats/chat-<id>/`. Your agent has
as many chats as you make, and starts with none. A message is named on its
own, never by its place in its chat, and a link to a chat keeps working
whatever happens to its title. `lnk agent chat start` is the long form of
`lnk agent chat`.

### Messages Given as Arguments

A message given with `-m` or `--message` is an argument, so other processes on
the computer can read it. With `-m`, the message shows after the first prompt
as though you typed it. Empty input to `lnk agent chat send` shows how to
give a message.

### Read an Answer Nobody Waited For

Some answers arrive when nobody waits. A reminder the agent set in a thread, a
background command's end, and an answer you stopped waiting for all count.
The answer comes at your next chat on that thread, under "While you were
away:" before the answer to your message. A chat also says as it opens when
one waits in another of your chats, with the command that opens that chat. If
a chat is open, it comes as it
is written. A script reads the two apart with `--json`, whose `held` holds the
first and `answer` the second, in the `answered` event that ends the
answer's stream.

### Join a Long Turn

A message that joins a running turn waits for that turn's answer, however long
the turn takes. Ctrl-C stops that turn. One that goes on all the same gives its
answer at your next chat on that thread.

## Questions During a Script

If the agent asks you something while `lnk agent chat send` waits, the
question shows on stderr with the command that answers it, and on your
connected chats. The answer the script reads stays the answer alone.

### Answer a Question of a Message Your Agent Sent

When another agent's tool sends the message, as [Link MCP](../../../../tools/mcp/docs/agents/tools/mcp/README.md)
does, the question shows where you talk with that other agent instead: in
the `lnk agent chat` you have open, or on your connected chats. It says
whose message it was, and comes with the command that answers it, for you to
type in another terminal. One that can't be shown waits for your next `lnk
agent chat`.

### Keep Your Answers Yours

An agent's tool can't answer a question, by that command or by its code in a
chat, and is told only that one waits. It never sees what's kept for you under
"While you were away:". The same holds for an agent on one of your boxes, whose
question shows here with a command that answers it from here. An agent on a
cloud account isn't covered: its host takes what your agent's tool sends as
your own message, and its questions show on its own chats alone.

## Chat in Discord and Slack Threads

Each Discord or Slack thread has its own conversation. Replies in a
thread share context, and another thread starts separately. Saved memory
notes belong to the agent and are available across these conversations.

## Chat with an Agent Elsewhere

An agent on a box answers from there. So does an agent on [a cloud account
that hosts agents](../move/README.md#move-your-agent-to-a-cloud-that-hosts-agents) through the account's adapter.

## Check Which Harnesses Answer

Terminal chat needs a harness that answers an endpoint, as Link Harness,
DeepSeek Harness, OpenClaw, and Hermes Agent do, the last two through Local
Link's bridge. Local Link refuses a harness that speaks only its own
connections, and says so. Talk to that harness on a connection instead.

## Send a Message to the Terminal

A message to `cli` shows in an open `lnk agent chat`, or waits for the
next one under "While you were away:", which shows only what you haven't
seen: a message the agent sent to `cli` in the turn a chat printed never
shows there again, and a schedule that sent you its message there doesn't also
print its answer. An
agent's replies to its teammates never show there, since they went to
those teammates. The agent
knows the message is waiting and can tell you so. Local Link refuses a message for a service that isn't
connected, and tells the agent which places it can reach.

### Answer From Another Conversation

An agent sending to `owner` without naming a connection answers in the
owner's current chat when the call comes from that chat. From a teammate's,
team's, or subagent's conversation, the message goes to `cli` and waits for
the owner's next terminal chat. An explicit connection still selects that
connected service.

### Send a Message as Your Agent

A script sends the same way, as the agent. `--to owner` sends to you,
and `--to teammate:<name>` sends to a teammate. `--connection` names where the
message goes, and your reply comes in a new chat. `--chat <id>` with
`--to owner` replies in that chat instead.

```sh
lnk agent chat send --message "The build finished" --to owner --connection slack
```

### Keep Conversations Separate

Each place keeps its own conversation. When you answer on Slack, the
Slack conversation doesn't yet know what you said in the terminal, so
say what you're answering. Every conversation shares the saved memory notes.

## Where Link Harness Keeps a Chat

Link Harness keeps each chat in its files, as a log you can `cat`, as a
smaller file, or in a database. The specification's `[storage] conversations` [says
which](../../../../harnesses/link/docs/agents/harnesses/link/conversations.md#keep-them-smaller-or-in-a-database), for a new chat.

### Show a Connection's Conversation

A connection's conversation keeps its own name, such as `telegram:123456789`,
and `lnk agent chat show` requires a chat to be named. Link Harness, OpenClaw,
Hermes, and DeepSeek Harness print conversations. A harness that can't run
one of these commands refuses and names `lnk agent harness set link`.

```sh
lnk agent chat show telegram:123456789
```

### Move Old Chats to Another Way

Only Link Harness moves conversations to another way of keeping them. `lnk
agent chat export --format <way>`, with the agent stopped, rewrites the old
ones in that way. Set the specification's `[storage] conversations` to the
same way, so new ones start that way too.

```sh
lnk agent chat export --format sqlite
```

## Controls and Harnesses

Owner controls name a chat with `--chat`, by its ID or title, and Local Link
forwards them to the harness. The harness's advertised commands determine
which controls it supports.
[Link Harness Commands](../../../../harnesses/link/docs/agents/harnesses/link/commands/README.md) explains what Link
Harness supports. These controls keep the harness's distinction between saved
history and the context sent to the model.

### Stop Another Harness

With Claude Code, Codex, DeepSeek, Hermes, or OpenClaw, `/stop` answers "Asked it to stop", then "Its turn has ended. Anything it left running in the background goes on until `lnk agent stop --agent <agent>`".
