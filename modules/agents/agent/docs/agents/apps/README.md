# Use Your Editor

**Talk to your running agent from an editor or agent development environment, and watch each answer stream in.** Start your agent once, and an app that speaks the Agent Client Protocol (ACP) runs `lnk agent acp` as its agent.

```sh
lnk agent start
```

## Agent Client Protocol

**ACP is an open standard for connecting an app to an agent.** The app,
such as an editor, starts the agent as a program of its own and sends it
JSON-RPC messages on the program's input, one to a line. The agent
answers on its output, streaming each answer and each tool call as they
happen. Editors such as Zed and the JetBrains IDEs speak ACP, and so do
agent development environments, apps built to run and review coding
agents, such as T3 Code and Paseo. The
[ACP project](https://agentclientprotocol.com) keeps the standard.

## Give the App the Command

**Add a custom ACP agent in the app, with the command `lnk` and the
arguments `agent acp`.** You never type `lnk agent acp` yourself. The
app runs the command for each session and ends it when the session
closes. The command serves the agent `lnk agent chat` talks to. For another agent,
add the arguments `--agent work`, and give each agent an entry of its
own. An app that offers only a fixed list of agents has no place for the
command. Open your agent in the app once the entry is saved.

### Apps That Take a Custom Agent

**Each app's own guide says where its custom agents are kept.** These
apps take a custom ACP agent, and the list is a selection, never every
app that does:

- Zed, under External Agents in its agent settings, as
  [Zed's guide](https://zed.dev/docs/ai/external-agents) shows.
- The JetBrains IDEs, through Add Custom Agent in AI Chat, as
  [JetBrains' guide](https://www.jetbrains.com/help/ai-assistant/acp.html) shows.
- T3 Code, as a local ACP agent, as
  [T3 Code's guide](https://github.com/pingdotgg/t3code/blob/main/docs/user/providers-acp.md) shows.
- Paseo, as a custom ACP provider, as
  [Paseo's guide](https://paseo.sh/docs/providers) shows.

### When the App Can't Find `lnk`

**Give the app the full path, `~/.lnk/exec/bin/lnk`, with the same
arguments.** An app opened from a dock or a launcher often starts
without your shell's `PATH`, so a bare `lnk` isn't found there. The full
path is where Local Link installs `lnk` for you, whatever starts the
app.

## Use an Agent on a Box

**An app on your computer reaches an agent on a box with the same
entry.** `lnk agent acp --agent main` for an agent you
[moved to a box](../move/README.md#move-your-agent-to-the-cloud) runs on
that box through [`lnk box run`](../../../../../compute/box/docs/services/boxes/ssh.md#run-lnk-on-a-box), with the app's messages passed through
both ways. Nothing is installed on the box for the app, and the app sees
the agent's conversations there.

## T3 Code on a Box

**T3 Code's server can run on the box beside your agent, so your phone
drives the agent wherever you are.** T3 Code's desktop, web and phone
apps are clients of its server, and the server starts the agents. With
the server on your agent's box, the server runs `lnk agent acp` there,
and your computer can be off.

### Run T3 Code Beside Your Agent

**Install T3 Code's server on the box as the user that runs your agent,
in a shell that [`lnk box ssh <box>`](../../../../../compute/box/docs/services/boxes/ssh.md#open-a-shell-on-a-box) opens.** A server running as any
other user is refused, as Who Can Reach Your Agent says. Add a local
ACP agent in T3 Code with the command `lnk` and the arguments
`agent acp`, as
[T3 Code's guide](https://github.com/pingdotgg/t3code/blob/main/docs/user/providers-acp.md)
shows, then pair your phone with the server. Keep the server behind
Tailscale or T3 Code's own relay, never an open port.

## What the App Sees

**The app sees your agent's own conversations.** A new session in the
app is a new conversation, and the app's history lists every
conversation the agent has, the ones in your terminal and your messaging
apps too. Opening one replays it in the app. Each answer streams as it's
written, with each tool call beside it, and the app lists the agent's
commands, such as `/model`, for you to type.
[Talk to Your Agent](../chat/README.md#chats-and-messages) explains the
conversations themselves.

### Where You Write

**You write only in your own conversations, the ones the app and your
terminal started.** A message in a contact's chat, or in another
agent's conversation, is refused with an error the app shows, since the
people there are answered where they wrote. Reply to them from the
messaging app, and read their conversation in the app.

## What Stays Your Agent's

**Your agent works as it always does, in its own folders, with its own
model, tools, and sandbox.** The project folder an app opens doesn't
change where the agent works, and the agent doesn't use the app's tool
servers or the app's own file and terminal features. The agent asks the
app for no permission, since the agent's sandbox already decides what
the agent may reach. A link to a file reaches the agent as the link's text.

### Files You Attach

A file you attach in the app can be of any kind: it's
saved in the agent's `work` folder, the agent is told where, and a kind the
model reads reaches it with your message too.

## When the Agent Isn't Running

**`lnk agent acp` refuses at once when the agent can't answer, and says
why on the command's error output.** An app shows the error output as
the agent's log. A stopped agent is refused with `lnk agent start`, and
a paused one with `lnk agent resume`. An asleep agent wakes when the app
opens it. An app that says the agent exited lost its connection when the
agent stopped or restarted, and the app's next session starts the
command again.

## How the Command Reaches Your Agent

**`lnk agent acp` reaches the agent's harness as `lnk agent chat` does,
then carries each message between the two unchanged.** The harness
proves it holds the agent's key, and the command sends the key only
after that proof. Each line from the app goes to the harness's ACP
endpoint, and each message from the harness comes back as a line, so
the app gets what the harness offers. The one change is to a message that
attaches a file, which the command saves and names as above. A message with
its files is at most 64 MB.
[Link Harness's ACP](../../../../harnesses/link/docs/agents/harnesses/link/more/acp/README.md)
lists what Link Harness offers.

### Lines the Command Refuses

**The command answers two kinds of line itself, with an error, and
never passes them on.** One is a message outside your own
conversations, as Where You Write says. The other is a call to the
methods Link's own connections use with the harness, which take the
answers owed to your chats and move your agent's state.

## Who Can Reach Your Agent

**Only you, as the agent's user on its machine, can reach the agent
this way.** The command reads what reaches the harness from a file only
that user can read, as `lnk agent chat` does. The app talks as the
agent's owner, so a message from the app runs commands and uses the
tools your own messages use. Give the command only to apps you trust
with your agent.
