# Troubleshooting

What to do when [OpenClaw](README.md) doesn't find its model, loses a turn or keeps
starting outside Link.

## "openclaw can't reach a model from a runtime here other than Ollama"

The model is in LM Studio, llama.cpp, vLLM or Jan. Link says so before
it installs OpenClaw or changes anything. Pull the model in Ollama, or use [Hermes](../../../../../hermes/docs/agents/harnesses/hermes/README.md).

## No local model offered

Ollama isn't installed or isn't running. [`lnk up`](../../../../../../../../docs/more/modules/install.md#pick-your-modules) installs it, and the
Ollama app or `ollama serve` in a terminal of its own keeps it running.

```sh
lnk up
```

## It answers "Auto-compaction could not recover this turn"

The model's context window was too small. [`lnk agent start`](../../../../../../../../modules/agents/agent/docs/agents/README.md#start-your-agent) again sets
32,768 tokens. A model that can't hold that much needs more memory, or
a hosted model.

## Another program uses one of your agent's ports

OpenClaw needs [a few ports in a row](security.md#its-ports), which
[`lnk agent list --json`](../../../../../../../../modules/agents/agent/docs/agents/start/show.md#list-your-agents) shows. Stop the program that took one, then start your agent.

## An old OpenClaw install keeps starting outside Link

Its own service, from before Link ran it, is still installed outside
its home. See [Clean up an old OpenClaw
install](README.md#clean-up-an-old-install).

## "can't be read, so it's left as it was"

Link changes `openclaw.json` at a start and keeps what else it holds,
so it stops at one it can't read rather than replace it. Repair the file
the message names, or move it aside to start with new settings, then run
the command again. In an agent's home, a link where the file or a folder
above it goes counts as one it can't read: put the file itself there.

### Move Out of Link

A move out of Link stops only where that file is a link. Any other it
can't read is set aside whole, as `openclaw.json.unread` in Link's copy of the
home. The move says so and goes on without it.

### Settings With Comments

Link reads an `openclaw.json` with comments or single quotes as OpenClaw
does, and writes it back as plain JSON. The settings stay, and the
comments don't.
