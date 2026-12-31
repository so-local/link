# Tools

A tool is an operation the program can execute for the model. Mini connects the tool's definition, the model's request and its recorded result without adding a planner or choosing tools for the model.

## Discover Available Tools

[`Tools::open`](../../../../../../src/link/tools.rs) opens the Model Context Protocol (MCP) servers supplied by Link and reads their tool definitions. Each model-facing name includes its server name, such as `files__read`. Mini asks every server at once and leaves out one that lists nothing in 30 seconds, saying so in its log. It sorts the discovered names so differences in discovery order do not change the prompt.


## Offer a Definition

A definition describes the tool's name, purpose and argument schema. The model sees that description and can produce a structured call. The definition alone does not execute anything or grant permission to an otherwise unavailable tool.

## Limits on What a Server Offers

Mini holds what a server offers to the limits Link Harness does: 128 tools a server, a name of at most 64 characters, a schema of 64 KB and 256 KB for every tool together. A tool past them, or with a name another has, is left out and named in the log.

## Execute a Call

[`Tools::call_tool`](../../../../../../src/link/tools.rs) looks up the offered name, then sends the arguments to the server using its original tool name. The MCP operation carries the current thread metadata with the call. Link enforces the agent's permissions, and the core records the returned answer before asking the model again.


## Match the Result

After reading the MCP result, the operation returns the model's call ID with the tool's text and failure flag. This is the value that `run_turn` places in the conversation's `answers` field. Mini's tool bridge returns text results and leaves media parts empty. A text or an error longer than `[tools] answer` in the agent's specification is cut there, and says how much is missing.


## Report a Failure

An unavailable tool, a transport error or an MCP error becomes a failed tool answer. The model sees that failure and can explain it or make a different request. A model or storage failure ends the turn instead. A call that takes longer than `[tools] timeout`, with the time you have to approve it beside that, fails the same way. Mini never retries a tool call automatically.

## Close the Turn

Tool sessions close after the loop finishes or fails. The conversation keeps the calls and results, while endpoint addresses and session credentials stay outside the model-facing transcript.

<!-- docs-tree:start -->

## Docs

<!-- docs-tree:end -->
