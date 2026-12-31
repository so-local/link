# Switch Models

> Models Switch While Your Agent Stays

**Change what your agent thinks with, in one command.** Use a model on
your computer or a provider's, and your agent keeps its files and
connections.

## Choose a Service and Level

The [shared selector](selection.md) asks for the model service first.
[Readymade model recommendations](readymades.md) use low or medium intelligence;
you choose who serves and bills the model. An existing agent can change levels within
its selected service with `lnk agent model set medium`. Explicit exact
IDs continue to select their own route.

## Switch in One Command

Set the model you want. A running agent restarts with the model at once,
so its next answer uses it. A stopped agent saves the selection for its next start, which asks
for a hosted provider's key, or reads it from its variable, such as
`ANTHROPIC_API_KEY`.

```sh
lnk agent model set local/qwen3:8b
lnk agent model set anthropic/claude-sonnet-5-6
```

The new model replaces the saved one, and a key handed with it replaces
the key the agent kept. The agent restarts with both. The start ends with the table `lnk agent show` shows, the model
in bold. Later starts reuse the model, in whichever harness runs the agent,
until you name another. [Models](../../../../../model/docs/agents/models/README.md) helps
you choose.

## Say Who Serves It

A model's name starts with who serves it, so you always know where a
turn is sent. `set` and `start` print the full name, and Local Link sends a
model nowhere its name doesn't say.

```sh
lnk agent model set openrouter/deepseek/deepseek-v4
```

### Read the Prefixes

An ID is `[router/]maker/model`. `anthropic/` and `openai/` are those
makers' own APIs, `openrouter/` is OpenRouter followed by OpenRouter's
own name for the model, and `local/` is a model running on this
computer. A name with no maker, a maker Local Link can't reach directly,
or a prefix in other letters is refused with the spelling that says
where it goes, never sent to OpenRouter, as [Model IDs](../../../../../model/docs/agents/models/ids.md)
says.

### Name a Role

A role, such as `coding` or `default`, is one of Local Link's own model
choices, and works wherever an ID does: `lnk agent start --model.default
coding` thinks with today's coding model.

### Keep Keys with Their Provider

A model takes only its own provider's key. A key for another provider is
refused, even when it's the only one set, so `openai/gpt-6.2-sol` with
only `OPENROUTER_API_KEY` set asks for an OpenAI key rather than going to
OpenRouter. For OpenRouter's copy, name `openrouter/openai/gpt-6.2-sol`.

### Reuse a Key Already Kept

After a service is selected, `create`, `start`, and model changes reuse
its available credential: the matching variable, saved model, or first
agent in name order holding that service's key. The command says when
it reuses a credential. A key alone never selects a service. Without a
terminal, give `--model.service` or an exact `--model.default`.

## See Which Model Your Agent Uses

Use `--chat <name>` with `lnk agent model set` to change just that
conversation through the running harness. Without `--chat`, the selection
is the persistent default. `lnk agent start --model.default <id>` also selects a
model when starting the agent.

### Spell Model IDs Exactly

Model IDs are exact. A known misspelling such as `claude-haiku-5.5`
is refused with `claude-haiku-5-5` suggested. Local Link checks hosted IDs absent from
its catalogue against the provider's model list before
saving settings. If the check fails, the saved selection stays as
it was. Known IDs do not prove that your account has access to them.

### Inspect the Selection

Ask your agent's status for its model, and ask Local Link what a model
costs and which models run on this computer.

```sh
lnk agent show
lnk model show claude-haiku-5-5
lnk model list
```

`status` names the model and its provider, and `model show` says what the model
costs a million tokens, in and out. [A model Local Link doesn't know](../../../../../model/docs/agents/models/providers/README.md#what-link-knows-of-a-model) runs with
a window of 32,768 tokens until you describe it.

## Use a Model on Your Computer

Use a model running on your computer, which is free and private. On an
Apple Silicon Mac with at least 8 GB of memory, bare installation picks
a Qwen3 size for that machine. `local/qwen3` selects the installed sized
tag by its base name.

```sh
lnk model install
lnk agent start --model.default local/qwen3
```

### Choose a Model Explicitly

On Linux or an Intel Mac, bare installation offers no recommendation.
Name the tag to install, then select that installed model for the agent.
You can also name a tag on Apple Silicon. Choose a
model this computer can run; [local models](../../../../../model/docs/agents/models/local.md)
explains its hardware needs.

```sh
lnk model install qwen3
lnk agent start --model.default local/qwen3
```

### Choose a Runtime

`--model.default local/<name>` takes a name [`lnk model list`](../../../../../model/docs/agents/models/README.md#list) shows. Link Harness takes any
runtime `list` finds: Ollama, LM Studio, llama.cpp, vLLM, or Jan. A
harness from outside Local Link may take fewer, which
[Compare Harnesses](../../../../../../../interop/agents/harnesses/docs/agents/harnesses/adapters/compare.md) and its own page say.

### Watch for a Small Model

A small model may not take tools, and then the harness's tools, memory
among them, don't work with it. `start` and `status` mark a model whose name says it has fewer
than 30 billion parameters (`qwen3:8b`) with ⚠️, since it may not call its tools. To run, install and remove
models, see [On Your Computer](../../../../../model/docs/agents/models/local.md).

## A Hosted Model to Fall Back To

Give an agent a hosted model to fall back to, for a turn its own model can't
answer. The fallback runs when the model is off or sends nothing back for 60 seconds, when the
turn's prompt is past the model's window, or when the provider answers busy or
overloaded (429, or a 5xx) or that its account is out of credit, or when no host of the model keeps your [data rule](../../../../../model/docs/agents/models/recommendations/README.md#keep-prompts-private).

### Choose a Configuration

Choose one primary and fallback configuration below. The local and hosted
primaries are alternatives. Turning the fallback off is a separate change
to the agent's current configuration.

### Local Primary

Keep Qwen on this computer as the primary, with a hosted OpenRouter
model available when that local model cannot answer.

```sh
lnk agent start --model.default local/qwen3 --model.fallback_model openrouter/qwen/qwen3-32b
```

### Hosted Primary

Use Anthropic for both the primary and the fallback, with the same
provider API key.

```sh
lnk agent start --model.default anthropic/claude-opus-5-6 --model.fallback_model anthropic/claude-sonnet-5-6
```

### Turn Fallback Off

Keep the current primary and turn off the saved fallback.

```sh
lnk agent start --model.fallback=false
```

### `--model.fallback_model`

`--model.fallback_model` names a hosted model as `--model.default` does, and Local Link finds its key the same way, or reads it from `LNK_FALLBACK_CREDENTIAL`. Never put the key on the
command line, which other users of this machine can see. Local Link keeps the fallback with the agent's settings
and its key with your secrets, and both move with the agent. `lnk agent
show` shows the fallback under the model.

### Give the Fallback a Key

The fallback's key stays outside the sandbox as the model's does. The proxy holds
one key, so beside a hosted model the fallback must be the same
provider's, with the same key, or `start` refuses it. A model on this
computer can't be a fallback.

### Check Which Harnesses Fall Back

Link Harness [falls back](../../../../../harnesses/link/docs/agents/harnesses/link/customize.md#fall-back-to-a-hosted-model), one turn at a time.
A harness that can't fall back ignores the fallback, and Local Link keeps it for when a harness
that can runs the agent.

## A Provider's, with Your Key

Use a model from Anthropic, OpenAI, or OpenRouter with your own key.

### Know the Default Model

A new selection starts with a service, then resolves the recommended
level through the [shared aliases](selection.md). Direct OpenAI and
Anthropic offer one recommendation per level. OpenRouter offers makers
without picking one automatically. The model picker shows known base
input and output prices separately. A saved concrete model stays the
same on later starts, even when recommendations change.

### Give the Key

Give the key in the provider's variable (`ANTHROPIC_API_KEY`,
`OPENAI_API_KEY`, or `OPENROUTER_API_KEY`), or paste it when `lnk` asks.
Never give the key on the command line, which other users of this machine can see
while the agent starts, so no flag takes it. Local Link keeps the key with the
agent's settings, and reads the variable again at each start to renew
the key. To change the key, start your agent again with a new one.
The first start asks for a service even when only one provider's
credential is available.

### Find the Key for a Named Model

`--model.default` takes the key from the variable of the provider the
[name says](#say-who-serves-it). Otherwise it takes the key the agent keeps for that
provider, and otherwise it asks for the key on the terminal and keeps it. So
`lnk agent start --model.default anthropic/claude-sonnet-5-6` is all you need to
move from a model on your computer to Anthropic's.

### Replace a Refused Key

A provider that refuses the agent's key fails the chat with one command.
The message names whose key it was and the variable the right one goes
in, such as `ANTHROPIC_API_KEY`. The command is `lnk agent model set`
with the agent's model and its name or ID. Put the right key in that variable
and run the command where you chat. An agent that moved to a box takes the new key there too.
Local Link hands the key to the box on the input of [`lnk box run`](../../../../../../compute/box/docs/services/boxes/ssh.md#run-lnk-on-a-box), never
on a command line, and the box keeps it for the agent's model.

```sh
lnk agent model set anthropic/claude-haiku-5-5 --agent main
```

The command restarts an agent that runs as a service. Start one in a
terminal again yourself: until then its calls to the model are refused,
since a key replaced while it runs may be for another address.

#### With a Fallback of Another Provider

An agent whose fallback model has another provider may be told only that a
key was refused, since either could be the one. `lnk agent show` then shows
both models.

### Set a Key for a Local Agent

Local Link never ignores a key variable set while the agent runs a model on your computer. In a terminal, the start asks whether to switch to that
provider's default model, and otherwise says how. If more than one
variable is set and the agent has no model yet, Local Link doesn't choose
whom to bill, so unset all but the one to use.

### Keep the Key Out of Reach

Your agent never sees the key. Local Link's proxy, outside the sandbox, adds
the key on the way to the [provider](../../../../../model/docs/agents/models/providers/README.md#keep-the-key-outside-the-harness).

### Use a Gateway of Your Own

A model can be at an address of your own that speaks its provider's API,
such as a gateway for your team. Your provider's key is never sent there.
Keep the gateway's key as a secret sealed for its host, let your agent
use the secret, and name both when you set the model. For a gateway that
speaks Anthropic's API, seal it with `--header X-Api-Key` too. For one on
a port of its own, give the port in both, as `gw.example:8443`.

```sh
lnk secret create GATEWAY_KEY --internet-host gw.example
lnk secret add GATEWAY_KEY --to agent:main
lnk agent model set openai/my-model --base-url https://gw.example/v1 --secret GATEWAY_KEY
```

#### Server on Your Network

An address on your own network, such as `http://192.168.1.2:5000/v1`, is reached only once the
agent may reach that machine: `lnk agent permission add --lan.hosts 192.168.1.2`. Setting such an
address names the command when it's needed.

#### How the Secret Travels

Link's proxy reads the secret at each request and sends it to that host
alone. A secret you take back stops working at the next request. What the
agent runs can no longer use the secret, since it now goes with the
model's requests only.

#### Addresses Without a Key

Leave `--secret` out for an address that needs no key. Add `--fallback`
to set the agent's fallback there instead. The address speaks the API of
the name's first part, so a gateway for Anthropic's API is
`anthropic/<model>`, with no `/v1` on its address.

## Set its model and how hard it thinks

Your agent's [specification](../../../config/specs/agent.md) holds its
opinions of models, and Local Link reads it at every start. In this
`agent.toml`, `thinking` is `off`, `low`, `medium` or `high`, where the
model can think, `allow` lists the only models it may run, and
`[model.anthropic] default` is the model on Anthropic when you name none.

```toml
# agent.toml
schema = 1
[model]
thinking = "medium"
allow = ["anthropic/claude-haiku-5-5", "anthropic/claude-sonnet-5-6"]

[model.anthropic]
default = "claude-sonnet-5-6"
```

```sh
lnk agent start --spec agent.toml
lnk agent spec show
```

`lnk agent show` says the model your agent thinks with, beside the rest of what
the agent runs.

### Know Which Setting Wins

A provider's table beats `[model]` for that provider. `[model] default`
names who serves the model, as `--model.default` does, so it's the default of that
provider alone. A provider's table names its model as that provider
does. A start refuses a model `allow` doesn't list. Local Link's own specification
thinks `low` by default.

### List Every Model a Harness Uses

Local Link holds each request a harness makes to `allow`, so a harness's
own small model is refused until `allow` lists it. The start names each
one it leaves out, such as the one Claude Code's helpers use, and the
command that lists it. The rest of the answer goes on without that helper. A [router](../../../../../model/docs/agents/models/security.md#names-of-one-model)
such as `openrouter/auto` needs a listing of its own.

## Find More Help with Models

When a model doesn't start or answer, see
[Troubleshooting](troubleshooting.md). Every flag is in `lnk agent start --help`. [Decisions](decisions.md#which-model-does-a-new-agent-use)
says why the default is what it is.

## Understand Model Boundaries

Provider API keys stay where [Security](security.md) says, and model requests reach only what it lists. [Decisions](decisions.md) explains selection and fallback. [Troubleshooting](troubleshooting.md) helps you diagnose unavailable or incompatible models.

<!-- docs-tree:start -->

## Docs

### Pages

- [Choose An Agent's Model](selection.md): The first start asks who serves your agent's model, then which model
- [Readymade Models](readymades.md): Readymade agents recommend a model level while owners choose the service

### More

- [Decisions](decisions.md): Why an agent chooses its serving service before its model credential
- [Security](security.md): How model credentials remain outside the agent and how hosting accounts supply managed models
- [Troubleshooting](troubleshooting.md): What to do when your agent's model doesn't start, answer or remember

<!-- docs-tree:end -->
