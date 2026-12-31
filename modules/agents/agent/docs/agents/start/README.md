# Start Your Agent

> Start Small, Keep Your Choices

**Your first `lnk agent start` creates [Link Up](../../../../../../agents/docs/agents/readymade/link-up.md), an agent that
does anything Local Link can do for you.** Start more agents, blank or from an
archive someone shared, and each keeps its settings for later starts.

```sh
lnk agent start
```

When your agent doesn't answer, or answers slowly, [its log](log/README.md)
says why.

## Check What Starting an Agent Needs

You need a Mac, or a Linux computer on x86_64 or arm64 with bubblewrap
installed. You also need a model. One from Anthropic, OpenAI, or OpenRouter
needs an API key, and the provider bills you. One on your own computer needs
no key and uses your computer's memory and power.

## Start Your Agent in the Background

The first start asks which model service you want, then which model, and
asks for the key if it needs one. It installs what the agent uses, then
leaves the agent running, also after a restart of your computer. To answer
the model question up front, name the model.

```sh
lnk agent start --model.default local/qwen3
```

### Give a Hosted Model's Key

Paste the key when `lnk` asks, or set `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`,
or `OPENROUTER_API_KEY` before you start. Never put a key in the command
itself, where other people on the computer can see it. Each start checks that
the provider takes the key, which costs nothing, and says
[how to replace it](../models/agent/README.md#replace-a-refused-key) if it doesn't.

### Ask Link Up for Anything

Link Up is the agent your first start makes. Ask Link Up "Make me a new
agent" or "Make a box, and leave a file on it", and Link Up runs the commands
itself and shows each one. [Link MCP](../../../../tools/mcp/docs/agents/tools/mcp/README.md)
is the tool behind it, and any agent can have it with `lnk agent tool add mcp`.

## Add Tools

Link Up comes with files, a scheduler, and Link MCP turned on. An agent you
make yourself starts with every tool off except those you pick when asked.
Add one at any time, and restart the agent when `lnk` offers.
[Manage Tools](../tools/use/README.md) lists what each needs.

```sh
lnk agent tool add web
```

## Start Several Agents

[Make another agent](create.md) for a different job, then start one by name
or all of them at once. If one can't start, the others still do, and the
last lines say which didn't and why.

```sh
lnk agent start --agent work
lnk agent start --all
```

## Start From an Archive

Skip the setup and start from an agent someone already made, as
[Share Your Agent](../share/README.md#start-from-a-community-agent) shows.

## Stop and Restart

Stop your agent and everything started for it, until you start it again. A
restart keeps its model, files, and tools, and takes the same settings as a
start. [Keep Your Agent Running](running.md) explains reboots, crashes, and
company proxies.

```sh
lnk agent stop
lnk agent restart
```

## Start Without a Terminal

A script has nobody to answer questions, so name the model in the command
and set its key in the environment. The agent works in
`~/Link/Agents/<name>/home` unless `--run.files <dir>` names another folder.
[Choose an Agent's Model](../models/agent/selection.md) lists the flags that
answer each question.

## Manage Your Agents

[Create and Delete Agents](create.md) gives each agent its own name and
settings, and removes one you no longer need. [What a Delete Does](deleting.md)
says what stays, and [Agents on a Hosting Account](hosted.md) covers a cloud that
runs agents for you.
[List and Show Agents](show.md) finds your agents, says whether each runs, and
shows everything about one. [Security](security.md) and
[Decisions](decisions.md) explain the lifecycle boundaries. The [command
reference](../../more/reference/modules/agents/agent.md#lnk-agent-start) lists every flag.

<!-- docs-tree:start -->

## Docs

### Pages

- [Create and Delete Agents](create.md): Create an additional agent with its own name, model, files, and connections
- [Agents on a Hosting Account](hosted.md): A cloud account that hosts agents makes, runs and bills the agents there
- [What a Delete Does](deleting.md): See what goes when you delete an agent, and what stays
- [List and Show Agents](show.md): List your agents, ask whether one runs, and see everything about an agent in one readout
- [Keep Your Agent Running](running.md): Your agent keeps running through crashes and reboots until you stop the agent
- [Agent Log](log/README.md): Your agent's log is what its harness and Local Link wrote while the agent ran

### More

- [Decisions](decisions.md): Why agents keep stable identities, separate folders and predictable startup settings
- [Security](security.md): How shared bridges and idle-agent processes retain each agent's identity and isolation

<!-- docs-tree:end -->
