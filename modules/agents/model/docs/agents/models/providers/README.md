# Model Providers

> Hosted Models With Your Own API Key

**Use Anthropic, OpenAI, OpenRouter, or a provider an installed module adds, with your own API key.** The provider
bills you and Link adds no inference fee. Keys on the wire keep the
API key outside a compatible harness.

- [Anthropic](anthropic.md)
- [OpenAI](openai.md)
- [OpenRouter](openrouter.md)

## Add your key

Start your agent and give it the provider's API key when it asks.
With the API key already in its variable, such as `ANTHROPIC_API_KEY`
in the environment you start it from, it asks for nothing.

```sh
lnk agent start --model.default anthropic/claude-sonnet-5-6
```

### Its default model

With an API key and no `--model.default`, every harness gets its
provider's default model, the provider's [role](../ids.md#roles), named on the pages for
[Anthropic](anthropic.md), [OpenAI](openai.md), and
[OpenRouter](openrouter.md). Each costs $0.10 a million tokens in and
$0.50 out. A model whose price jumps past a prompt of so many tokens
fills its window only up to there unless its specification says
[`past_price_jump`](../../../../../agent/docs/config/specs/agent.md).
Every flag is in [Switch Models](../../../../../agent/docs/agents/models/agent/README.md#a-providers-with-your-key).

## A Provider a Module Adds

An installed module can add a model provider of its own, reached at an
address the module declares and speaking another provider's API there.
The models module asks the installed modules once, through the question
`model.providers`, and keeps what they declare. You name its models
`<provider>/<id>` and give its key at the prompt.

### Its address

Its address is the one its module declares, never one a specification or
a team sets, so no setting can send its key, or another provider's,
anywhere else. The provider is always the one the model's name says,
never read from a key's prefix, and a key without the provider's declared
prefix is refused. With keys on the wire,
[the proxy adds its key](../../../../../agent/docs/agents/models/agent/security.md#secrets)
for that one host alone.

### A name only a module provides

The models module's `providers.toml` lists the names only a module
provides, such as `link`. A model named by one goes to its module's
provider, and with no installed module providing it, Link refuses it,
saying no installed module provides link models. It never sends such a
model to OpenRouter.

### Register a Provider

Add the provider's name to
[`providers.toml`](../../../../contract/src/models/providers.toml), then
implement [`model.providers`](../../../../contract/src/models/providers.rs)
in a module. Return the title, HTTPS address, supported API, and
credential prefix. The declaration types and validator
define the accepted fields and values.

## The Stand-In

**The stand-in answers a hosted provider's models on your computer, with
no key, no network and nothing spent.** Use it to run an agent through a
whole task, a test or a demonstration without paying a provider.

```sh
lnk model provider set anthropic --kind stand-in
lnk model provider set anthropic --kind hosted
```

### What It Answers

Every model the provider names answers from the stand-in, whatever its
ID, so an agent keeps `anthropic/claude-haiku-5-5` and needs no key. The
stand-in answers "Reply with exactly ready" with `ready`, repeats a word
it was told to remember, and answers anything else with `ok`. Its
behavior is the
[Model Stand-In](../../../../../../../packages/model-stand-in/docs/more/libraries/runtime/model-stand-in.md)
package's.

### What It Hears

**The stand-in hears five cues, each at the start of a line of the
owner's message, and nothing else.** A line `stand-in-call <tool> <JSON
arguments>` calls the tool. A line `stand-in-results` has it say what
those calls returned. A line `stand-in-holds <text>` has it say whether
its instructions hold the text. A line `stand-in-slow <seconds>` has it
begin its answer, then finish it that many seconds later. A line
`stand-in-status <code> <message>` has it fail with that HTTP status.
Any other line is only words.

### Where It Works

The stand-in answers the model route, so it works for every harness whose
calls go through Local Link's proxy, and for `lnk model chat`. An agent's
key is the stand-in's placeholder, which never leaves your computer.
`lnk model provider set anthropic --kind hosted` sends the provider's
models back to the provider, with your key.

## Keep the Key Outside the Harness

`lnk agent secret` says whether the harness holds its keys, or Link's
proxy adds them on the wire.

```sh
lnk agent secret wire
lnk agent secret agent
```

### Keys on the wire

With `wire`, the harness gets placeholders, and Link's proxy, which runs
outside the sandbox, adds the real model API key on the way to the provider.
It adds the real Telegram bot token on the way to Telegram the same way,
so the configured harness receives placeholders. A real API key left
in its home remains readable until removed.

### Which harnesses

Link Harness runs this way by
default, and so does every other harness whose adapter says it can,
which includes OpenClaw, Hermes Agent and DeepSeek Harness. Any other
holds its keys until you switch it. Link Harness never holds a bot
token, because Link carries its connections.

### Where it works

It works for Anthropic, OpenAI, OpenRouter, and a module's provider's API keys. With a local model
or `--network.mode host`, the setting is kept and does nothing. If a
request fails with the placeholder, `lnk agent secret agent` puts the key
back.

### A key left behind

[`lnk agent harness check`](../../../../../agent/docs/agents/harnesses/use/harness/README.md#inspect-the-sandbox) reports `LEAK` if the real key or token is
still in the harness's home. What the proxy passes and refuses is in
[Security](../../../../../agent/docs/agents/models/agent/security.md#secrets).

## What Link knows of a model

Link includes a model's window, the longest answer it writes, how it's
asked to think and what it costs, refreshed at every release for the
models OpenRouter lists. A model newer than your Link, or a figure
that's wrong, is yours to add or correct, and yours wins field by field.

```sh
lnk model show claude-sonnet-5-6
lnk model show claude-sonnet-5-6 --json
```

### Your own figures

Yours are in `~/.lnk/safe/models/facts.toml`, each model by the name it's
found by, its provider's or a router's, its figures over Link's.

```toml
# ~/.lnk/safe/models/facts.toml
schema = 1
[model."my-finetune"]
window = 65536
answer = 8192
thinking = "no"
price = { input = 0.2, output = 0.6 }
above = [{ tokens = 32000, price = { input = 0.4, output = 1.2 } }]
cache = [{ lasts = "5m", write = 1.25 }, { lasts = "1h", write = 2.0 }]

[model."claude-sonnet-5-6"]
window = 500000
```

### What Each Figure Says

`window` is the model's whole window in tokens, the answer included, and
`answer` the longest answer it writes. `thinking` is `adaptive`,
`budget`, `effort` or `no`. `price` is in dollars a million tokens:
`input` for the prompt past its cache, `output` for the answer, and
`cached` and `thinking` where the provider prices its cache's reads or
the answer's thinking apart, each left out costing as `input` and
`output`.

#### Long prompts and one corrected figure

`above` is its price past a prompt of so many tokens. `cache`
lists its provider's cache, the unasked one first. The
`claude-sonnet-5-6` table corrects one of Link's figures and keeps
the rest.

### Its provider's cache

A provider keeps a prompt it was sent for a while, so the next request
that starts the same way reads that part cheaply. Writing a prompt to the
cache costs a little more than sending it, and a provider may offer
several lifetimes at different write prices. A model's `cache` lists
them, the lifetime the provider uses unasked first, each with its write
price as a multiple of input. The pages for
[Anthropic](anthropic.md#anthropics-prompt-cache) and
[OpenAI](openai.md#openais-prompt-cache) say what their caches offer.
A model with no `cache` is never asked for a lifetime. How Link chooses
one is in Link Harness's
[Decisions](../../../../../harnesses/link/docs/agents/harnesses/link/decisions.md#the-prompt-cache).

### How a model is found

A model is found by its own name, with its maker's or a router's prefix
such as `openrouter/anthropic/claude-sonnet-5.6`, with a dated snapshot's suffix, or with
`.` for `-`. Every harness is handed the facts of its agent's model.
Why they're data and where they come from is in
[Decisions](../more/decisions.md#where-do-a-models-figures-come-from).

## Contribute Here

Support another model router through the
[provider declaration interface](#register-a-provider). A router
speaking an existing API can reuse the model routes. A new API needs
support in the model bridge and its shared routing contract.

<!-- docs-tree:start -->

## Docs

- [Anthropic](anthropic.md): Give your agent Claude, Anthropic's models, with your own Anthropic API key
- [OpenAI](openai.md): Give your agent OpenAI's GPT models, with your own OpenAI API key
- [OpenRouter](openrouter.md): Give your agent any maker's model through OpenRouter, with your own OpenRouter API key

<!-- docs-tree:end -->
