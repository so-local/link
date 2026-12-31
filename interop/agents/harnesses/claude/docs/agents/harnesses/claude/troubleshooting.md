# Troubleshooting

What to do when [Claude Code](README.md) doesn't install, start or answer. Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk agent show
```

## "Claude Code reaches an Anthropic model, or one on this machine"

The agent's model is another hosted provider's, which Claude Code
can't use. Start the agent with an Anthropic model, or switch it to
another harness with [`lnk agent harness set link`](../../../../../../../../modules/agents/agent/docs/agents/harnesses/use/README.md#switch-in-one-command).

## Model's Server Has No `/v1/messages`

Claude Code asks a model in Anthropic's Messages API, and the program serving yours on
this machine doesn't answer it. Serve the model with one that does, such
as a current [Ollama](https://ollama.com), or switch the agent to Link
Harness, which every local server can answer:

```sh
lnk agent harness set link
```

## Downloaded Node Doesn't Match the Pin

A bad download: the Node it fetched doesn't match the SHA-256 in its
source. Nothing ran, so try again later.

## "Claude Code isn't installed"

Its install didn't finish. `lnk agent harness set claude` installs it again,
and [`lnk agent log show --follow`](../../../../../../../../modules/agents/agent/docs/agents/start/log/README.md#read-the-log) shows what npm said.

## Saved Session Won't Resume

Claude Code could not resume the saved native session. Stop the agent
before checking its native files and runtime compatibility. Keep the
saved session and `threads.json` together while repairing the cause,
then restart with the compatible runtime. Deleting the binding would
start an empty conversation instead of recovering the saved one.

## "reading saved session bindings"

The hub cannot read valid session routing, so it refuses native startup.
Stop the agent and inspect `threads.json` in its Claude harness home.
Restore a valid copy matching the native session files, then restart.
Do not replace damaged metadata with an empty map to make health pass.

## Settings That Can't Be Read

Link changes `settings.json` at a start or a migration and keeps what else it holds,
so it stops at one it can't read rather than replace it. Repair the file
the message names, or move it aside to start with new settings, then run
the command again. In an agent's home, a link where the file or a folder
above it goes counts as one it can't read: put the file itself there.
