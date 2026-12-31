# Model IDs

**A model ID is `[router/]maker/model`, lowercase and exact, so you
know who trained a model and where each turn goes.** Local Link
reads every ID in one place and sends a request nowhere its ID doesn't
say.

```sh
lnk agent model set anthropic/claude-haiku-5-5
```

## Makers

The maker is the company that trained the model, such as `anthropic`
for Claude or `openai` for GPT. With no router in front, a request goes
to the maker's own API, so `anthropic/claude-haiku-5-5` goes to
Anthropic and `openai/gpt-6.2-sol` to OpenAI. The part after the maker
is the maker's own name for the model, which has no slash.

### Makers Local Link Can't Reach Directly

Local Link reaches Anthropic and OpenAI directly. Any other maker, such
as `deepseek/deepseek-v4`, is refused, naming the routers that serve it,
such as `openrouter/deepseek/deepseek-v4`. Nothing is sent to a router
the ID doesn't name.

## Routers

A router serves other makers' models and goes first in an ID. Local
Link includes OpenRouter and a model running on this computer, and an
installed module can add a router of its own.

- `openrouter/` is [OpenRouter](providers/openrouter.md), followed by
  OpenRouter's name for the model, as in
  `openrouter/anthropic/claude-haiku-5.5`. With no maker after it, as in
  `openrouter/auto`, it's OpenRouter's own model.
- `local/` is a model [on your computer](local.md), by its runtime's
  name for it, as in `local/qwen3:8b`.
- A router a module adds, such as `link/`, is reached at the address
  its module declares, as [Model Providers](providers/README.md#a-provider-a-module-adds)
  says.

### Choosing on a Service

A picker or conversation that already has a selected service accepts that service's native model IDs. An OpenRouter selection therefore accepts `deepseek/deepseek-v4` without choosing a new service. A full ID naming a different service is refused, and changing services goes through [`lnk agent model set`](../../../../agent/docs/agents/models/agent/README.md#switch-in-one-command) with the new service's credential.

## What Is Refused

An ID is refused with the spelling that says where it goes, never
guessed at:

- A name with no maker, such as `claude-sonnet-5-6`, names
  `anthropic/claude-sonnet-5-6`, and one Local Link can't place, such
  as `qwen3:8b`, names `local/qwen3:8b`.
- A part in other letters, such as `Anthropic/claude-haiku-5-5`, names
  `anthropic/claude-haiku-5-5`.
- A part a letter or two off, such as `anthropc/`, names `anthropic/`.
- A version spelled with a dot for a maker that uses dashes, such as
  `anthropic/claude-haiku-5.5`, names `claude-haiku-5-5`.
- A router's name after a maker, such as `openai/openai/gpt-6-luna`,
  names `openrouter/openai/gpt-6-luna`.

### Models Newer Than Your Link

A model released after your Link still runs. Its ID is sent to its maker
or router as written, and Link counts its window and price as unknown
until you [describe it](providers/README.md#your-own-figures).

## Roles

A role is a name for one of Local Link's own model choices, such as
`default` or `coding`. Each names one model ID in the models module's
`models.toml`, so a new model changes one line there and every choice
made by that role moves with it. A role works wherever an ID does.

```sh
lnk agent start --model.default coding
```

### Each Role

Local Link has five pinned roles for an explicit model choice. A new agent's service and level selection follows [Model Recommendations](recommendations/README.md) instead of taking a service from an available credential.

- `default` is today's Claude Haiku.
- `coding` is today's Claude Sonnet, a model that holds a whole change
  in mind.
- `openai` is the pinned OpenAI choice.
- `openrouter` is the pinned OpenRouter choice.
- `executive` is today's Claude Sonnet for an explicit executive role.

## Retired Models

When a maker replaces a model, Local Link lists the old one in the
models module's `retired.toml` with the model that replaces it, in a
group with two releases. From the first, `since`, an agent's
specification, its team, or `--model.default` that names the old model,
sent to its maker, is read as its successor, and Local Link says so.
The file itself is never rewritten.

### After the Group Ends

From the group's second release, `until`, the old model is refused by
name, naming its successor. A retired model named through a router,
by its ID (`openrouter/anthropic/...`) or in the router's table of an
agent's specification (`[model.openrouter] default`), is refused at
once, since a router spells models its own way: name the successor as
that router names it.
