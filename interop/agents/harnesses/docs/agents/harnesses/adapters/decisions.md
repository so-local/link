# Decisions

Why Link integrates third-party harnesses through shared contracts while keeping their native differences in adapters.

## Why focus on personal agents?

Personal agents need ongoing conversations, reusable skills, memory, schedules, and messaging connections. Hermes is the preferred third-party personal harness and first target for shared integration work, followed by OpenClaw. Their adapters map these native resources into Link's management and transfer model. DeepSeek has a narrower mapping centered on portable history and bounded continuation.

## Why keep an adapter for a harness that speaks the protocol?

The Agent Protocol supplies common conversation and portable-state operations. A harness still has its own installation, configuration, processes, native stores, and release behavior. Its adapter joins those responsibilities to Link's lifecycle. Direct protocol support reduces translation, while native differences stay with the integration that understands them.

## Why do transfer capabilities differ?

Harnesses expose and restore different native resources. Hermes can write imported conversation content through its session database, while OpenClaw's gateway cannot reconstruct foreign sessions. The shared hub can retain a portable archive and supply bounded continuation where native import is unavailable. Declaring those capabilities separately preserves useful control without claiming an unsupported state transfer.

## Why invite more adapters?

The goal is useful management, reasonable defaults, and clearly described transfer capabilities. A contributor can add a harness or improve an existing adapter through the same contract and conformance kit. Harness creators can expose supported state through the Agent Protocol directly. Each contribution remains useful on its own, and its declarations tell users what they can rely on.

## Which chat does a tool call belong to?

A tool such as Browser or Scheduler must know which conversation called it, so one person's chat never uses another's pages or schedules. Local Link names the conversation on every harness, and refuses a call it can't place.

### One Conversation at a Time

Hermes and OpenClaw take one set of tools for all their conversations, so Local Link has each answer one conversation at a time. A message in another chat, a schedule, or a subagent waits until the answer before it is done. Claude Code, Codex, and DeepSeek have tools of each conversation's own.

### Work Left From an Earlier Answer

A subagent or a command that Hermes or OpenClaw started may go on after its answer. Once anyone but you talks to the agent, Local Link gives a tool call a conversation only when the harness says that the message being answered makes that call. Any other call names no conversation, so the tools above refuse it. Ask for the result before the answer ends, or use a subagent of Local Link's own.

### Subagents of Hermes and OpenClaw

Hermes and OpenClaw never tell Local Link of the calls their own subagents make, even while the answer is still running. So once anyone but you talks to the agent, such a subagent can't use the tools above, and the chat itself can. Have the agent make the call in the chat, or use a subagent of Local Link's own.

### Work Claude Code Leaves in a Group

Claude Code may go on with a subagent in the background after its answer. In a chat where anyone but you writes, Local Link gives a call your standing only when the message being answered makes that call, itself or through a subagent it started. Any other call there counts as a stranger's, so it reaches only what a stranger may. A chat that only you write in works as before.

### In a Terminal

A harness you run yourself with [`lnk agent harness run`](../../../../../../../modules/agents/agent/docs/agents/harnesses/use/harness/README.md#inspect-the-sandbox) has Link's tools on Hermes and OpenClaw only while the agent runs, and a call from there names no conversation.
