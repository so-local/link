# What Are Agents

**An agent is a long-running computer program that can accomplish a wide
variety of tasks.** An agent can keep running for days, weeks, or even years.
Every agent is made of the same five parts: state, harness, model,
connections, and tools. Once you know the five parts, you know every agent.

## Five Parts

**The model thinks, the harness runs the model, the tools act, the connections
reach you, and the state keeps the files.** Every agent has all five parts.

### [State](state/README.md)

**An agent's state is what makes the agent your agent.** State is the files
and folders the agent keeps: its instructions, its skills, its memory, its
safe, and the folders you give it. The safe holds the agent's settings and
secrets, and the agent can't read or change it. [State](state/README.md)
explains each kind.

### [Harness](../../../harnesses/docs/agents/harnesses/README.md)

**An agent's harness is what makes the agent work.** The harness runs the AI
model, hands it tools, and keeps your conversations.
[How a Harness Works](#how-a-harness-works) explains what a harness does, and
[Harnesses](../../../harnesses/docs/agents/harnesses/README.md) lists the
harnesses you can choose.

### [Model](../../../model/docs/agents/models/README.md)

**An agent's model is the AI that does the thinking.** A model comes from a
provider like Anthropic or OpenAI, or it runs on your own computer. You can
change an agent's model and keep everything else, as
[Models](../../../model/docs/agents/models/README.md) explains.

### [Connections](../../../connections/docs/agents/connections/README.md)

**An agent's connections are where you reach the agent.** A connection links
the agent to Discord, Telegram, Slack, or Signal, so you can text your agent
from your phone. [Connections](../../../connections/docs/agents/connections/README.md)
lists every channel.

### [Tools](../../../tools/docs/agents/tools/README.md)

**An agent's tools are what the agent can do.** Memory, web search, file
access, and the scheduler are tools. Each tool gives the agent one more way to
act, and [Tools](../../../tools/docs/agents/tools/README.md) lists every tool.

## How a Harness Works

**A harness calls the model again and again until the job is done.** Ask your
agent which of your files mention a deadline. The model can't see your files,
so it asks for a search. The harness runs the search and hands back what it
found. The model may ask for another, and once it has the answer, the agent
tells you.

### Agent Runtime

**Local Link's agent runtime, `lnk agent`, holds your agent's harness and can
swap it.** `lnk agent harness set` moves the agent to another harness and keeps
everything else. Claude Code, Codex, and Hermes Agent each run only their own
harness, so for them the agent runtime and the harness are one program. A single
program is why most people use one word for both.

## Why Parts Matter

The parts tell you what changes when you move or migrate an agent.

### Moving

**Moving an agent moves all five parts.** Its state, harness, model,
connections, and tools go to the cloud together, and all five parts come back
to your computer. [Move Your Agent](move/README.md) shows each step.

### Migrating

**Migrating brings in an agent you already have.** An agent from OpenClaw,
Hermes, or DeepSeek keeps its harness, files, and memory, and Local Link adds
its sandbox and commands. You can switch harnesses afterwards.
[Migrate Your Agent](migrate/README.md) shows how.

## Teams of Agents

**A team lets agents talk to one another.** Put three agents on a team, and
each one gets tools to ask the others for help. A team is a group of agents,
not part of any one agent. [Create a Team](team/README.md) shows each step.

## Sandbox Keeps Agents Safe

**Every agent Local Link runs works inside a sandbox.** The sandbox lets an
agent reach only the folders and hosts you allow, and it asks you before
anything more. The agent's safe holds the sandbox rules, and the sandbox
keeps them. The sandbox isn't part of the agent, and the sandbox is what makes
running an agent safe.
[Sandbox](../../../../security/sandbox/docs/tooling/sandbox/README.md) explains
how the sandbox works.
