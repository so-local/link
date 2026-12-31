# Tools of Each Conversation

A harness calls a tool in a session of its own making, and says nothing
of whose it is. The [hub](../hub.md) tells each tool which conversation
calls it, and for whom.

## One Address for Each Conversation

The hub gives each session Link's tools at addresses of its conversation's,
`/tools/<word>/<tool>` on its own endpoint, and passes each call on to the
tool's own address. The hub ends a call's connection with its answer, since
one kept for the next call would keep an agent that [stops when
idle](../../../../../../../../../agent/docs/config/specs/agent.md#idle_after)
awake.

## Link's tools

Link's tools and memory go with each session the hub makes, resumes or
loads, as its `mcpServers`: each an MCP server over HTTP at its address
on Link's proxy. An adapter's `configure` keeps them (`Tools::keep`)
and its `serve` hands them to the hub. A harness that says it takes no
MCP server over HTTP (`mcpCapabilities.http`) is given none, and its
adapter writes Link's tools into the harness's own settings instead.

## What a call says

The hub writes a call's `_meta` from what Link said of the message being
answered: `link.local/thread`, `link.local/standing` and
`link.local/hops`, `link.local/owners` where the owner sent it, and
`link.local/number`, `link.local/from` and
`link.local/tools` where the message has them. Any `link.local/` word the
harness wrote is dropped. Between turns a call names its conversation, keeps
the last message's number, sender and tools, and stands as a stranger's.

## Calls of a Background Job

A job that a turn left running calls at the address its session was given.
So once a session has made a call, a message with other rights is answered
at a new address. Rights differ where the sender, their standing or their
tools do, or where the conversation was stopped since. The hub closes the
session and resumes it with the new address. The job keeps the old one, with
its own turn's sender, tools and number, and stands as a stranger once that
turn is over.

## Addresses Used Once

Each address is random and given to one session, once, since a job may
still call at the last. A session gets a new one each time it's begun or
taken up: after a deletion, a close that failed or a restart of the hub too.
A session that's open keeps its address as an app opens it or it's exported.

## Harnesses that can't close a session

A harness that can't close a session goes on at the address it has, and a
job left running there counts as part of the turn under way.

## Whose Address a Call Used

The hub keeps the 1,000 addresses last used. A session that made calls at one
since let go of has a new one from its next message. An address no session was given
isn't found, nor is one of before the hub started. The harness's own shell can still reach a tool's address directly
and write what it likes, so the sandbox's bridge [holds each call to its
turn](../../../../../../../../../agent/docs/agents/chat/security.md#messages-from-others)
once others talk to the agent.

## One address for the agent

A harness that takes one set of tools for all its conversations, as
Hermes and OpenClaw do, has one address of each tool in its own settings
(`Tools::addresses`). It's a signature with the endpoint's key, the same after
a restart. The hub then answers one conversation at a time,
and a call there is of the one being answered. Between turns such a call
names no conversation and stands as a stranger's. A job left running counts
as part of the turn under way.

## What passes unchanged

A tool's MCP session, its status and its answer pass as they came, each
at most 48 MiB, and an answer is passed on as it comes. A call has no
time limit of the hub's: the tool's own ends it, however long the owner
takes to allow it. When the harness hangs up, so does the hub.

## Link-owned namespace commands

Kept tool delivery also holds the agent's proved action endpoints and
names. The hub runs these owner commands through their routes before
forwarding a prompt to the native harness, and returns the typed answer
through the Agent Client Protocol (ACP).
It adds them to the harness's advertised command list. A message from
another sender cannot invoke them. Per-harness conversation commands
continue to use the native session's advertised names and aliases.
