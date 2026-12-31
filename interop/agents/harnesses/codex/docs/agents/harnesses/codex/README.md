# Codex

> Codex, a Coder in Every Chat

**Codex is OpenAI's coding agent, which Link runs as a harness.** Link runs Codex over its Agent Client Protocol (ACP) adapter, in Link's sandbox, with your OpenAI or OpenRouter key.

<!-- quickstart -->

## Start Codex

Your first [`lnk agent start`](../../../../../../../../modules/agents/agent/docs/agents/README.md#start-your-agent) creates `link-up`. Name the model, then set the harness. Link downloads Codex the first time and asks first; in a script, add `--yes`.

```sh
lnk agent start --model.default openai/gpt-6.2-sol
lnk agent harness set codex
```

### Keys and Costs

Codex needs your OpenAI or OpenRouter API key, and that provider bills you for what the model uses. `lnk agent start` asks for the key in the terminal, or reads `OPENAI_API_KEY` or `OPENROUTER_API_KEY` when set. No flag takes a key. A model on your computer needs no key and has no API bill.

## Choose a Model

Codex takes an OpenAI or OpenRouter model, or a local one whose runtime answers the Responses API at `/v1/responses`, as [Ollama](https://ollama.com) does. It takes no other hosted provider. The second command below picks a local model. The third switches harness and model at once.

```sh
lnk agent model set openai/gpt-6.2-sol
lnk agent model set local/qwen3
lnk agent harness set codex --model openai/gpt-6.2-sol
```

## Chat with Your Agent

Talk in your terminal, or connect a chat app. Link carries the connection, and each chat is its own Codex session. [Connections](../../../../../../../../modules/agents/connections/docs/agents/connections/README.md) covers each service's token.

```sh
lnk agent chat
lnk agent connect telegram
lnk agent connect slack
lnk agent connect discord
lnk agent connect signal
```

### Send Pictures and Files

Codex reads the pictures you send, and a text file reaches the model as text, up to 200 KB. PDFs, voice notes and other files are left out, and the chat says so before the answer.

## Sandbox

Codex runs in Link's sandbox, as every harness does, with its own sandbox off. It reaches its home, your agent's files folder, and the network through Link's proxy, and it never stops to ask for approval. To allow more, or to test the limits, use these commands.

```sh
lnk agent show --permissions
lnk agent permission add --internet.hosts api.example.com
lnk agent harness check
```

### Own Sandbox With `--no-sandbox`

`--no-sandbox` turns Link's sandbox off and Codex's on, until a start with `--sandbox`. Commands then write only in the working folders, with no network. A command asking to leave goes to Codex's reviewer, a call to your model that approves or refuses. Linux needs user namespaces, which some containers turn off.

```sh
lnk agent start --no-sandbox
lnk agent start --sandbox
```

## Bring an Existing Install

Local Link can't bring one in. [`lnk agent migrate`](../../../../../../../../modules/agents/agent/docs/agents/README.md#migrate-your-agent) doesn't take a standalone Codex, and your own `~/.codex` stays separate and untouched. Your Codex agent under Link starts fresh, with its own sessions and settings.

## Switch Away

Set another harness to switch back. Conversations don't carry over: they stay in Codex's folder, and the switch names them first. Instructions in its `AGENTS.md` come along. Delete removes the install and the settings, memory and conversations Link keeps for Codex, and stops the agent if Codex runs it.

```sh
lnk agent harness set link
lnk agent harness show --harness codex
lnk agent harness delete --harness codex
```

## Move to Another Machine

[`lnk agent move`](../../../../../../../../modules/agents/agent/docs/agents/move/README.md#move-your-agent-to-the-cloud) takes the Codex home and your files folder to a box or cloud, and installs Codex there. A cloud bills you for the box. Anything outside those two folders stays.

```sh
lnk agent move aws
lnk agent move here
```

## Join a Team

A Link Harness agent on the same team can hand Codex work and bring the answer back to your chat. Codex learns its own name, its teammates and the team folder from Link's block in its `AGENTS.md`. [Create a Team](../../../../../../../../modules/agents/agent/docs/agents/team/README.md) explains teams.

```sh
lnk agent create work --harness codex
lnk agent team create research --with link-up --with work --lead link-up --write .
```

## Check on Your Agent

See that your agent answers, and read its log. [Troubleshooting](troubleshooting.md) has the fix for each known error, and [Security](security.md) lists what Codex installs and can reach. [Decisions](decisions.md) says why Link runs Codex this way. For the internals, read [Runtime](more/runtime.md) and [Developing](more/developing.md).

```sh
lnk agent show
lnk agent log show --follow
```

<!-- docs-tree:start -->

## Docs

### Pages

- [Runtime](more/runtime.md): The Codex adapter installs, configures, and runs the native harness for Link

### More

- [Developing](more/developing.md): Build and inspect the codex adapter from its workspace package
- [Decisions](decisions.md): Why `lnk-codex` runs Codex the way it does
- [Security](security.md): What `lnk-codex` installs and runs, beyond what Link's sandbox guarantees every harness
- [Troubleshooting](troubleshooting.md): What to do when Codex doesn't install, start or answer

<!-- docs-tree:end -->
