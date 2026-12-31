# Switch Harnesses

> Switch Harnesses, Keep Your Agent

**Switch the harness that runs your agent with `lnk agent harness set <harness>`.**
Your agent keeps its model, files, and connections, and you can switch back at
any time.

## Switch in One Command

`list` shows the harnesses and which one runs your agent. `set` installs the
one you name the first time, says what it downloads, and asks before it
changes anything. In a script, add `--yes`.

```sh
lnk agent harness list
lnk agent harness set hermes
lnk agent harness set link
```

### Choose a Harness

The name on the left goes after `lnk agent harness set`.

| Name to Type | Harness |
|---|---|
| Type `link` | [Link Harness](../../../../../harnesses/link/docs/agents/harnesses/link/README.md), where every agent starts |
| Type `claude` | [Claude Code](../../../../../../../interop/agents/harnesses/claude/docs/agents/harnesses/claude/README.md), Anthropic's coding agent |
| Type `codex` | [Codex](../../../../../../../interop/agents/harnesses/codex/docs/agents/harnesses/codex/README.md), OpenAI's coding agent |
| Type `hermes` | [Hermes Agent](../../../../../../../interop/agents/harnesses/hermes/docs/agents/harnesses/hermes/README.md), from Nous Research |
| Type `openclaw` | [OpenClaw](../../../../../../../interop/agents/harnesses/openclaw/docs/agents/harnesses/openclaw/README.md), a personal assistant |
| Type `deepseek` | [DeepSeek Harness](../../../../../../../interop/agents/harnesses/deepseek/docs/agents/harnesses/deepseek/README.md), an open-source agent |
| Type `mini` | [Mini Harness](../../../../../harnesses/mini/docs/agents/harnesses/more/mini/README.md), a small loop to learn from |

[Compare Harnesses](../../../../../../../interop/agents/harnesses/docs/agents/harnesses/adapters/compare.md) shows what each one can do.

### Switch the Model Too

Claude Code reaches Anthropic's models, and Codex reaches OpenAI's and
OpenRouter's. Either can use one on this machine. If the harness can't reach
your agent's model, nothing changes, and `set` names a command that switches
both.

```sh
lnk agent harness set codex --model openai/gpt-6-luna
```

## What Comes Along

Your agent keeps its model, key, files, connections, instructions, and skills.
Its conversations come along between Link Harness, Hermes, OpenClaw, and
DeepSeek. Hermes and OpenClaw schedules come too, once you agree to them in
your terminal. With `--yes` none come and none run, so to bring them later,
switch back, then away again without it.

### What Stays Behind

Before it switches, `set` lists what the new harness can't take, and a no
changes nothing. Claude Code and Codex keep their own conversations. Tool
servers you added to a harness's own settings stay with that harness, so add
them to your agent's specification instead. Whatever stays is there when you
switch back.

### Messages Sent During a Switch

Your agent goes on answering while the new harness installs, which takes
minutes for Hermes. Messages then wait until the conversations have come over.
[How a Switch Works](how-it-works.md) covers long chats and chats that split.

## Allow What a Harness Asks For

A harness that needs more than Local Link's defaults asks before your agent
switches. A harness might want the network without the filtering proxy, for
example, and it says what and why. Answer no and nothing changes.
[Permissions](harness-permissions/README.md#allow-what-a-harness-needs) lists what harnesses ask for, and how to take a grant back.

## Recover from a Failed Switch

If the new harness fails to start, your agent goes back to the old one. If
only the conversations fail to come over, messages wait. Fix what the error
names, then run the same `lnk agent harness set <harness>` again.
[Troubleshooting](troubleshooting.md) covers each error, and
[Decisions](decisions.md) says why a switch works this way.

## Remove a Harness

`show` tells you what a harness holds. `delete` removes its install, settings,
memory, and conversations, and stops the agent if it runs on that harness.
Your files folder stays. [Manage a Harness](harness/README.md) covers updates
and checks, and [Security](security.md) says what a removed harness leaves.

```sh
lnk agent harness show --harness openclaw
lnk agent harness delete --harness openclaw
```

## Add a Harness from Outside Local Link

Someone else's harness installs from its own repository, signed with its own
key. [Add it once](../../../../../../../docs/more/modules/guide.md#add-a-module-from-outside-link),
then switch to it by name. To write one, see
[the harness contract](../../../../../harnesses/portability/contract/docs/agents/harnesses/more/protocol/README.md#harness-programs-lnk-name).

```sh
lnk mod add --url https://github.com/example/lnk-example
```

<!-- docs-tree:start -->

## Docs

### Pages

- [How a Switch Works](how-it-works.md): A switch copies each conversation out of one harness and into the next
- [Manage a Harness](harness/README.md): `lnk agent harness` inspects a harness's installation, permissions, and sandbox for the selected agent
- [Harness Permissions](harness-permissions/README.md): A harness holds what it needs beyond your agent's grants for itself

### More

- [Decisions](decisions.md): Why harness selection, installation and compatibility work this way
- [Security](security.md): What a harness and its installer can reach, and what remains protected when you switch harnesses
- [Troubleshooting](troubleshooting.md): What to do when switching harnesses goes wrong, one symptom to a heading

<!-- docs-tree:end -->
