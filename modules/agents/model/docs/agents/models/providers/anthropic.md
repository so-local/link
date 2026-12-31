# Anthropic

Give your agent Claude, Anthropic's models, with your own Anthropic API key. Anthropic bills you, and Local Link adds no inference fee.

## Start Your Agent on Claude

Anthropic is the company that trains Claude. Its API answers a request
with a Claude model's reply, billed to your Anthropic account. Create an
API key in Anthropic's console, then start your agent with a Claude
model. The start reads the key from `ANTHROPIC_API_KEY` in the
environment you start it from, or asks you to paste it.

```sh
lnk agent start --model.default anthropic/claude-sonnet-5-6
```

### Your Anthropic API Key

No flag takes the key, since other users of this machine can see a
command line. Local Link keeps the key with your secrets, and reads
`ANTHROPIC_API_KEY` again at each start to renew it. A Claude model
takes only an Anthropic key, never another provider's. How the key is
found and kept is in
[Switch Models](../../../../../agent/docs/agents/models/agent/README.md#give-the-key).

### Default Claude Model

With an Anthropic key and no `--model.default`, every harness gets
`claude-haiku-5-5`, at $0.10 a million tokens in and $0.50 out. A
prompt past 100,000 tokens costs five times as much, so an agent fills
its window only up to there unless its specification says otherwise.
The agent specification's `[model.anthropic] default`, or its flag
`--model.anthropic.default`, names another Claude model as Anthropic
names it. The [shared default](README.md#its-default-model) explains
the price jump.

## Switch an Agent to Claude

Set a Claude model on an agent that runs another model. A running agent
restarts with the model once you say yes, and a stopped one keeps it for
its next start, which asks for the key if it has none.

```sh
lnk agent model set anthropic/claude-haiku-5-5
```

### Name a Claude Model

A Claude model's ID is `anthropic/<model>`, with Anthropic's own name
for the model, which has no slash and spells its version with dashes,
as in `anthropic/claude-sonnet-5-6`. A name with no maker, such as
`claude-sonnet-5-6`, is refused with `anthropic/claude-sonnet-5-6`
suggested, and a misspelling such as `anthropic/claude-haiku-5.5` with
`claude-haiku-5-5`, as [Model IDs](../ids.md) says. The same model through
[OpenRouter](openrouter.md) is `openrouter/anthropic/claude-haiku-5.5`,
billed by OpenRouter instead.

### See What a Claude Model Costs

Local Link includes the window, longest answer, thinking, and price of
Claude Fable, Opus, Sonnet, and Haiku, refreshed at every release.
`lnk model show` prints them for one model, and
[Model Providers](README.md#what-link-knows-of-a-model) explains the
figures and how to correct one.

```sh
lnk model show claude-haiku-5-5
```

## How Local Link Reaches Anthropic

Local Link speaks Anthropic's Messages API at `api.anthropic.com`. With
[keys on the wire](README.md#keys-on-the-wire), the agent's proxy
passes Anthropic's messages, token counts, and models list, and nothing
else of the account. Every harness Local Link starts fresh takes
Anthropic models, as [Compare Harnesses](../../../../../../../interop/agents/harnesses/docs/agents/harnesses/adapters/compare.md)
shows.

### Anthropic's Key Header

An Anthropic API key, starting `sk-ant-api03-`, goes in the
`x-api-key` header. An Anthropic OAuth token, starting `sk-ant-oat01-`,
goes in `Authorization` as a bearer token, with `oauth-2025-04-20` added
to the request's `anthropic-beta`, as Anthropic asks of one. The harness
holds a placeholder that keeps the key's prefix, which clients look at,
and the proxy puts the real key in the right header on the way out.

### Anthropic's Prompt Cache

Anthropic keeps a prompt for five minutes at 1.25 times the input price
to write, or for an hour at twice the input price. Local Link's model
client marks the system prompt and the latest message for the cache, so
the next turn reads everything before its own message cheaply. A
request's `cache` asks for a lifetime, the provider's own unasked, or
for no cache at all.

#### What Keeps the Prompt Cache

Every request of a conversation offers the same
tools and the same `tool_choice`, since a change to `tool_choice` makes
Anthropic write every message again. Link
Harness chooses the cheaper lifetime for each conversation, as its
[Decisions](../../../../../harnesses/link/docs/agents/harnesses/link/decisions.md#the-prompt-cache)
explain.
