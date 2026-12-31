# OpenClaw

> OpenClaw Has Personality and a Firm Grip

**[OpenClaw](https://openclaw.ai) is an open-source personal assistant, with its own
personality files and commands you send from your phone.** Local Link
installs it, keeps it in a sandbox and up to date, and runs it as your
agent's harness.

<!-- quickstart -->

## Start OpenClaw

Your first [`lnk agent start`](../../../../../../../../modules/agents/agent/docs/agents/README.md#start-your-agent) creates `link-up` and asks for a model. Then set the harness. Link downloads OpenClaw the first time and asks first; in a script, add `--yes`.

```sh
lnk agent start
lnk agent harness set openclaw
```

### Keys and Costs

OpenClaw takes a hosted model with your Anthropic, OpenAI or OpenRouter key, and that provider bills you for what the model uses. `lnk agent start` asks for the key, or reads the provider's variable, such as `ANTHROPIC_API_KEY`, when set. No flag takes a key. A local model has no API bill.

## Choose a Model

Without `--model.default`, OpenClaw uses [Link's default for your provider](../../../../../../../../modules/agents/agent/docs/agents/README.md). Local models run only through Ollama, which must be running, with a 32,768-token context that Link sets. For LM Studio, llama.cpp, vLLM or Jan, use [Hermes](../../../../../hermes/docs/agents/harnesses/hermes/README.md).

```sh
lnk up
lnk agent model set local/qwen3
```

### OpenAI on a Mac

OpenAI models work on a Mac in the sandbox, as anywhere. OpenClaw's Codex plugin asks `ps` about processes, which the sandbox can't run, so Link's [stand-in answers](decisions.md#codexs-ps-on-a-mac).

## Chat with Your Agent

Talk in your terminal, or connect a chat app. Link carries the connection, so switching harness keeps the same bots and accounts, and OpenClaw's own channels and cron stay off. [Connections](../../../../../../../../modules/agents/connections/docs/agents/connections/README.md) covers each service's token.

```sh
lnk agent chat
lnk agent connect telegram
lnk agent connect slack
lnk agent connect discord
lnk agent connect signal
```

### One Chat at a Time

OpenClaw answers one chat at a time; a message in another waits. Once anyone but you talks to the agent, its own subagents, and work left running after an answer, can't use [tools that need the conversation](../../../../../docs/agents/harnesses/adapters/compare.md#tools-that-need-the-conversation), such as Browser and Scheduler.

### Send Pictures and Files

A text file reaches the model as text, up to 200 KB. Pictures up to 2 MB are read with a model from Anthropic, OpenAI or Google. PDFs, voice notes, other files and unread pictures are left out, and the chat says so before the answer.

### What OpenClaw Remembers

At each start, Link's notes and what Hermes remembered go into a block of the workspace's `MEMORY.md`. Your persona and owner go into a block of `SOUL.md`, standing instructions into `AGENTS.md`, and your skills into an extra skills folder. The rest of each file stays.

### Free Memory While Idle

OpenClaw runs as a gateway, its own server, and a small helper passes messages to it. The helper stays up by default. Set `rest_after = "5m"` under `[run]` in your agent's specification to end it after five idle minutes. In our measurement memory fell from 1,202 MB to 1,095 MB, and the next message waited 7.8 s. The gateway keeps running.

## Sandbox

OpenClaw runs in Link's sandbox, as every harness does. It reaches its home, your agent's files folder, and the network through Link's proxy. `lnk agent start --no-sandbox` removes that limit: the harness can then read your whole home folder. To allow only what you need, or to test the limits, use these commands.

```sh
lnk agent show --permissions
lnk agent permission add --internet.hosts api.example.com
lnk agent harness check
```

## Bring an Existing Install

Migration finds your agents and copies the ones you pick, with supported secrets, connections and jobs. The original files stay and its service is kept stopped. The second command moves back out, where OpenClaw isn't installed, and runs `openclaw doctor --fix` once.

```sh
lnk agent migrate --from openclaw
lnk agent migrate --to openclaw
```

### Several Agents and Profiles

Each agent arrives as an OpenClaw of its own, without the others' routes. A profile such as `~/.openclaw-side` counts as another agent, renamed `<name>-profile` on a clash. A folder with settings identical to yours is taken for a copy and left; one with no service is asked about, and `--yes` skips it.

### Files and Secrets

Migrate copies `~/.openclaw`. Workspaces or `skills.load.extraDirs` folders outside it don't come, and the first start names them. Skills in `~/.agents/skills` are copied, never removed. Keys and bot tokens go to Link's secrets and leave the copy.

### Clean Up an Old Install

An OpenClaw installed before Link, or run outside its sandbox, leaves files and a service [outside its home](security.md#outside-its-home). `show` finds them. `delete`, run in a terminal without `--yes`, asks to delete them after its home. Then `start` installs a fresh OpenClaw.

```sh
lnk agent harness show --harness openclaw
lnk agent harness delete --harness openclaw
lnk agent start
```

## Switch Away

Set another harness to switch back. Your conversations, instructions, skills, memory and persona come along as far as the new harness can take them. Delete removes the install and the settings, memory and conversations Link keeps for OpenClaw, and stops the agent if OpenClaw runs it.

```sh
lnk agent harness set link
lnk agent harness show --harness openclaw
lnk agent harness delete --harness openclaw
```

### Workspace Files

Files you keep in OpenClaw's workspace are copied to your files folder, replacing none. OpenClaw's own files and links stay, as does anything that can't be copied, which is named. `.git`, `.envrc`, `.vscode`, `.idea` and hook files stay unless `write_dot_files` allows them. A workspace that is a link stops the switch.

### Memory and Skills Carried

Memory means `MEMORY.md`, `USER.md`, `DREAMS.md`, `TOOLS.md`, `HEARTBEAT.md` and Markdown under `memory`, except hidden folders and untouched templates. Skills come from the workspace, its `.agents/skills`, `~/.agents/skills` and `~/.openclaw/skills`; the first of a repeated name wins.

### What Stays Behind

The switch names unreadable files and how many records stayed, non-text skill files such as pictures and fonts, and MCP servers you added that the next harness won't use. OpenClaw's files are never changed. A database another program holds stops the switch until you retry.

### Conversations Coming In

OpenClaw can't rebuild another harness's sessions. Link keeps the whole history and gives OpenClaw a limited part with your next message, and says so.

## Move to Another Machine

[`lnk agent move`](../../../../../../../../modules/agents/agent/docs/agents/move/README.md#move-your-agent-to-the-cloud) takes the OpenClaw home and your files folder to a box or cloud, and installs OpenClaw there. A cloud bills you for the box. Anything outside those two folders stays.

```sh
lnk agent move aws
lnk agent move here
```

## Join a Team

A Link Harness agent on the same team can hand OpenClaw work and bring the answer back to your chat. [Create a Team](../../../../../../../../modules/agents/agent/docs/agents/team/README.md) explains teams.

```sh
lnk agent create work --harness openclaw
lnk agent team create research --with link-up --with work --lead link-up --write .
```

## Check on Your Agent

See that your agent answers, and read its log. [Troubleshooting](troubleshooting.md) has the fix for each known error, and [Security](security.md) lists what OpenClaw installs and can reach. [Decisions](decisions.md) says why Link runs OpenClaw this way. For the internals, read [Runtime](more/runtime.md) and [Developing](more/developing.md).

```sh
lnk agent show
lnk agent log show --follow
```

<!-- docs-tree:start -->

## Docs

### Pages

- [Runtime](more/runtime.md): The openclaw adapter installs, configures, and runs the native harness for Link

### More

- [Developing](more/developing.md): Build and inspect the openclaw adapter from its workspace package
- [Decisions](decisions.md): Why `lnk-openclaw` runs OpenClaw the way it does
- [Security](security.md): What `lnk-openclaw` installs and runs, beyond what Link's sandbox guarantees every harness
- [Troubleshooting](troubleshooting.md): What to do when OpenClaw doesn't find its model, loses a turn or keeps starting outside Link

<!-- docs-tree:end -->
