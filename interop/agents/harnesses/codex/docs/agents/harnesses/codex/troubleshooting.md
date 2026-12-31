# Troubleshooting

What to do when [Codex](README.md) doesn't install, start or answer. Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk agent show
```

## "Codex reaches an OpenAI or OpenRouter model, or one on this machine"

The agent's model is another hosted provider's, which Codex can't use.
Start the agent with an OpenAI model, or switch it to another harness
with [`lnk agent harness set link`](../../../../../../../../modules/agents/agent/docs/agents/harnesses/use/README.md#switch-in-one-command).

## Model's Server Has No `/v1/responses`

Codex asks a model in OpenAI's Responses API, and the program serving yours on
this machine doesn't answer it. Serve the model with one that does, such
as a current [Ollama](https://ollama.com), or switch the agent to Link
Harness, which every local server can answer:

```sh
lnk agent harness set link
```

## Downloaded Node Doesn't Match the Pin

A bad download: the Node it fetched doesn't match the SHA-256 in its
source. Nothing ran, so try again later.

## "Codex isn't installed"

Its install didn't finish. `lnk agent harness set codex` installs it again,
and [`lnk agent log show --follow`](../../../../../../../../modules/agents/agent/docs/agents/start/log/README.md#read-the-log) shows what npm said.

## Settings That Can't Be Read

Link changes `config.toml` at a start or a migration and keeps what else it holds,
so it stops at one it can't read rather than replace it. Repair the file
the message names, or move it aside to start with new settings, then run
the command again. In an agent's home, a link where the file or a folder
above it goes counts as one it can't read: put the file itself there.
