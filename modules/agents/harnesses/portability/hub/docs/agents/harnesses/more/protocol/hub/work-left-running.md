# Work Left Running

A harness may go on with work after its turn's answer, so the
[hub](../hub.md) looks at which turn each [tool call](tools.md) is of.

## Work left from an earlier turn

A harness may go on with a subagent or a command after its turn's answer.
So once anyone but the owner has had a turn, a call at the agent's own
address is the running turn's only when the harness announces that very
call on the turn's session: the same tool, with the same arguments. The
hub waits up to 2 seconds for that. Any other call is taken as one between
turns, and logged.

## Work left in one conversation

A harness with addresses of each conversation's own may leave work running
too, as Claude Code does with a subagent in the background
(`Tools::leaving_work`). In a conversation where anyone but the owner has
had a turn, the hub holds each call to the same rule. A call that isn't
the running turn's still names the conversation, and stands as a
stranger's.

## What a subagent announces

Claude Code announces a subagent's calls on its parent's session, each with
the call that started the subagent (`parentToolUseId` in its `_meta`). Such
a call is the running turn's only when that turn started the subagent.
The Agent Client Protocol (ACP) sides of Hermes and OpenClaw announce only the parent's own calls.
So their subagent's call names no conversation once anyone but the owner has had a
turn, even in the running turn. The tool's refusal says that the agent
answering the chat can call it.

## Arguments the harness mends

A harness announces what the model wrote, and may mend its types before it
calls. So a string counts as the number, boolean, null or JSON it spells,
and a value alone counts as a list of it.

## Which call an announcement is for

An announcement is good for one call, and again if the tool didn't take
it. When more calls wait than the harness announced, none has the
conversation. `others` in the hub's sessions file records that others have
had a turn, so this holds after a restart.
