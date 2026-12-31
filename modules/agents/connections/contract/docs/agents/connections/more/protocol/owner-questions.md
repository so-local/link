# Owner Questions

A connection tells Link which of its chats are the owner's own, so the
agent's bridge can ask the owner there what only they can answer. The
owner's reply with the question's code is caught before the agent.

## `lnk-<connection> owner`

A connection with chats Link can ask the owner on (`lnk-telegram`,
`lnk-slack`, `lnk-discord`, `lnk-signal`) answers `owner`. It reads the
`Bridge` as one JSON line on stdin, as `bridge` does, and prints a JSON
array of the owner's direct chats, each as its thread names it after the
connection: `telegram:42`'s `42`.

### Which chats they are

Telegram's are each allowed user's own chat with the bot, whose id is
theirs, and Signal's each allowed number's, its digits. Slack's and
Discord's are the owner's direct conversation with the bot,
`dm_channel`, which `connect` saves; one connected before Link kept it
has none until it's connected again.

### A connection without it

A connection that doesn't answer `owner`, or names no chat, is asked on
by none: the owner answers its agent's questions another way, such as a
dialog or [`lnk sandbox answer`](../../../../../../../../security/sandbox/docs/tooling/sandbox/tools/questions/README.md#answer-what-a-sandbox-asks).

## A reply that answers

Every owner's message a bridge carries passes one function of the
contract (`link_connection_contract::questions::caught`) before it
reaches the harness. A recorded code targets its immutable question on its authorized owner chat. Code alone answers only confirmation. Text and choice replies use code-prefixed content. Sets accept item directives or overall clarification. Invalid targeted input receives a validation notice. Ordinary conversation remains separate. A positive permission response reports that source checks and application are still pending.

### While a turn is under way

The same function records each owner's turn on its chat while the
harness answers it, so the agent's bridge asks that turn's questions
where the owner is. A message joining a running turn is caught first,
so a code typed while the turn waits for its answer never steers it.

### A Question's Markdown

`questions::markdown` writes every question a connection is sent: the question in a code block whose fence is longer than any run of backticks inside, then Link's own words on how to answer. When it takes several messages, `rich::pieces` closes and opens the block again and writes outside it which part each is. `questions::fake` gives a connection's tests a question holding every kind of markup, and checks that nothing of it is lost and every part says so.

### Targeted Platform Replies

Telegram, Slack and Discord record the platform IDs returned by question delivery. An authenticated owner reply to one of those messages submits to that question before the thread queue. Replies in a different chat or from a different agent route have no authority. Signal and CLI retain explicit code targeting. Delivery receipts contain platform message IDs rather than an inferred success from sending text.

### Agent Identity

A question bound to runtime work follows the agent's stable identity when its display name changes. Reusing that name for another agent cannot route an answer to the previous agent's question. Its original requester and immutable review remain attached to the question.

## What the Owner Stops

The connection does an owner's `/stop` and `/work` commands itself, in its own program, before it reads that chat's next message. The [command list](../../../../../../../harnesses/link/docs/agents/harnesses/link/commands/chats.md#control-work) says what each one does.

### A Message's Number

Each message takes a number as the connection receives it, before it waits for a turn. The number says whether the message came before or after a stop, however late the harness reads it. A message goes to the harness with its number and with what holds in its chat, read as it's handed over. A message whose number couldn't be read goes on without one, and the log says so.

### The Steps of a Stop

A stop is four steps in order. The connection saves the change in the agent's [stop files](../../../../../../../../../packages/interactions/docs/more/libraries/interactions/interactions/stops.md), ends the open questions of that conversation, waits up to two seconds for a call that is halfway to being handed over, and tells the harness with `_link/stops`. The harness is never sent the words `/stop`.

### A Stop with Nothing to End

`/stop` answers "Nothing to stop" when the chat had no turn, no goal, no open question, and no message that waited. The harness's answer to `_link/stops` says whether it had any of them, as `idle`. The connection adds the questions and messages that it keeps itself. When either had something, the reply is "Stopped". An agent that is down can't say, so the reply is "Stopped", and that the agent isn't running.

### When a Step Fails

The owner reads what happened and nothing more. A stop that couldn't be saved still ends the turn, and the reply says that a restart may start it again. Until it's saved, no tool call of a new message goes out in any chat. The connection saves it before the agent's next message gets its number, whichever chat that comes from. When the harness doesn't answer, the reply says that it may still write and names [`lnk agent stop --agent work`](../../../../../../../agent/docs/agents/harnesses/use/how-it-works.md#one-running-in-a-terminal), which stops all of it.

### Messages That Wait

A message for a paused or archived chat waits, and the owner is told what holds it. A harness that keeps the message in its own log starts it after `/work resume`. For every other harness the connection keeps the message in its [file](waiting.md#messages-in-a-paused-conversation) across restarts, and hands it over as soon as nothing holds it.

### Deleting a Chat

A connection hands nothing over for a chat that is being deleted. The harness erases the chat, the connection notes that it's gone, and the message that waited is handed over next. A deletion cut short is finished as the agent's bridge starts, or as the chat's next message comes.

### Agents without Stop Files

A connection that isn't told which agent it carries, or where that agent's files are, keeps no stops. A command sent there goes to the harness as the text it is.
