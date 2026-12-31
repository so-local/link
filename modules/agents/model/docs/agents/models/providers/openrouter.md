# OpenRouter

Give your agent any maker's model through OpenRouter, with your own OpenRouter API key. OpenRouter bills you, and Local Link adds no inference fee.

## Start Your Agent on OpenRouter

OpenRouter is a router, one account and one API in front of many
makers' models, such as Anthropic's, OpenAI's, DeepSeek's, and Qwen's.
It passes each request to the model you name and bills your OpenRouter
account. Create an API key on OpenRouter's site, then start your agent.
The start reads the key from `OPENROUTER_API_KEY` in the environment you
start it from, or asks you to paste it.

```sh
lnk agent start --model.default openrouter/anthropic/claude-haiku-5.5
```

### Your OpenRouter API Key

Local Link keeps the OpenRouter key with your secrets, reads
`OPENROUTER_API_KEY` again at each start to renew it, and takes the key
from no flag. An OpenRouter key reaches only models named through
OpenRouter, so a model named `openai/` or `anthropic/` asks for that
provider's own key.
[Switch Models](../../../../../agent/docs/agents/models/agent/README.md#give-the-key)
says how the key is found and kept.

### Default OpenRouter Model

With an OpenRouter key and no `--model.default`, every harness gets
`openrouter/anthropic/claude-haiku-5.5`, at $0.10 a million tokens in
and $0.50 out. The agent specification's `[model.openrouter] default`,
or its flag `--model.openrouter.default`, names another model as
OpenRouter names it. The [shared default](README.md#its-default-model)
covers the price past a long prompt.

## Switch an Agent to OpenRouter

Set a model through OpenRouter on an agent that runs another model. A
running agent restarts with the model once you say yes, and a stopped
one keeps the model for its next start.

```sh
lnk agent model set openrouter/auto
```

### Name a Model on OpenRouter

A model through OpenRouter is `openrouter/<maker>/<model>`, with
OpenRouter's own name for it, which spells a version with dots, as in
`openrouter/anthropic/claude-haiku-5.5`. A model goes to OpenRouter only
when its ID starts `openrouter/`: a maker Local Link reaches no other
way, such as `deepseek/deepseek-v4`, is refused with
`openrouter/deepseek/deepseek-v4` suggested, as [Model IDs](../ids.md)
says.

### OpenRouter's Own Models

A name with no maker after `openrouter/` is OpenRouter's own model.
`openrouter/auto` sends each prompt to a model OpenRouter chooses and
reports what that model cost, so Local Link knows its window, 2,000,000
tokens, and no price of its own. A name only a module provides, such as
`link`, never goes to OpenRouter, as
[Model Providers](README.md#a-name-only-a-module-provides) explains.

### OpenRouter's Model List

Local Link's figures for every model, the window, longest answer,
thinking, and price, are refreshed from OpenRouter's public models list
at every release. A model is found by OpenRouter's name for it too, so
`lnk model show` takes either name.
[Model Providers](README.md#what-link-knows-of-a-model) explains the
figures and how to correct one.

```sh
lnk model show openrouter/anthropic/claude-haiku-5.5
```

## How Local Link Reaches OpenRouter

Local Link speaks OpenRouter's OpenAI-compatible API at `openrouter.ai`,
under `/api/v1`. With [keys on the wire](README.md#keys-on-the-wire),
the agent's proxy passes chat completions, completions, responses,
embeddings, and the models list, and nothing else of the account. The
key, starting `sk-or-v1-`, goes in `Authorization` as a bearer token.

### Harnesses on OpenRouter

Every harness Local Link starts fresh takes OpenRouter models, as
[Compare Harnesses](../../../../../../../interop/agents/harnesses/docs/agents/harnesses/adapters/compare.md)
shows. A model on this computer can fall back to a hosted model on
OpenRouter, as
[Switch Models](../../../../../agent/docs/agents/models/agent/README.md#local-primary)
shows.

### What the Proxy Removes

OpenRouter's plugins, its `openrouter:` tools, its shells, and a model's
`:online` suffix reach the internet for the agent, so the proxy removes
them unless the sandbox allows server tools. It also turns off the web
search an account can have on by default. The one plugin that stays is
`pareto-router`, which only chooses a model.

### What the Proxy Refuses

The proxy refuses `openrouter/fusion`, which searches the web, and any
file given by its address. It refuses OpenRouter's presets too, in a
model's name or in the `preset` field, since a preset can bring tools of
its own. With a list of hosts, it refuses Perplexity's models, which
search the web by nature. The whole list is in
[Models and Secrets](../../../../../../security/sandbox/contract/route/docs/tooling/sandbox/more/contract/models-and-secrets.md#server-side-tools).
