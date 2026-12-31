# How a Tool Call Runs

**A tool call travels from your agent's model to a program outside its
sandbox and back.** This page follows one call from the moment you add a
tool to the answer the model reads, and says in what order a turn's calls
run.

```sh
lnk agent tool add file
```

## Adding a Tool Saves a Choice

Adding a tool saves what your agent may use and starts nothing yet. For
Scheduler, Run, File, Code, Browser, Desktop, and Link MCP, `lnk agent
tool add` writes the tool's switch, `[behavior.tool.<name>] enabled`, in
the agent's settings. Web is defined once for every agent and named in
the agent's sandbox file, and Memory selects the agent's memory engine.
[Manage Tools](../../../../agent/docs/agents/tools/use/README.md) says
what each one writes and which grants it asks for.

## Starting the Agent Hands the Harness Servers

Every tool is an MCP server, a program that speaks the Model Context
Protocol (MCP): the open protocol through which a model's host lists a
server's functions and calls them. At each start, Local Link builds each
switched-on tool's command line from the tool's contract crate and
defines the tool for the agent's sandbox. The harness then reaches each
server through its sandbox's proxy, at `$LNK_TOOL_<NAME>`, while the
server runs outside every sandbox.

### Link Harness and Mini Harness

Link Harness reads each server's address from its environment, Memory,
Run, File, and Code by their own variables and every other tool by
`$LNK_TOOL_<NAME>`. A harness from another company gets Link's tools in
its own MCP settings instead, beside the tools it brings, as
[Harnesses](../../../../agent/docs/agents/harnesses/use/README.md)
describes for each one.

### Server Sessions

Link Harness keeps one session for Memory, Run, File, Code, and the
`task` and `file` namespaces across turns, since each call says which
conversation made it. Every other tool's session ends with its turn, so
one person's browser page never shows up in another person's turn. Mini
Harness opens every session when a turn starts and closes each when the
turn ends.

## Listing Tells the Model the Functions on Offer

The harness asks each server for its functions with MCP's `tools/list`,
and each of Local Link's tools answers from its own `serve` command. The
answer is a template the tool's `actions.toml` declares, filled in with
what the tool knows at runtime, such as the programs Run may start or
whether Web has a search API key. Each tool's Functions page shows
that list exactly as the model receives it.

### Description of Each Call

Link sends an agent no instructions of its own, so none of Link's tools
sends MCP `instructions`. A fact about using a call goes in its
description in `actions.toml`, filled from the agent's grants where it
differs, and advice goes in a readymade agent's `instruction.md` or a
skill. Each server's tests hold what it sends to
`packages/test-kit/tool-texts.toml`.

### Names the Model Sees

The model sees each function under its server's name, two underscores,
and the function's own name, as `file__read` or `memory__search`. Link
Harness offers the same tools in the same order every turn, so the
model provider's prompt cache holds. Link Harness leaves out a function
whose name another server already uses, and stops adding functions once
all offered tools reach 128 KB of names, descriptions, and schemas.

### Namespaces

Link Harness offers several providers' functions under one namespace.
`task` combines Run and Scheduler: `run`, `start`, `read`, `agent`,
`list`, and `stop`, with `send` for messages to retained children.
`cron` holds Scheduler's schedules: `create`, `delete`, and `list`.
`file` combines File's operations and Code's lookups. `agent` offers
`send`, and Web, Browser, Desktop, and Memory keep their own names.

#### Task Kinds

`task__list` lists runs and schedules together, and `kind` selects
`run` or `schedule`. When both providers are present, `task__stop`
requires that selector, so an ambiguous ID never stops the wrong kind of
work.

#### Provider Policies

Each call keeps its provider's confinement and current approval policy,
so a namespace grants no more access than its providers. Changing or
removing a provider takes effect on the next call, and a changed launch
starts a new namespace session.

### Server That Doesn't Answer

Link Harness waits 30 seconds for a server to start and list its
functions. A server still starting is offered as it last listed, its
calls answered as unavailable until the start finishes. A server that
fails to start is left out of turns and tried again five minutes
later, so one broken tool never holds up every message.

## Model Turns Return Tool Calls

Each round of a turn sends the model the conversation and the offered
functions. The model answers with text, with calls, or with both. Each
call names one function and gives its arguments as one JSON object, and
the harness keeps the answer in the conversation before making any call.

## Each Call Is Checked Before Running

A call passes several checks on its way, and each refusal becomes an
answer the model reads. Link Harness first refuses a call to a function
the turn doesn't offer, and arguments that aren't one JSON object. The
sandbox's bridge then checks the tool's rules, and the tool's program
holds the arguments to their declaration before its handler runs.

### Calls That Ask You First

The sandbox's bridge asks you before any call its tool's rules don't
allow, through a dialog, its terminal, a waiting question, and the
owner's chats, all at once. A call can also ask by one argument, such
as a recurring schedule's `recurring`, which its tool declares with
`x-link-asks`. [Tools and Asking](../../../../../security/sandbox/docs/tooling/sandbox/tools/README.md#asking-you)
says how each question is asked and answered.

### Waiting for an Answer

A question waits as long as the agent's `[connections] ask_wait` says,
ten minutes in Link's specification, and no answer in time is no. Link
Harness lets a call run for its own timeout plus that wait, so a call
waiting on you is never cut short before you could answer. Unanswered,
the refusal names the grant that lets the call through, and `ask_wait`.

### Questions the Agent Writes

The questions an agent writes itself are counted too. At most
`[connections] ask_waiting` of them wait at once, 100 by default, and
at most `ask_per_day` are asked in a day, 200 by default.

## Tool's Program Does the Work

The tool's program answers the call. Run and File never touch your files
themselves. Each runs the call's work in a sandbox made from the agent's
sandbox file, through [`lnk sandbox run`](../../../../../security/sandbox/docs/tooling/sandbox/README.md#sandbox).
Run starts a new sandbox for every command. File starts one sandboxed
`apply` process at a session's first call and hands it each call as a
line.

### One Session's Calls at the Server

Run and Web each take up to 16 calls of one session at once, each on a
thread of its own, and Link MCP takes up to 8. A Run or Web call past
the most waits until one ends. Code answers
every call on a thread of its own. File, Browser, Desktop, Memory, and
Scheduler read one message at a time and answer it before reading the
next, so calls sent at once still run in the order they arrived.

## Results Go Back to the Model

The harness keeps each answer in the conversation and asks the model
again with every answer of the round. Link Harness keeps at most
`[tools] answer` of a tool's text, 32 KB in Link's specification, so
one answer can't fill the window. The loop goes on until the model
answers with no call, and that answer goes to you.

### Untrusted Text

What a tool brings back from a file, a page, or a screen arrives inside
a fence that marks the text as data and never as your instructions,
since anyone may have written the text.
[Untrusted Content](../../../../../../packages/untrusted/docs/more/libraries/runtime/untrusted.md)
explains the fence.

## Calls Run in Order

Link Harness runs one round's calls in the order the model asked, and
lets calls side by side that only read run at once. A call that changes
something starts only after every call before it has ended, and the
calls after it wait for it. A model that deletes two schedules and then
lists them in one round sees the list after the deletes.

### What Counts as a Read

A function reads only when its tool lists it with MCP's `readOnlyHint`.
Local Link's tools derive the hint from the effect of the call's verb,
true for `find`, as [Tool Actions](../../../../../../packages/actions/docs/more/developing/modules/catalog/tools.md#annotations)
says. A function whose tool says nothing is taken as a change, so a
tool that never marks reads runs one call at a time.

### Answers Keep the Asked Order

Answers go back to the model in the order the model asked for them,
whatever order the calls ended in. The conversation's log keeps each
answer as it ended, and the harness pairs each answer with its call when
it builds the next prompt.

### Call Waiting on You

A call waiting for your answer holds up only the calls after it. Reads
beside it in the same group run on, but a change waits alone, so a
later call starts only once you answer or the question times out.
Meanwhile the turn still holds its conversation, and a message you send
then is handled as `[turns] busy` says.

### Limits on a Turn's Calls

Link Harness makes at most `[turns] rounds` rounds of calls, 100 in Link's
specification and 8 in a turn someone else began (`others_rounds`), then asks the model once more and tells it to call
nothing, and why, so it answers in words with what it did and what's
left. Each answer makes at most `[turns] calls` calls, 16 in Link's,
and drops the rest. A call on that last round isn't made: the
turn ends there, and its answer says so.

### Timeouts and Interruptions

A call may take `[tool.<name>] timeout`, else `[tools] timeout`, five
minutes in Link's specification, plus the wait for your answer. Past
that, or when a turn is asked to end, Link Harness sends the server
MCP's `notifications/cancelled`, and the call's answer says why. Run
kills a cancelled command's whole process group.

### Mini Harness

Mini Harness makes one call at a time, in the order the model asked,
and records each answer before it makes the next call. Mini Harness
sets no round budget and no timeout of its own, and refuses to answer a
conversation whose last calls have no answers rather than make them
again. [Mini's Tools](../../../../harnesses/mini/docs/agents/harnesses/more/mini/link/tools.md)
follows its code.

### Harnesses From Other Companies

A harness from another company decides its own order, timeouts, and
parallel calls, as its own documentation says. Local Link's part is the
same for every harness: the sandbox's bridge asks where a call asks, and
each tool's program serves a session's calls as described above.

## Work That Outlives a Turn

Some calls start work that ends after the turn does, and that work comes
back as a new message rather than as the call's answer. The call itself
answers at once with an ID, and the model can list, read, or stop the
work by that ID from a later turn.

### Background Commands

Run's `command` with `run_in_background` starts a supervisor and answers
with the command's ID. The command runs in its own sandbox for up to
`[tool.run] background_timeout`, an hour in Link's specification. When
the command ends, the agent's bridge gets a message from `run:<id>`,
which starts a turn of its own in the conversation that started the
command.

### Subagents

Scheduler's `task__agent` answers as soon as the subagent is set up.
The subagent works in a conversation of its own, as a job the agent's
bridge fires, and its answer comes back to the conversation that
started it as a message from the subagent. A subagent given `after`
starts only once each step it names has answered.

### Scheduled Messages

Scheduler's `cron__create` answers once the schedule is saved. Each time
the schedule fires, the agent's bridge sends the prompt to a
conversation of its own, and the answer goes where the schedule says.
A firing that fails is tried again later, and one past `[tool.scheduler]
firing`, 30 minutes in Link's specification, is given up.

### One Turn per Conversation

Link Harness runs one turn at a time in each conversation, holding the
conversation's lease while the turn runs. A message from a background
command, a subagent, or a schedule then arrives as any message does:
`[turns] busy` decides whether it joins the running turn, waits for its
own, or interrupts. [Conversations](../../../../harnesses/link/docs/agents/harnesses/link/conversations.md#turns-busy)
says what each choice does.
