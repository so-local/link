# Model Stand-In

`link-model-stand-in` answers as a model does, from a script declared as
data, so a test, a benchmark or a provider stood in for runs with no model
behind it.
Nothing it answers costs anything, and no request leaves the machine.

```rust
let stand_in = link_model_stand_in::StandIn::default();
let answer = stand_in.answer(&link_model_stand_in::Request::post(
    "/v1/messages",
    &serde_json::json!({"messages": [{"role": "user", "content": "Reply with exactly: ready"}]}),
));
```

## Formats

The stand-in reads the format of each request from its path. A path
ending in `/messages` is Anthropic's Messages API, `/chat/completions` is
OpenAI's Chat Completions, `/responses` is OpenAI's Responses API, and
`/api/chat` is Ollama's chat. Each answer is whole, or streamed as that
API streams when the request asks with `"stream": true`. Ollama's chat
streams unless the request says `"stream": false`.

### Around a Turn

The stand-in also answers the calls a client makes around a turn. It
lists its models at `/models` and Ollama's `/api/tags`, each with its
window, and counts tokens at Anthropic's `/messages/count_tokens`. A
Chat Completions answer's usage says it cost nothing (`"cost": 0`), the
way a router reports a cost, so a meter counting it settles at zero.

### Local Tokenizer

The local runtime routes `/tokenize` and `/v1/tokenize` take a `POST`
with `content` or `prompt` text and return `count`. The synthetic
tokenizer counts one token per four bytes of that text, including a
last partial token, and zero for empty text. A missing or nontext input
returns 400. Token counting makes no inference request.

### Beside a Turn

A voice note sent to `/audio/transcriptions` is heard as the script's
`heard`, `{bytes}` in it the note's size in bytes. With `embedding`, each
text sent to `/embeddings` is that vector. With `pulls`, Ollama's
`/api/pull` adds a model to its list and `/api/delete` removes one, a
name in `missing` answered 404, one in `cut` ending before it succeeds
and one in `failing` ending in an error. A new script puts its list back.

### Ollama's Own API

The stand-in answers Ollama's own API too: `/` says it's running, and
`/api/version`, `/api/tags`, `/api/ps` and `/api/show` describe it. A
script with `ollama` false answers none of them, as another runtime
doesn't, so a client that tells runtimes apart sees one that isn't
Ollama.

### Usage

Each answer's usage counts a token for each four bytes of its request
and five for its answer, none cached. A script's `usage` says the
tokens instead, its `input`, `output` and `cached` (or one cached in
each `cached_per`), which each format reports in its own words, as a
provider's answer would.

### Prices

A script's `usage` also says what an answer cost: `price` a prompt
token, or a `cost` reported whatever the tokens. A Chat Completions
answer reports no cost where `costs` is false, and no usage at all where
`reported` is false. The list of
models names each of the script's `priced` models after its own, with
its prices, window and longest answer as OpenRouter lists them.

## Script

A `Script` says how the stand-in answers. Its shape is declared once, in
[`types.toml`](../../../../types.toml), and a caller writes it in Rust or
reads it from TOML (`StandIn::from_toml`). A script names no server: the
same script answers in-process and over HTTP.

```toml
# script.toml
otherwise = "done"
delay_ms = 200
pieces = 3
gap_ms = 50

[[rules]]
when = "todo.txt"
tool = "write|edit"
arguments = { path = "todo.txt" }
say = "Saved."
no_tool = "I can't write files."

[fault]
kind = "status"
status = 529
count = 1
```

### What a Script Says

The stand-in reads the owner's turn: their last message, with their
messages right before it. The first answer that applies wins, in this
order.

- **Judging:** with `judge`, a request holding its `asked` anywhere, its
  instructions included, is answered `holding` when it also holds
  `holds`, else `going`.
- **Notes:** with `notes`, a turn holding its `asked` and offering its
  `tool` calls the tool with the last line the owner began with its
  `cue`, the cue left out, as its `argument`.
- **Skills:** with `skills`, a turn offered its `tool` reads the skill
  its instructions list under `listed` whose description holds one of
  the owner's words, then says `say` once it's read. A turn whose words
  no skill shares is answered `none`.
- **Cues:** with a `call`, `results` or `holds` cue in `cues`, a line
  of the owner's turn that begins with it is answered as
  [Line Cues](#line-cues) tells.
- **Turn:** with `turn`, a list of calls, a turn makes them one an
  answer, in order, the next after as many tools' results as came, each
  where a tool of its name is offered, as an agent working on files
  would. Then the rest of the script answers.
- **Rules:** the first rule whose `when` the turn holds answers it. A
  rule with a `tool` pattern calls the matching offered tool with its
  `arguments`, and each offered tool its `calls` name, in one answer
  that says `before` with them. It says `say` once the results come, or
  `no_tool` when no tool it names is offered.
- **Search:** with `search`, a turn first calls a memory search tool
  where one is offered, as an agent with memory would.
- **Recall:** "Remember the word kumquat" is answered `kumquat`, and
  "What was the word?" is answered with the last word told in the
  conversation, else `forgot`.
- **Exactly:** "Reply with exactly ready", with a colon or without, is
  answered `ready`.
- **Otherwise:** anything else is answered `otherwise`, which is `ok`
  unless the script says more. With `echo`, a pattern, the first text in
  the turn it matches is said after `otherwise`.

### Rules by Content

A rule's `pick` is a pattern the owner's turn must match, and each
group it names is an argument of every call, over `arguments`. So
`pick = "Remember: (?P<note>.+)"` calls with the note the owner gave. A
rule with `again` calls again after its results, as a model that won't
stop does. A request telling the model to call no tool, by its
`tool_choice` `none` or a last message saying "no tool can be called
now", gets no call from a rule, a cue or a search, and a rule answers it
`say`.

### Time and Faults

An answer to a request for a model's answer waits `delay_ms` before it
begins, and a streamed one sends its text in `pieces` pieces, `gap_ms`
apart. A list of models or a token count answers at once. A `fault`
meets the next `count` such requests instead. A `status` fault answers
that HTTP status, and a `hang` fault holds the request for `ms`
milliseconds, then answers.

### Answers by Number

A script's `answers` answer the requests for an answer in turn, the
first the first: each says its `say`, makes its `calls` (each with its
own `id` where given), or sends its `events`, a Chat Completions
stream's events as they are. Past the last, the rest of the script
answers. In anything it says, `{n}` is the request's number and
`{result}` the text of the conversation's last tool result, wherever it
came.

### Cue Words

A script's `cues` are words in the owner's turn that change how it's
answered, as a test of a provider's misbehavior writes them. A cue the
script doesn't declare is off, so a script with no `cues` reads every
message as words. `refuse`
answers 429 with `refusal` as its message, and `late` holds the whole
answer, `hold` its rest after its first piece. `cut` breaks the stream
off after `cut_after` pieces, `forever` never ends it, and `fill` writes
all the tokens the request allows (`max_tokens`).

### Line Cues

A script's `call`, `results` and `holds` cues each begin a line of the
owner's turn, quoted with `> ` or not. Each line `<call> <part of a
tool's name> <JSON arguments>` calls the first offered tool whose name
holds that part, one call a line, and arguments that aren't JSON are
said back. The turn after the tools' results answers `otherwise`, or
each result's text where a line says the `results` cue. A line
`<holds> <text>` is answered `holds <text>` or `lacks <text>`, as the
request's instructions hold the text or not.

### Paths No Client May Ask

A script's `forbidden` names paths no client may ask, such as a
runtime's management path. One asked is answered 404 and kept among
the stand-in's failures (`StandIn::failures`), so a test sees it.

### Slow and Broken Streams

With `slow`, a line `<slow> <seconds>` in the owner's turn, quoted with
`> ` or not, streams the answer's first piece at once and the rest that
many seconds later. With `partway`, a request whose last message ends
with it streams the answer's first piece, then an error as that API
streams one, and nothing after.

## In-Process

`StandIn::answer` turns a `Request` into an `Answer`: its status, its
content type, its body in pieces, and how long the caller waits before
it begins and between its pieces of text. A caller holding a stand-in
needs no address and no network, and keeps its own timing.
`StandIn::set` changes the script and meets its fault afresh.

## Over HTTP

`StandIn::listen` answers HTTP/1.1 on `127.0.0.1`, on the port given or
any free one for `0`, until the `Listening` it returns is dropped.
`Listening::url` is its address for a client's base URL.
`StandIn::serve` answers each request on any stream a caller hands it,
such as a TLS connection the caller accepted.

### Holding Answers

A script's `held` holds each answer over HTTP, its request kept, whole
or after its first piece of text, until the caller lets it go: all of them
(`StandIn::let_go`), the next (`StandIn::let_go_one`) or the first `n`
(`StandIn::let_go_up_to`). `StandIn::let_go_only` lets the first `n` go
and holds those after again, though all were let go before. A test orders a step while an answer is on
its way by the request it sees kept, never by a pause. Dropping the
`Listening` lets every held answer go.

## What the Stand-In Keeps

The stand-in keeps every request it's sent, oldest first: its method,
its path, its body and, over HTTP, its headers (`StandIn::asked`, and
`StandIn::inferences` for the requests asking for an answer). A test reads them to see what a
client sent. `StandIn::watch` hands each request to a caller as it
comes, before it's answered, as a caller keeping a log of its own does.
`StandIn::lean` keeps none, for a caller sending thousands
or a person's own prompts.
