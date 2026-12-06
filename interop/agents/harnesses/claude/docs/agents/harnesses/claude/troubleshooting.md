# Troubleshooting

What to do when [Claude Code](README.md) doesn't install, start or answer. Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk agent show
```

## "Claude Code reaches an Anthropic model, or one on this machine"

The agent's model is another hosted provider's, which Claude Code
can't use. Start the agent with an Anthropic model, or switch it to
another harness with [`lnk agent harness set link`](../../../../../../../../modules/agents/agent/docs/agents/harnesses/use/README.md#switch-in-one-command).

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
