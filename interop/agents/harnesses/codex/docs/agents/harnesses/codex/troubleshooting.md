# Troubleshooting

What to do when [Codex](README.md) doesn't install, start or answer. Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk agent show
```

## "Codex reaches an OpenAI or OpenRouter model, or one on this machine"

The agent's model is another hosted provider's, which Codex can't use.
Start the agent with an OpenAI model, or switch it to another harness
with [`lnk agent harness set link`](../../../../../../../../modules/agents/agent/docs/agents/harnesses/use/README.md#switch-in-one-command).

## Downloaded Node Doesn't Match the Pin

A bad download: the Node it fetched doesn't match the SHA-256 in its
source. Nothing ran, so try again later.

## "Codex isn't installed"

Its install didn't finish. `lnk agent harness set codex` installs it again,
and [`lnk agent log show --follow`](../../../../../../../../modules/agents/agent/docs/agents/start/log/README.md#read-the-log) shows what npm said.
