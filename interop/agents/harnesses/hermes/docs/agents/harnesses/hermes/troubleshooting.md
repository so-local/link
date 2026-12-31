# Troubleshooting

What to do when [Hermes Agent](README.md) doesn't install, start or remember.

## It fails or forgets with a local Ollama model

Inspect the runtime’s context limit when its error says the prompt is too
large. Increase that limit within the selected model’s capacity and your
computer’s memory. For example, a model that supports 64,000 tokens can
be served with `OLLAMA_CONTEXT_LENGTH=64000 ollama serve`.

## The install fails at `git clone` on a Mac

Its installer needs git, from the developer tools, which are on unless
you denied them. Allow them again:

```sh
lnk agent permission add --commands.developer_tools
```

## Install fails at Node on Linux with `libatomic.so.1`

Hermes installs a Node that needs the `libatomic.so.1` library, missing
from minimal Ubuntu and Debian images. Link looks for the library before
the install and adds its package, unasked on a box and after a yes in a
terminal. Where Link can't, the start stops at once and names the command,
`sudo apt-get install -y -q libatomic1` on Ubuntu. Run it, then start the
agent again.

## Another program uses one of your agent's ports

Find Hermes's ports with
[`lnk agent list --json`](../../../../../../../../modules/agents/agent/docs/agents/start/show.md#list-your-agents), stop the other program, and start your agent again.

## "can't be read, so it's left as it was"

Link changes `config.yaml` at a start and keeps what else it holds,
so it stops at one it can't read rather than replace it. Repair the file
the message names, or move it aside to start with new settings, then run
the command again. In an agent's home, a link where the file or a folder
above it goes counts as one it can't read: put the file itself there.

### Move Out of Link

A move out of Link stops only where that file is a link. Any other it
can't read is set aside whole, as `config.yaml.unread` in Link's copy of the
home. The move says so and goes on without it.
