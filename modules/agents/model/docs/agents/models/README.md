# Models

> Models for Local and Hosted Inference

**Run a model on your computer for free, or use Anthropic, OpenAI, or
OpenRouter with your own API key.** You need a Mac or a Linux computer.

- [Anthropic](providers/anthropic.md)
- [OpenAI](providers/openai.md)
- [OpenRouter](providers/openrouter.md)
- [On Your Computer](local.md)

<!-- quickstart -->

## Run a Model on Your Computer

On an Apple Silicon Mac with at least 8 GB of memory, this installs a
Qwen3 size that suits your computer, and Ollama, a program that runs
models, if Ollama is missing. `install` asks before installing Ollama.

```sh
lnk model install
```

### Name a Model

On Linux, an Intel Mac, or a Mac with less than 8 GB, name the model
yourself. You can name one on Apple Silicon too. Check that your computer
has the [memory the model needs](local.md#what-it-picks).

```sh
lnk model install qwen3
```

## Choose Where a Model Runs

A model on your computer has no Link inference fee, and the runtime's
settings decide where your words go. A hosted model needs your own API
key, the provider sees your words and bills you, and Link adds no fee.

| Where | Costs | Who sees your words |
|---|---|---|
| [On your computer](local.md) | Your hardware and runtime costs | Set by the runtime |
| [Model provider](providers/README.md) | What the provider bills | The provider |
| [Model server of your own](runtime/README.md) | Nothing | Your server |

## Use a Model in Your Agent

Start your agent on a model on your computer, or on a hosted one, which
asks for the provider's API key or reads it from its variable, such as
`ANTHROPIC_API_KEY`. [Switch Models](../../../../agent/docs/agents/models/agent/README.md)
covers changing models and [falling back](../../../../agent/docs/agents/models/agent/README.md#a-hosted-model-to-fall-back-to)
to a hosted one.

```sh
lnk agent start --model.default local/qwen3
lnk agent start --model.default anthropic/claude-haiku-5-5
```

### Pick a Service and Level

The first start [asks who serves your model](../../../../agent/docs/agents/models/agent/selection.md),
then which one. [Model Recommendations](recommendations/README.md) shows
the models offered at each level, with what each costs.

### Keys Outside the Harness

[Keys on the wire](providers/README.md#keys-on-the-wire) keep your
provider's API key outside a compatible harness, and Link Harness runs
this way by default.

## List

List the models of the runtimes on this computer. Local Link finds
Ollama, LM Studio, llama.cpp, vLLM, and Jan, and any [server you add](runtime/README.md)
at its own address.

```sh
lnk model list
```

## Remove a Model

`delete` removes a model from Ollama and frees its disk space.
[`lnk mod remove model`](../../../../../../docs/more/modules/guide.md#add-or-remove-a-module)
removes the module but not Ollama or its models, and so does
[`lnk uninstall`](../../../../../../docs/more/modules/guide.md#uninstall).

```sh
lnk model delete qwen3
```

## Read a Model ID

Every model ID says who trained the model and who serves it, as
`[router/]maker/model`, and Local Link's own choices are roles.
[Model IDs](ids.md) explains both and what Local Link refuses.

## Inspect Your Agent's Model

`lnk agent model status` shows your agent's model and provider.
[Context Reporting](context.md) shows what the context is spent on.
`lnk model usage` and `lnk model context` work only inside a running
agent, and elsewhere print the commands to run instead.

```sh
lnk agent model status
```

## Where Things Live

Link keeps two small files, and your models stay in their runtime. Run
`lnk model show <model>` to see the figures Link holds for a model, such
as its window and price.

- `~/Link/Safe/Models/models.toml` holds the addresses you add.
- `~/.lnk/safe/models/facts.toml` holds model facts you write.
- Models `install` pulls are in Ollama's own folder.
- Ollama added by `install` is the official one.

### Ollama's Install Location

On macOS, the Ollama that `install` adds is in `/Applications/Ollama.app`
or `~/Applications`. On Linux, Ollama is a system service.

## Call Models From Programs

The [model actions API](more/api.md) gives agents and sandboxed programs
the same request and answer shapes, and [Model Internals](more/README.md)
covers configuration and design.

## Check Security and Fix Failures

Read about access limits and trust in [Security](security.md). Fix a failed
discovery or model request with [Troubleshooting](troubleshooting.md).

<!-- docs-tree:start -->

## Docs

### Pages

- [Model IDs](ids.md): A model ID is `[router/]maker/model`, lowercase and exact, so you know who trained a model and where each turn goes
- [Model Providers](providers/README.md): Use Anthropic, OpenAI, OpenRouter, or a provider an installed module adds, with your own API key
- [On Your Computer](local.md): Run a model through a runtime on your computer, without a Link inference fee
- [Model Runtimes](runtime/README.md): Model runtimes are the local inference servers Local Link discovers
- [Context Reporting](context.md): See what your agent's context is spent on, part by part, for every harness
- [Model Recommendations](recommendations/README.md): Link offers the cheapest, the best value, and the top score model that is good enough for an agent

### More

- [Model Internals](more/README.md): Inspect model runtime integration, stored configuration, and the shared caller boundary
- [Security](security.md): The model module limits what callers can reach through a served runtime and what discovery exposes about this machine
- [Troubleshooting](troubleshooting.md): What to do when `lnk model` finds no model, or finds more than one

<!-- docs-tree:end -->
