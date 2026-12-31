# Link Harness

> Link Harness Is Small and Mighty

**Link Harness runs your agent from plain files you can read and change.**
It comes with Local Link, and new agents run on it unless you choose
another harness.

<!-- quickstart -->

## Switch to Link Harness

If your agent runs on another harness, switch it over. The agent keeps its
model, files, and connections, and you can switch back the same way.
[Switch Harnesses](../../../../../../agent/docs/agents/harnesses/use/README.md)
says what happens to its conversations.

```sh
lnk agent harness set link
```

## Edit the Instructions and Skills

Your agent's instructions and skills are plain files. Link Harness reads
them again at every message, so a change works at once, with no restart. To
get shorter answers, add a line to `instruction.md`.

```markdown
Answer in one or two sentences unless I ask for more.
```

### Find the Files

Each agent has a folder with its own name. Your first agent, Link Up, looks
like this. Put documents you want searched in `home/memory/`, since
`agent/memory/` holds the agent's own notes.

```text
~/Link/Agents/link-up/
  home/                 your files the agent works in
  agent/
    instructions/
      instruction.md    your standing instructions
      persona.md        who your agent is
      owner.md          who you are
    skills/<name>/SKILL.md
    memory/             the agent's own notes and index
    chats/              each conversation, a log you can read
    schedule/           scheduled jobs
~/Link/Safe/Agents/link-up/
  agent.toml            your agent's specification
  sandbox.toml          what your agent may reach
```

### Ask Your Agent to Edit the Files

Your agent can change its own instructions and skills when you ask. To keep
them yours alone, take `instructions` and `skills` out of what it may
[write](../../../../../../agent/docs/tooling/sandbox/permissions/README.md).
[Customize Link Harness](customize.md) covers every file and setting.

## See the Prompt Your Agent Gets

Link Harness shows the prompt it builds from your agent's files, tools, and
skills, so nothing your agent reads is hidden from you.

```sh
lnk agent show --instructions
```

## Command Your Agent From Any Chat

Slash messages such as `/model` and `/skills` work in the terminal and in
every messaging app. [Commands](commands/README.md) lists every
command and its familiar spellings.

## Send Images, Documents, and Voice Notes

Link Harness reads the images, documents, and voice notes a message holds, and
keeps each as a file in the conversation's folder.
[Files and Voice Notes](media/README.md) says what
each kind needs.

## Keep Conversations Your Way

Link Harness keeps every conversation in your agent's files, as a log you can
read, a smaller file, or a database.
[Conversations](conversations.md) shows how to choose and how
much of each conversation the model sees. If a chat you kept in a bucket or
database seems lost, [Chat Places](chat-place/README.md) finds it.

## Compare Link Harness

Link Harness is small and fast.
[Harness Benchmarks](benchmarks.md) compares it with Claude Code,
Codex, DeepSeek, OpenClaw, and Hermes run on their own, with every
measurement and the conditions of the run.

## Go Further

[Customize Link Harness](customize.md) covers every setting, from one-file
prompts to a backup model. When answers go missing, see
[Troubleshooting](troubleshooting.md). To connect an editor or read the
code, start with the [Agent Client Protocol](more/acp/README.md),
[Decisions](decisions.md), and [Developing](more/developing.md).

<!-- docs-tree:start -->

## Docs

### Pages

- [Customize Link Harness](customize.md): Change who your agent is, what it's told, and how long it may work
- [Agent Client Protocol](more/acp/README.md): Link Harness speaks ACP, so an ACP client can open a session on one of its conversations, prompt it, and receive the answer as it's written, with the tool calls beside it
- [Commands](commands/README.md): A command is an owner's slash message that Link Harness handles
- [Files and Voice Notes](media/README.md): Link Harness reads the images, documents and voice notes a message holds, from the Agent Client Protocol (ACP), or from any of Local Link's connections, and keeps each as a file in the conversation's folder
- [Conversations](conversations.md): Link Harness retains conversations in your agent’s files or through its storage driver
- [Chat Places](chat-place/README.md): Link Harness finds the chats your agent kept in a bucket or database, and goes on without a place that no longer answers
- [Harness Benchmarks](benchmarks.md): Link Harness uses less memory and processor time per message than Claude Code, Codex, DeepSeek, OpenClaw, and Hermes run on their own

### More

- [Developing](more/developing.md): `lnk-harness` is Link Harness, the harness a Link agent runs by default: a small router in Rust that answers you, keeps the thread, and calls the tools Link runs for it
- [Decisions](decisions.md): Why Link Harness works the way it does
- [Troubleshooting](troubleshooting.md): What to do when Link Harness doesn't answer, or answers wrong

<!-- docs-tree:end -->
