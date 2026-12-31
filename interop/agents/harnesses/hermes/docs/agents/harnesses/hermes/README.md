# Hermes Agent

> Hermes, the Messenger, Speaks Any Model

**[Hermes Agent](https://hermes-agent.nousresearch.com) is Nous Research's agent, and takes a model from any local runtime or a hosted one.**
Local Link installs it, keeps it in a sandbox and up to date, and runs it
as your agent's harness.

<!-- quickstart -->

## Start Hermes Agent

Your first [`lnk agent start`](../../../../../../../../modules/agents/agent/docs/agents/README.md#start-your-agent) creates `link-up` and asks for a model. Then set the harness. Link downloads Hermes Agent the first time and asks first; in a script, add `--yes`.

```sh
lnk agent start
lnk agent harness set hermes
```

### Keys and Costs

For a hosted model, Hermes needs your Anthropic, OpenAI or OpenRouter key, and that provider bills you for what the model uses. `lnk agent start` asks for the key, or reads the provider's variable, such as `ANTHROPIC_API_KEY`, when set. No flag takes a key. A local model has no API bill.

## Choose a Model

Use a hosted model, or a local one from a runtime [`lnk model list`](../../../../../../../../modules/agents/model/docs/agents/models/README.md#list) finds with an OpenAI-compatible endpoint, such as Ollama, LM Studio or llama.cpp. The runtime's context must fit Hermes's prompt; [Troubleshooting](troubleshooting.md) shows how.

```sh
lnk up
lnk agent model set local/qwen3
```

### Reasoning Effort

If Hermes's `config.yaml` sets no `agent.reasoning_effort`, Link sets `medium`, as Hermes's own install does. That costs more tokens on each turn. A value you set stays.

## Chat with Your Agent

Talk in your terminal, or connect a chat app. Link carries the connection, so switching from OpenClaw keeps the same bots and accounts, and Hermes holds no bot token. [Connections](../../../../../../../../modules/agents/connections/docs/agents/connections/README.md) covers each service's token.

```sh
lnk agent chat
lnk agent connect telegram
lnk agent connect slack
lnk agent connect discord
lnk agent connect signal
```

### One Chat at a Time

Hermes answers one chat at a time; a message in another waits. Once anyone but you talks to the agent, its own subagents, and work left running after an answer, can't use [tools that need the conversation](../../../../../docs/agents/harnesses/adapters/compare.md#tools-that-need-the-conversation), such as Browser and Scheduler.

### Send Pictures and Files

Hermes reads the pictures you send, and a text file reaches the model as text, up to 200 KB. PDFs, voice notes and other files are left out, and the chat says so before the answer.

### What Hermes Agent Remembers

At each start, Link's notes and what OpenClaw remembered become entries in Hermes's `MEMORY.md`, marked `(from link)` or `(from openclaw)`, within 1,600 of its 2,200 characters. Your persona, owner and standing instructions go into a block of `SOUL.md`; the rest of each file stays.

### Free Memory While Idle

Hermes runs as a gateway, its own server, and a small helper passes messages to it. The helper stays up by default. Set `rest_after = "5m"` under `[run]` in your agent's specification to end it after five idle minutes. In our measurement memory fell from 513 MB to 404 MB, and the next message waited 2.4 s. The gateway and schedules keep running.

## Sandbox

Hermes runs in Link's sandbox, as every harness does. It reaches its home, your agent's files folder, and the network through Link's proxy. `lnk agent start --no-sandbox` removes that limit: the harness can then read your whole home folder. To allow only what you need, or to test the limits, use these commands.

```sh
lnk agent show --permissions
lnk agent permission add --internet.hosts api.example.com
lnk agent harness check
```

## Bring an Existing Install

Migration copies your Hermes install and chosen profiles into Link-managed agents. The plan names files, secrets, connections and scheduled jobs before anything changes. The second command moves back out, as a new profile beside yours.

```sh
lnk agent migrate --from hermes
lnk agent migrate --to hermes
```

### Chats Moved Back Out

A chat resumes with `hermes chat --resume`. An agent named `hermes`, or another name Hermes reserves, lands as the profile `hermes-link`, and its chats resume with `hermes -p hermes-link chat --resume`. It runs a gateway of its own, because Link sets `gateway.standalone` in that profile.

## Switch Away

Set another harness to switch back. Your conversations, instructions, skills and memory come along as far as the new harness can take them. Native history and memory files stay in Hermes's home. Link doesn't run `hermes claw migrate`. Delete removes the install and the settings, memory and conversations Link keeps for Hermes Agent, and stops the agent if Hermes Agent runs it.

```sh
lnk agent harness set link
lnk agent harness show --harness hermes
lnk agent harness delete --harness hermes
```

### What Stays Behind

The switch names each: what a `memory.provider` holds, memory files Link has no form for, skills with no name, a shared name or a folder outside your home, hooks, plugins you added, and tool servers that are off, filtered, signed in with OAuth or set from a variable. Unreadable conversations are named too.

### Scheduled Jobs

Jobs move to [Link's schedules](../../../../../../../../modules/agents/agent/docs/agents/harnesses/use/README.md#what-comes-along) after you agree to each. One sending only to a platform goes to its home chat, else the chat that made it. The switch names jobs it can't carry and settings Link lacks: `grace_minutes`, `catch_up`, `cron.catch_up_missed`, `jitter_seconds` and `failure_deliver`.

### Conversations Coming In

Conversations from another harness become Hermes sessions you can resume, with tool records and images, and no past tool call runs again. Thinking and unsupported content stay in Link's archive, and the switch names them first.

## Move to Another Machine

[`lnk agent move`](../../../../../../../../modules/agents/agent/docs/agents/move/README.md#move-your-agent-to-the-cloud) takes the Hermes Agent home and your files folder to a box or cloud, and installs Hermes Agent there. A cloud bills you for the box. Anything outside those two folders stays.

```sh
lnk agent move aws
lnk agent move here
```

## Join a Team

A Link Harness agent on the same team can hand Hermes Agent work and bring the answer back to your chat. [Create a Team](../../../../../../../../modules/agents/agent/docs/agents/team/README.md) explains teams.

```sh
lnk agent create work --harness hermes
lnk agent team create research --with link-up --with work --lead link-up --write .
```

## Check on Your Agent

See that your agent answers, and read its log. [Troubleshooting](troubleshooting.md) has the fix for each known error, and [Security](security.md) lists what Hermes Agent installs and can reach. [Decisions](decisions.md) says why Link runs Hermes Agent this way. For the internals, read [Runtime](more/runtime.md) and [Developing](more/developing.md).

```sh
lnk agent show
lnk agent log show --follow
```

<!-- docs-tree:start -->

## Docs

### Pages

- [Runtime](more/runtime.md): The hermes adapter installs, configures, and runs the native harness for Link

### More

- [Developing](more/developing.md): Build and inspect the hermes adapter from its workspace package
- [Decisions](decisions.md): Why `lnk-hermes` runs Hermes Agent the way it does
- [Security](security.md): What `lnk-hermes` installs and runs, beyond what Link's sandbox guarantees every harness
- [Troubleshooting](troubleshooting.md): What to do when Hermes Agent doesn't install, start or remember

<!-- docs-tree:end -->
