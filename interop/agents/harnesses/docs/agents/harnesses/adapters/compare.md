# Compare Harnesses

**Start with Link Harness unless you already like another.** Your agent's files,
tools, and connections stay the same on every harness, and
[switching](../../../../../../../modules/agents/agent/docs/agents/harnesses/use/README.md)
takes one command. This page shows where they differ.

## Choose for Your Work

Find what you're doing in this table, and start with the harness beside it.

| Your Situation | Harness |
|---|---|
| Your first agent, or a personal one | [Link Harness](../../../../../../../modules/agents/harnesses/link/docs/agents/harnesses/link/README.md) |
| Coding, with an Anthropic model | [Claude Code](../../../../claude/docs/agents/harnesses/claude/README.md) |
| Coding, with an OpenAI model | [Codex](../../../../codex/docs/agents/harnesses/codex/README.md) |
| Coding, with a model from any provider | [DeepSeek Harness](../../../../deepseek/docs/agents/harnesses/deepseek/README.md) |
| You already use Hermes, or want its skills | [Hermes Agent](../../../../hermes/docs/agents/harnesses/hermes/README.md) |
| You already use OpenClaw | [OpenClaw](../../../../openclaw/docs/agents/harnesses/openclaw/README.md) |
| Learning how a harness works | [Mini Harness](../../../../../../../modules/agents/harnesses/mini/docs/agents/harnesses/more/mini/README.md) |

### Try One Without Switching

Create a second agent on the harness you're curious about, and leave your
first one as it is.

```sh
lnk agent create work --harness hermes
```

### Compare Speed and Memory

[Harness Benchmarks](../../../../../../../modules/agents/harnesses/link/docs/agents/harnesses/link/benchmarks.md)
measures how fast each one starts and how much memory it uses. Nothing there
or here measures which gives better answers.

## Models Each Harness Can Use

A hosted model needs a key from the provider named here.

| Harness | Hosted model routes | Local model interface |
|---|---|---|
| Link Harness | Anthropic, OpenAI, OpenRouter | Any runtime Link supports |
| Mini | Anthropic, OpenAI, OpenRouter | Any runtime Link supports |
| Hermes | Anthropic, OpenAI, OpenRouter | Any runtime Link supports |
| OpenClaw | Anthropic, OpenAI, OpenRouter | Ollama |
| DeepSeek | Anthropic, OpenAI, OpenRouter | Any runtime Link supports |
| Claude Code | Anthropic | A runtime that answers Anthropic's API, such as Ollama |
| Codex | OpenAI, OpenRouter | A runtime that answers the Responses API |

## Send Pictures and Files

What an agent can read of a message depends on its harness. The chat says what was left out before the answer. A text file reaches the five adapters' models as its text, up to 200 KB.

| Harness | Pictures | Text files | PDFs | Voice notes |
|---|---|---|---|---|
| Link Harness | With a hosted model | Yes | With a hosted model | Yes |
| Mini | No | No | No | No |
| Hermes | Yes | Yes | No | No |
| OpenClaw | Up to 2 MB, with Anthropic, OpenAI, or Google | Yes | No | No |
| DeepSeek | With Anthropic, OpenAI, or Google | Yes | No | No |
| Claude Code | Yes | Yes | No | No |
| Codex | Yes | Yes | No | No |

## Bring an Agent You Already Have

[Migrate Your Agent](../../../../../../../modules/agents/agent/docs/agents/migrate/README.md) copies an existing
install and runs it under Local Link, on the same harness.

| Harness | Into Local Link | Out of Local Link |
|---|---|---|
| Link Harness | Not a migration source | Not a migration destination |
| Mini | Not a migration source | Not a migration destination |
| Hermes | Supported, including profiles | Supported, as a new profile beside existing ones |
| OpenClaw | Supported, including agents | Supported where OpenClaw isn't installed |
| DeepSeek | Supported | Supported with `dsh` installed and no `~/.dsh` |
| Claude Code | Not a migration source | Not a migration destination |
| Codex | Not a migration source | Not a migration destination |

## Conversations When You Switch

Conversations come along between four harnesses and Mini. Claude Code and
Codex keep theirs, and have them again when you switch back.

| Destination | How imported conversations continue |
|---|---|
| Link Harness | Supported content becomes native history |
| Mini | User and assistant text becomes native history |
| Hermes | Supported content becomes native sessions |
| OpenClaw | Retained archive and bounded context |
| DeepSeek | Retained archive and bounded context |
| Claude Code | Conversations stay behind, named |
| Codex | Conversations stay behind, named |

### Native History

Link Harness and Hermes retain exact imported updates separately from the native records they can use. Text, completed tool calls, and supported media can become native history. Thinking and other unsupported content remain archival, with omissions named. Mini's portable import and export carry user and assistant text, while its own saved conversations retain richer tool and provider state.

### Bounded Continuation

OpenClaw and DeepSeek retain complete portable history beside their native sessions and supply selected historical context with the next prompt. They preserve native bindings for a return rather than reconstructing foreign native sessions. A conversation too long for the context budget goes on without the user's oldest messages, which the chat says and the archive keeps. Historical tool calls never execute during import.

## Instructions, Skills, and Memory

Your agent's own instructions and skills go to every harness. This is about
what a harness made for itself.

| Harness | Instructions, skills, and native memory |
|---|---|
| Link Harness | Shared agent configuration and Link Memory |
| Mini | Home instruction file, no native memory mapping |
| Hermes | Adapter exports and imports supported resources |
| OpenClaw | Adapter exports and imports supported resources |
| DeepSeek | Instructions and skills both ways, no native memory |
| Claude Code | Instructions out of its `CLAUDE.md`, no native memory |
| Codex | Instructions out of its `AGENTS.md`, no native memory |

### Tools and Settings

Link supplies the tools declared in the agent's specification, including memory, through the adapter. Hermes can export and import its own MCP server definitions. OpenClaw exports its own definitions but does not import them. The switch names harness-local servers that stay behind. Defining a server in one harness's settings does not add it to the agent's shared specification, and session settings support does not imply copying all native configuration.

### Tools That Need the Conversation

Browser, Scheduler, Notepad, and background commands belong to the chat that
called them. They work in every chat on every harness. Once other people talk
to your agent, the subagents of Hermes and OpenClaw can't use them, so ask for
that work in the chat itself. [Decisions](decisions.md#which-chat-does-a-tool-call-belong-to)
explains why.
