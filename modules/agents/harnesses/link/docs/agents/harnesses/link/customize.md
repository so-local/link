# Customize Link Harness

**Change who your agent is, what it's told, and how long it may work.** Every
instruction is a file you can open, and every limit is a setting. To begin,
see exactly what your agent is told now.

```sh
lnk agent show --instructions --json
```

## Say Who Your Agent Is

Edit standing instructions, persona and owner information in the
agent's instructions folder, `~/Link/Agents/link-up/agent/instructions/`.
Link Harness reads the files at each message, so you can change them
without restarting it. `instruction.md` holds what it always does.

```markdown
Answer in French, in one sentence.
```

`persona.md` holds who it is.

```markdown
You are Ada: dry, warm, and never in a hurry.
```

`owner.md` holds who you are.

```markdown
Sam Okafor, a night-shift nurse in Leeds; sister Maya, cat Biscuit.
```

## What the Prompt Holds

Your agent is told what your files say, and each message carries the date and
who sent it. Local Link adds no instructions of its own, except what each tool
you turn on says about using it.

### Sections of the Prompt

With the default `source = "link"`, its prompt is made of sections:
your standing instructions first, then the rest in the order of how
often each changes, so the provider's cache holds up to the first that
changed. A section with nothing to say is left out.

1. **Base**: a file of yours, or none. Link's specification sets none.
2. **Standing**: `instructions/instruction.md`, what you tell it to do,
   as written. It changes when you edit it.
3. **Model**: yours for the model it runs on,
   `instructions/models/<maker>/<model>/instruction.md` in its files,
   the model named as OpenRouter names it. It changes when you edit it,
   or it runs another model.
4. **Tools**: what an MCP server you added says of itself as it starts
   (MCP's `instructions`), under its name. Link's own tools say nothing
   here. It changes at a start.
5. **Teams**: its place on each team it's on, its teammates, and the
   team's shared folder. It changes at a start.
6. **Repository**: in the repository it works in, each folder's
   `AGENTS.md`, else its `CLAUDE.md`, from Home up to the repository's
   root, the nearest first. It changes when one is edited.
7. **Skills**: each skill's name and what it's for, from
   `skills/<name>/SKILL.md`. It changes when one is added.
8. **Persona**: `instructions/persona.md`, who it is whatever the task:
   its name, its voice, its character. It changes when you edit it.
9. **Owner**: `instructions/owner.md`, who you are: your name, your
   work, the people in your life, how you like things. It changes when
   you edit it.
10. **Notes**: `memory/notes.md`, what it noted for itself with
    Notepad, only while it has Notepad. It changes when it notes
    something.
11. **Now**: the date, local time, connection and speaker, attached
    to each message rather than the system prompt.

### What the Tools Say

What an agent needs in order to use a tool is said by that tool, only
while it's on. File says the folders it may write and where a file for
you is. Run says the programs it may run, where a file for you is, and
how each sealed secret is called: at `$LNK_SEALED_<NAME>_URL` with the
header carrying `$<NAME>`, never straight at the host.

### Headings of Your Files

The persona and owner files are each under a short heading, `# Who you
are` and `# Your owner`. Standing instructions have none.

### Date and Time

Now is never in the prompt: each message starts with it
(`[Thursday 8 October 2026, 14:03 (UTC+02:00), on Telegram, from your
owner]`), kept with the message so it reads the same at every turn
after.

### Messages From Anyone Else

A message from anyone else says who on the line after, each of its
lines quoted (`> `) so none reads as yours: a schedule, a subagent,
another agent, or someone in a chat you shared it with, by their name
there and their connection (`(from "Alice Ng" on Slack, in a chat your
owner shared you with, not your owner:)`).

### Change or Leave Out a Section

Your [specification](../../../../../../agent/docs/config/specs/agent.md)'s
`[instructions]` says where each section comes from, Link's or a file
of yours, or leaves it out, and `[instructions.max]` how large each may
be, cutting what's past it. [`lnk agent show --instructions --json`](../../../../../../agent/docs/agents/models/agent/README.md#set-its-model-and-how-hard-it-thinks) shows each
section, where it came from and its size.

### Files of a Repository

The repository's root is the nearest folder holding `.git`: outside a
repository, or where its sandbox hides the root, Home's file alone is
read, and a file its sandbox doesn't let it read, or a link, is left
out.

### Instructions for One Model

A model's file is named as [OpenRouter](https://openrouter.ai/models)
names the model, its maker then its name:
`instructions/models/anthropic/claude-opus-5-6/instruction.md` for
`claude-opus-5-6` on Anthropic,
`instructions/models/openai/gpt-6-luna/instruction.md` on OpenAI. A
model through OpenRouter is named so already
(`openrouter/anthropic/claude-opus-5.6`), so its folder is its name
after `openrouter/`.

### Instructions for a Model on Your Computer

One on a runtime here goes under the runtime's
(`instructions/models/ollama/qwen3:8b/instruction.md`). `lnk agent show --instructions --json` says the path for the model it runs now. A turn
its [fallback](#fall-back-to-a-hosted-model) answers is sent the
fallback's file in its place. No specification key names it: the folder is the
only place.

### Instructions From an MCP Server

Link sends an agent no instructions of its own: what it's told is in
files you can edit. How one of Link's tools is used is in its calls'
descriptions, offered only while the tool is on. An MCP server you added
may send `instructions` of its own, which the prompt includes under its
name, at most 2 KB by default, while one of its calls is offered.

## Use One File as the Whole Prompt

Set `source` in the agent's [specification](../../../../../../agent/docs/config/specs/agent.md)
to use one file as its whole system prompt. Link Harness reads it at
each turn without adding sections, headings, model-specific text or
message timestamps. You control its contents and their order.

```toml
schema = 1
[instructions]
source = "instructions/instruction.md"
```

### Go Back to Sections

Edit `agent/instructions/instruction.md` and run [`lnk agent show --instructions --json`](../../../../../../agent/docs/agents/models/agent/README.md#set-its-model-and-how-hard-it-thinks).
The storage reader trims outer whitespace and reads at most 64 KB.
A missing, empty or linked file gives an empty system prompt. Set
`source = "link"` to restore the assembly, or `"none"` for no system
instructions. Tool definitions and conversation history still reach
the model in either mode.

## How Skills Reach the Model

The list is rebuilt from skill metadata at each turn, sorted by name.
It holds the names and descriptions rather than the full instructions,
so installing a skill does not put all its text into every prompt.
The model reads the chosen skill and follows its links when the task
needs them.

### Room for Skills

The default `[instructions.max] skills` allows 8 KB for the list.
Skills that do not fit are omitted whole, rather than cut mid-description,
and `lnk agent show --instructions --json` shows the section as `cut`. A skill
with missing or mismatched metadata is omitted. Its scripts run under
the same permissions as other programs.

## Limits on a Turn

A message of yours makes at most 100 rounds of calls by default, then answers
with what it has: the model is told it can call nothing more and asked
to say in words what it did and what's left, so whoever asked, you or a
teammate, always hears back. An answer cut short at the model's limit
makes none of its calls, and the model is told to make them again. If
the next answer is cut short too, the turn ends and says so. An answer in
words that's cut off, by the limit or a dropped connection, also ends the turn.

### What the Last Round Is Sent

Its tools are still offered, so the provider's cache holds for the whole
conversation, and a call it makes anyway is answered as not made. What the
model was told is kept with its answer, so every later request sends it
again where it was: what the model read never changes, which Anthropic
requires where thinking is kept.

### Rounds of a Turn You Didn't Begin

A turn someone else began, such as a webhook's or another member's of a
shared chat, makes at most 8 rounds (`[turns] others_rounds`), since you
pay for it and didn't ask. A subagent such a turn starts, or a teammate it
messages, keeps to it too. Your message joining the turn gives it your
rounds. A teammate your agent messages for you has your rounds too, and
whatever that teammate starts has 8. A teammate from another account always
has 8.

### How Long a Call May Take

A call is cancelled after 15 minutes, and the model is told. That's five
minutes to run, and ten in case the call asks you something first. The specification sets both times and the
rounds. A long program can run in the
background through [Link Run](../../../../../../tools/run-tool/docs/agents/tools/run/README.md),
which sends its completion back into the conversation.

### Order of One Round's Calls

The calls of one round run in the order the model asked. Calls side by
side that only read, such as two file reads, run at once, 16 of them by
default (`[turns] calls`). Every call is made, the rest as those end. A call that
changes something waits for the calls before it, and the calls after it
wait for it, so a list asked after a delete sees the delete. The
[decisions](decisions.md#in-what-order-do-one-rounds-calls-run)
say how a tool marks a call that only reads.

### Tools That Start Slowly

A busy tool bridge is retried within the tool's startup deadline.
Transient HTTP 503 responses do not hide a tool for five minutes;
if it remains busy, the next turn can try again. Other startup failures
retain their bounded cooldown. An operation that has started is never
repeated by this startup retry.

## Fall Back to a Hosted Model

Link Harness can use a hosted fallback for a turn its primary model
cannot answer. Configure it through [Switch Models](../../../../../../agent/docs/agents/models/agent/README.md#a-hosted-model-to-fall-back-to),
which owns model selection, API keys and provider restrictions.

```sh
lnk agent start --model.default local/qwen3 --model.fallback_model openrouter/qwen/qwen3-32b
```

### When the Fallback Answers

For one turn at a time, the fallback answers when your model's runtime
is unreachable or sends nothing back within 60 seconds, its provider
answers busy or overloaded, its account is out of credit, no host of it keeps your
[data rule](../../../../../../model/docs/agents/models/recommendations/README.md#keep-prompts-private), or its prompt still exceeds the model window after older turns
leave it. The turn's later rounds stay with
the fallback, whose model-specific instructions replace the primary
model's instructions.

### Trying Your Model Again

A model found off is left alone for 3 minutes, its turns going to the
fallback at once, and the turn after tries it again. Summaries of what
leaves the window are asked the same way.

### See Which Model Answered

Each answer says which model wrote it, and the turn's measures count it
(`link.fallbacks.off.sum`, `link.fallbacks.window.sum` in `lnk
measure`).
