# DeepSeek Harness

> DeepSeek, a Whale That Fits in a Sandbox

**[DeepSeek Harness](https://github.com/deepseek-ai/deepseek-harness) is
DeepSeek's open-source agent.** Local Link installs it (about 800 MB),
keeps it in a sandbox and up to date, and turns off everything it would
send DeepSeek.

<!-- quickstart -->

## Start DeepSeek Harness

Your first [`lnk agent start`](../../../../../../../../modules/agents/agent/docs/agents/README.md#start-your-agent) creates `link-up`. Name the model, then set the harness. Link downloads DeepSeek Harness, about 800 MB, the first time and asks first; in a script, add `--yes`.

```sh
lnk agent start --model.default openrouter/deepseek/deepseek-v4-pro
lnk agent harness set deepseek
```

### Keys and Costs

DeepSeek's own models come through OpenRouter, which bills you for what the model uses. `lnk agent start` asks for your OpenRouter key in the terminal, or reads `OPENROUTER_API_KEY` when set. Anthropic and OpenAI models take their own keys. No flag takes a key. A local model has no API bill.

## Choose a Model

DeepSeek Harness takes a model from Anthropic, OpenAI or OpenRouter, or from any local runtime Link supports.

```sh
lnk agent model set openrouter/deepseek/deepseek-v4-pro
lnk agent model set local/qwen3
```

## Chat with Your Agent

Talk in your terminal, or connect a chat app. Link carries the connection, and each chat is its own session that resumes after a restart. Commands such as `/goal` or `/compact` do nothing there, and the chat says so. [Connections](../../../../../../../../modules/agents/connections/docs/agents/connections/README.md) covers each service's token.

```sh
lnk agent chat
lnk agent connect telegram
lnk agent connect slack
lnk agent connect discord
lnk agent connect signal
```

### Send Pictures and Files

A text file reaches the model as text, up to 200 KB. Pictures are read only with a model from Anthropic, OpenAI or Google. PDFs, voice notes, other files and unread pictures are left out, and the chat says so before the answer.

## Sandbox

DeepSeek Harness runs in Link's sandbox, as every harness does, with its own sandbox off. It reaches its home, your agent's files folder, and the network through Link's proxy. What would need an approval is refused. To allow more, or to test the limits, use these commands.

```sh
lnk agent show --permissions
lnk agent permission add --internet.hosts api.example.com
lnk agent harness check
```

### Own Sandbox With `--no-sandbox`

`--no-sandbox` turns Link's sandbox off and DeepSeek's on, until a start with `--sandbox`. Commands and file tools then write only in your files folder and temporary folders. They can still read what you can read and reach any host. Linux needs `bwrap` or Landlock, or every command is refused.

```sh
lnk agent start --no-sandbox
lnk agent start --sandbox
```

### Telemetry and Web Search

Link turns off everything DeepSeek Harness would send DeepSeek, including session logs and feedback. Its web search goes through DeepSeek's API, so search is off too. Its `web_fetch` still works.

## Bring an Existing Install

Migration copies your `~/.dsh`, and the `~/.agents` folder it shares with other agents, into Link, after you review a plan. The original stays. To go back out, you need `dsh` installed and no `~/.dsh`.

```sh
lnk agent migrate --from deepseek
lnk agent migrate --to deepseek
```

### Keys From Your Install

Keys in `~/.dsh/.credentials.yaml` or `.env` become Link secrets and are removed from the copy; a sign-in in that store stays in the copy. A key Link doesn't know where to send stays in your original, so keep that until you [add the key](../../../../../../../../modules/security/secret/docs/config/secrets/README.md#grant-access-to-a-secret).

### Scheduled Tasks From `dsh web`

Tasks become Link schedules that answer to you: once, every so often, or at times cron can say. The plan names each one Link can't keep, such as every second day, after a count, or with its own preset or folder. Those stay in the copy, idle under Link, and run again after a move back. An unreadable store is named too.

### Files That Stay Put

A home set with `DSH_HOME` elsewhere, files outside `~/.dsh` that your settings name (such as an MCP server's script), and each project's `.dsh` and `.agents` folders aren't copied.

## Switch Away

Set another harness to switch back. Your conversations, instructions and the skills DeepSeek made come along; it keeps no memory of its own, and reaches Link Memory as a tool. Delete removes the install and the settings, memory and conversations Link keeps for DeepSeek Harness, and stops the agent if DeepSeek Harness runs it.

```sh
lnk agent harness set link
lnk agent harness show --harness deepseek
lnk agent harness delete --harness deepseek
```

### What Stays Behind

The switch names each log it couldn't read and how many records stayed. A skill's text files and scripts come along; pictures, fonts and other non-text files stay in DeepSeek's folder for you to copy. DeepSeek's own files are never changed.

### Conversations Coming In

DeepSeek can't rebuild another harness's sessions. Link keeps the whole history and gives DeepSeek a limited part with your next message. If required intent, corrections or memory don't fit, continuing is refused and the archive is kept. Past tool calls never run again.

## Move to Another Machine

[`lnk agent move`](../../../../../../../../modules/agents/agent/docs/agents/move/README.md#move-your-agent-to-the-cloud) takes the DeepSeek Harness home and your files folder to a box or cloud, and installs DeepSeek Harness there. A cloud bills you for the box. Anything outside those two folders stays.

```sh
lnk agent move aws
lnk agent move here
```

## Join a Team

A Link Harness agent on the same team can hand DeepSeek Harness work and bring the answer back to your chat. [Create a Team](../../../../../../../../modules/agents/agent/docs/agents/team/README.md) explains teams.

```sh
lnk agent create work --harness deepseek
lnk agent team create research --with link-up --with work --lead link-up --write .
```

## Check on Your Agent

See that your agent answers, and read its log. [Troubleshooting](troubleshooting.md) has the fix for each known error, and [Security](security.md) lists what DeepSeek Harness installs and can reach. [Decisions](decisions.md) says why Link runs DeepSeek Harness this way. For the internals, read [Runtime](more/runtime.md) and [Developing](more/developing.md).

```sh
lnk agent show
lnk agent log show --follow
```

<!-- docs-tree:start -->

## Docs

### Pages

- [Runtime](more/runtime.md): The deepseek adapter installs, configures, and runs the native harness for Link

### More

- [Developing](more/developing.md): Build and inspect the deepseek adapter from its workspace package
- [Decisions](decisions.md): Why `lnk-deepseek` runs DeepSeek Harness the way it does
- [Security](security.md): What `lnk-deepseek` installs and runs, beyond what Link's sandbox guarantees every harness
- [Troubleshooting](troubleshooting.md): What to do when DeepSeek Harness doesn't install, start or answer

<!-- docs-tree:end -->
