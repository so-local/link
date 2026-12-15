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
safe, and the folders you give it. When you move or share an agent, the state
goes with the agent. [State](state/README.md) explains each kind of state.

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

## Two Kinds of State

An agent's state comes in two kinds: files the agent changes, and the safe
that steers the agent.

### Files

**An agent reads and writes its own files.** Its instructions, its skills, its
memory, and the folders you give it are files the agent can change during its
work.

### Safe

**An agent's safe holds what steers the agent.** The agent's safe, its
folder in [Link Safe](../../../../storage/safe/docs/config/safe/README.md),
keeps the agent's settings, its sandbox rules, and its secrets. The agent
works under what its safe says, but the agent can never read or change its
safe. So nothing an agent does can change the sandbox rules or the settings in
its safe.

## How a Harness Works

**A harness is a computer program that calls an AI model in a loop.** A
function receives input, produces output, and may use that output as its next
input. Using output as input again is called recursion. The harness runs this
loop around the model.

### Input and Output

**The model receives input, thinks about it, and produces output.** Ask your
agent which of your files mention a deadline. The model doesn't answer at once.
Its output is a request to search your files.

### Output Becomes Input

**The harness does what the model asks and feeds the result back in as the next
input.** The harness searches your files and hands the model what it found, as
text. The model reads the results, finds one more folder, and asks for a search
of that folder.

### Agent Answers

**The agent answers when the job is done.** The loop repeats until the model
has an answer or needs to ask you something. Each round runs the model again
on its own output. Only then does the agent give you its answer.

### Around the Loop

**A harness is the loop and everything around the loop.** The harness keeps your
conversations, loads the agent's instructions and skills, and runs its tools.
A good harness makes the loop fast, safe, and pleasant.

## Why Parts Matter

The parts tell you what changes when you move or migrate an agent.

### Moving

**Moving an agent moves all five parts.** Its state, harness, model,
connections, and tools go to the cloud together, and all five parts come back
to your computer. [Move Your Agent](move/README.md) shows each step.

### Migrating

**Migrating swaps one part.** When you come from OpenClaw, Hermes, or
DeepSeek, Local Link replaces only the harness. Your agent keeps everything
else, as [Migrate Your Agent](migrate/README.md) shows.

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
