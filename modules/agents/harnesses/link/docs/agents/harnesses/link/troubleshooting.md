# Troubleshooting

What to do when Link Harness doesn't answer, or answers wrong. Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk agent show
```

## Start and Connect

These symptoms come before the first answer: a refused start or a missing connection.

### macOS: "Operation not permitted" before an answer

A native sandbox denial of `file-read-data` on the agent's `agent`
folder indicates a harness that opens the parent for reading before
accessing its conversations. Update the Link Harness and restart the
agent. The harness traverses this parent without listing it; access to
each child stays subject to the sandbox's grants.

### It doesn't answer on a connection

[Follow the log](../../../../../../agent/docs/agents/start/log/README.md#read-the-log). The connection modules' log is
`~/.lnk/data/agents/<agent>/logs/bridge.log`.

```sh
lnk agent log show --follow
```

### "Signal isn't linked"

[Connect Signal](../../../../../../connections/docs/agents/connections/README.md#connect-an-app) in a terminal, and scan the code from
the agent's phone (Settings > Linked Devices > Link New Device).

```sh
lnk agent connect signal
```

## Model setup

Model errors can come from a missing selection or the provider's credential.
Inspect the returned error before changing the model's configuration.

### "Your agent couldn't answer: its provider refused the agent's key"

Run the command the message names, [`lnk agent model set`](../../../../../../agent/docs/agents/models/agent/README.md#switch-in-one-command) with your agent's
model, at a terminal. The command asks for the right key, or takes it from
the variable the message names, such as `ANTHROPIC_API_KEY`.

### "this conversation is from an older version of Link"

Link Harness can't read what an earlier build kept of that chat, and
leaves its file as it was. [`lnk agent chat start`](../../../../../../agent/docs/agents/chat/README.md#chats-and-messages) begins a new
conversation, with the agent's memory and files as they were.

### "no model named for ..."

Name the model it runs on: [`lnk agent start --model.default <name>`](../../../../../../agent/docs/agents/README.md#start-your-agent), a hosted
model's name or one [`lnk model list`](../../../../../../model/docs/agents/models/README.md#list) shows running on this computer.

### "the model answered 400 ... does not support tools"

Pick a model that takes tools (`lnk agent start --model.default local/qwen3`), or
[`lnk agent memory stop`](../../../../../../tools/memory-tool/docs/agents/tools/memory/README.md#stop-the-engine).

### A model on your computer is slow, ignores its notes, or cuts a long answer

On a model on your computer it's slow, ignores a note it was given (it says it can't see what you told
it), or can't write out a
long answer. A small model (`qwen3:8b`) takes tens of seconds a turn
with memory on, and tries a tool's call more than once. It may not use
a note in its prompt, and its runtime may run it with a window too
small for a long answer (`ollama ps` shows its context).

#### Use a larger model

Use a larger model, or a hosted one: `lnk agent start --model.default
claude-sonnet-5-6`, which asks for the key unless `ANTHROPIC_API_KEY`
is set or one is kept. `start` and `status` mark such a model ⚠️.

## Window and Memory

These symptoms come from how much of a conversation the model is sent.

### It forgot something from long ago, or makes things up about it

Past the window it's sent, it has only its summary. A larger `[window]
max` in its specification (`lnk agent spec show`) helps, at a higher price per
message, up to the model's own. [`lnk agent memory start`](../../../../../../tools/memory-tool/docs/agents/tools/memory/README.md#start-and-stop-memory) lets it search
the conversation's files, which keep everything.

### "this message is more than the model takes at once"

Link left out the older half of the conversation and asked again, and
the model still refused. A long chat is halved at each try, so send the
message again. If it's still refused, send it in parts, or as a file the agent
can read. Where short messages are refused too, the agent's log says the
window it sent: set a smaller `[window] max`, or correct the model's window in
`~/.lnk/safe/models/facts.toml`, which [`lnk model show <model>`](../../../../../../model/docs/agents/models/README.md#where-things-live) prints.

### "the window ... is too small for the agent's instructions and tools"

The `[window] max` you set holds less than the agent's own instructions,
its tools' descriptions, and room for its answer, so nothing of the
conversation would fit. Nothing is sent to the model. Run the
[`lnk agent restart --window.max`](../../../../../../agent/docs/agents/start/README.md#stop-and-restart) the message names, the smallest window
that leaves room for a conversation, or a larger one.

### "the agent's instructions and tools ... don't fit its model's window"

The model's own window, as its facts or its runtime say, holds less than
the agent's instructions, its tools' descriptions, and room for its
answer. Nothing is sent to the model. Pick a model with a larger window
with [`lnk agent model set`](../../../../../../agent/docs/agents/models/agent/README.md#switch-in-one-command), or give the agent fewer tools. A model nobody
described is never refused this way: Link sends the turn and lets the
model take what it can.

## Skills and Tools

These symptoms come from a skill that doesn't load or a tool that doesn't run.

### A skill isn't in `lnk agent show --instructions`

Its `SKILL.md` must start with front matter between two lines of `---`,
with a `name` the same as its folder's and a `description`. `lnk agent
skill add` says what's wrong with one.

### Tool failures

Tools can fail while starting or during a call. Inspect their logs to
distinguish a missing tool from one that was offered and returned an error.

#### A tool is missing from its answers

[`lnk agent log show`](../../../../../../agent/docs/agents/start/log/README.md#read-the-log) says why ("tool ... left out of this turn"). [`lnk agent show --permissions`](../../../../../../agent/docs/agents/models/agent/README.md#set-its-model-and-how-hard-it-thinks) lists the tools it may call.

#### A tool runs but fails

`lnk agent log show --follow` includes failed tool calls as well as startup
messages. Each notice names the tool, how the call failed and the size of
its answer, and is followed by the IDs of its chat and call. It holds
neither the call's arguments nor its answer, which may be private: ask
the agent in that chat what the tool answered, or find the call's ID in
the chat's `events.jsonl`. An idle agent may show only its startup
lines. Reproduce the failure while following the log to capture its cause.
