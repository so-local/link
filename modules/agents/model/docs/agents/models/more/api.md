# Model Actions

An agent's model has one API, whatever serves it. Link Harness uses it
for inference and model discovery. An outside harness can keep its
provider's native carrier; provider requests and credentials stay in
the model bridge.

## The Grant

The proxy supplies `LNK_MODEL_URL`, including its URL secret. Append
an action to it. A request cannot supply a provider, address or key:
its proved grant selects those. Model names must be plain names and
fit the agent specification's allow list. A fallback has a separate grant and
URL, `LNK_FALLBACK_MODEL_URL`.

| Method | Action | Request | Answer |
|---|---|---|---|
| GET | `show` | Optional `?name=<name>` | [Model details](details.md) |
| GET | `list` | None | Sorted plain model names |
| POST | `chat` | `chat::Chat` | Newline-delimited `chat::Stream` events |
| POST | `embed` | `texts`, optional `name` | `vectors` |
| POST | `transcribe` | `name`, `audio` | `text` |
| POST | `count` | `text`, optional `name` | `tokens` |
| GET | `usage` | None | Requests, unmetered requests and token totals |
| POST | `context` | Optional `chat` | [Kept chats](../context.md) and one chat's parts |

`show` also includes known numeric `facts`, including answer limits,
thinking support and price, when available.

### What a Chat Takes

The types are in `link_model_contract::chat` and `api`. Unknown fields
are refused. `chat` takes a system string, messages, optional tools,
answer and window token limits, optional thinking settings, and an
optional `cache`: `{"lasts": "1h"}` asks the provider's cache to keep
the prompt that long, `"off"` asks for no cache, and leaving it out
takes the provider's own lifetime. An optional `data` asks for a
[data rule](#data-rule).

### What a Message Holds

A message has a `user` or `assistant` role, text, and optional calls,
tool answers, thinking blocks and media. Media bytes are base64, with
an explicit MIME type; they are checked before a provider sees them.
The bridge applies its known price instead of trusting a caller's.

### Data Rule

`data` says what a host may do with this prompt: `no_training`,
`zero_retention`, or `training_allowed`, as in
[your policy file](../recommendations/README.md). The stricter of it and
the owner's rule holds, so a caller tightens the rule and never loosens
it. Without `data` the owner's rule holds alone.

#### Hosts a Data Rule Reaches

OpenRouter is asked for hosts that keep the rule, and when none does,
the `refused` message names the rule. A provider that answers itself,
such as Anthropic, is asked only where its terms, or an agreement your
policy file names, keep the rule. Otherwise nothing is sent, and the
chat ends with the `data_rule` failure.

#### Rules Never Ignored

A value the bridge doesn't know is refused. A bridge from a release
without `data` refuses a request that sends it, so no caller takes a
rule for kept that wasn't.

## Streaming

A chat stream contains `text` events followed by one `answer`, or an
`error` with a closed failure kind. Its completed answer includes tool
calls, usage, thinking, and why the model stopped (`stop`), its kind of
a closed list with the provider's own word. One that stopped at a limit,
or whose stream closed early, says it's `unfinished`.

### Usage

Usage counts each kind of
token apart: the prompt past its cache (`uncached`), the cache's reads
(`cache_read`) and writes by lifetime (`cache_write`), and the answer
(`output`) apart from its thinking (`thinking`). A kind the provider
didn't report is left out, never zero.

### Thinking

Thinking is kept exactly as its
provider returned it: Anthropic's thinking blocks, OpenAI's Responses
reasoning items with their summary and encrypted content, and
OpenRouter's reasoning details. A message says who thought it
(`thought_by`, a provider and the model it was asked by), and only that
model is sent it back, on the next request of the conversation: Responses its items before what
the answer said, asking for them encrypted, and OpenRouter its details
on the answer's message.

### What Else an Answer Keeps

The answer also keeps, each where its
provider said it, what it refused with (`refusal`), the sources it cited
(`citations`), the tools its provider ran itself on its behalf, such as
a web search, a fetch or code run, with what each was asked and gave
back (`served`), the stop sequence it stopped at (`stop.sequence`), and
the service tier that served it (`tier`). Its provider's whole response,
as received, is read as it comes and none of it kept.

### Errors and Cancelling

An `error` that came after the
provider reported usage carries it as `tokens`, since the provider
bills the attempt. A truncated stream has no completed answer.
Cancelling a client request ends its provider request; no inference is
retried automatically. Unsupported operations, including token
counting where the provider exposes no tokenizer, return HTTP 501.

### What's Counted

Counts are never guessed. A chat, an embedding or a voice note counts
once it's sent, unless its provider refused it, and is unmetered when its
usage never came whole: one that failed partway counts what its provider
said it used, and is unmetered too. Usage is the calling agent's measured
lifetime total; it does not invent a daily budget or remaining tokens.

#### Counts After the Answer

An answer never waits for its count to be written. A count that can't be
written is said in the bridge's log, and the answer is given all the
same. `usage` and `context` wait for each count begun before them, so an
agent that reads its usage after an answer finds that answer in it.
Another program that reads the same counts, such as [`lnk measure`](../../../../../../tooling/measure/docs/tooling/measure/README.md#measure), can see
one a moment later.

### Failure kinds

A chat that fails names one kind, with a message in Link's own words that
says what shows or fixes it. A kind comes from the provider's status and
the few fields it documents, never from its prose alone. The
[Link Harness](../../../../../harnesses/link/docs/agents/harnesses/link/README.md)
falls back to its second model when another could answer.

#### What each kind means

`unreached` means nothing answered, such as a stopped runtime, and
`too_long` that the prompt is past the model's window. A 429 is
`rate_limited`, a 503 or 529 is `overloaded`, and any other 5xx is
`failing`. `no_credit` means the account behind the key can't pay, and
`unauthorized` that the key was refused. `model_gone` means the provider
has no such model for that key. Any other reason is `refused`.

#### Request too large

`too_large` means the request holds more bytes than the model takes at
once (413), so one with fewer images and documents may be answered. Link
Harness asks again with fewer until it is.

#### Data rule

`data_rule` means no host of the model keeps your
[data rule](../recommendations/README.md#keep-prompts-private), so
nothing was sent. Under `zero_retention`, that is so of a direct
provider whose terms let it keep your prompts, and of an address whose
terms Link has not read. The message names it, the way through
OpenRouter, and the
[agreement](../recommendations/README.md#confirm-a-zero-retention-agreement)
or [host](../recommendations/README.md#confirm-a-server-of-your-own) to confirm.
`embed`, `transcribe` and `count` are refused with the same words and
status 403.

#### Refused key

A hosted model's `unauthorized` message names whose key was refused and
the provider's variable, such as `ANTHROPIC_API_KEY`, and the one
command that hands over the right key. The command is `lnk agent model
set <model> --agent agent:<id>`, filled in with the agent's model and
ID, and words follow it, so no full stop touches what a person copies.
The message never holds a key, and its command runs as written once
the provider's variable holds the right key.

#### Out of credit

A provider that answers 402, or a 429 or 403 that it documents as a spent
account, refuses because the account its key bills can't pay. The message
names whose account it is, such as OpenRouter's, and what the owner can
do. `limited` holds what the provider says of the limit: which one, when
it works again, and whether adding credit helps. A time more than 32 days
away isn't believed. Where to add credit comes only from the endpoint's
own configuration here, never from an answer.

#### Cut short partway

An answer whose text had begun to stream, then stopped, is cut short,
never refused: its request was answered. Its kind says what stopped it:
`overloaded` when its provider failed partway, as Anthropic's
overloaded error event, `unreached` when the stream dropped, and
`too_long` when it passed the most an answer may be. Its message starts
"the answer was cut short", and no fallback answers it again, so nothing
already said is repeated. A provider's error event before any text is
`overloaded` when it says the provider is busy, as a 429 would.

#### Refused before the stream

A call refused before its stream keeps what the sandbox or bridge said,
with its status. A 429 or 503 is overloaded, and any other refusal is
refused. A 502 or 504 is unreached: the sandbox couldn't reach or start
the model module's bridge, and [`lnk mod list`](../../../../../../../docs/more/modules/guide.md#get-help) is named as the next
step.

### Why a turn failed

An outside harness passes its provider's refusal on in words of its own,
and some end the turn as if those words were an answer. So the bridge
remembers how each chat's last call came out. A route of its own, at
`LNK_MODEL_REFUSAL_URL`, answers `last?within=<milliseconds>` with what
ended the agent's work in that time. The answer is empty
when the refused chats give different reasons, or when another chat's
call ended after the first refusal, since whose it was can't be told.

### Words a refusal is known by

`known_by` holds the letters and digits each of the refusal's texts starts
with, so that whoever ran the turn can tell a harness's quote of them from a
model's answer. They're only compared, and never shown. A refusal that isn't
JSON has none.

### What else was answered

Beside the refusal, `alone` says that no other chat was answered in that
time, and `answered` that any call was, one of the refused chat's too.
The memory is the bridge's own and goes when it stops.

## Limits

Requests are at most 32 MiB. Provider answers and chat streams are
bounded at 8 MiB; discovery and small reads have tighter registry
budgets. The bridge refuses redirects and uses action-specific time
limits. Provider errors returned through these routes do not include
host addresses, paths or credentials.

## CLI and Commands

`lnk model show`, `usage`, `context`, `chat`, `embed`, `transcribe`, and `count`
use the same API at `LNK_MODEL_URL`. Request actions read typed JSON
from standard input, or `--request <file>`. A person reads each answer
as fields, and chat's text as it streams, then the rest of its answer.
With `--json` they print the JSON, chat's a stream event a line.
Each [`lnk agent model`](../../../../../agent/docs/agents/README.md#models) command uses the grant of the agent its `--agent` names.
Agent commands spell the actions `/model:<action>` and take JSON for
structured requests. The registry generates their discovery names.

### Request Inference

`lnk model chat`, `lnk model embed`, `lnk model transcribe`, and `lnk model count` submit the typed request for their action. `lnk agent model chat`, `lnk agent model embed`, `lnk agent model transcribe`, and `lnk agent model count` select a named agent’s model grant instead of requiring the caller’s model endpoint.

### Name Each Request

**Every model request an agent sends has its own ID, so a record of it
can be matched to the turn that made it.** The Link harness makes an ID
of `hr-` and 16 hex digits, such as `hr-366c74e8c7594706`, with no
words of the conversation. It sends the ID in `x-link-request` only to
an endpoint its settings say reads it (`names_requests`). The
harness keeps it on the turn's event as `request_id`, beside
`first_token_ms`, the milliseconds from sending the request to its first
piece of text. A request answered with no text has no `first_token_ms`.

### Inspect the Grant

`lnk model usage` reads measured usage, and `lnk model context` reads retained context. `lnk agent model usage`, `lnk agent model context`, `lnk agent model status`, `lnk agent model list`, and `lnk agent model show` inspect those values through the selected agent’s grant. `lnk agent model show` also names the fields Link [left out of its requests](../security.md#whats-left-out-of-a-request). Context details are explained in [Context Reporting](../context.md).

### When the Harness Holds the Key

An agent set to [hold its own key](../providers/README.md#keep-the-key-outside-the-harness) (`lnk agent secret agent`) asks its provider directly, so Local Link neither sees nor counts its calls, and those commands say so. `lnk agent secret wire` has the agent's proxy add the key, and they answer from the next call on.

### Credits by Cost Class

`lnk agent model usage` also says what the agent's costs took of its owner's
credits this period, by cost class, when the agent's models come from a
provider that charges credits. Each class, such as `models` or `storage`, is
in millionths of a credit. A model on this machine charges nothing, so its
usage has no credits.

## Owner Discovery

`lnk model list --json` prints plain names, as the route does. The owner
runtime inventory, including addresses, is `lnk model runtime list --json`;
[`lnk agent start`](../../../../../agent/docs/agents/README.md#start-your-agent) uses it. `lnk model show <name>` returns the same
`Shown` type as the route to an agent, granted a runtime. Run by its
owner, it prints the model's known facts, including their overrides, as
blocks for a person and the public `Shown` object with `--json`.
[`lnk issue create`](../../../../../../../core/cli/docs/tooling/issue.md#report-a-bug) reads that JSON for a model named in a failure.
