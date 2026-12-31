# Choose An Agent's Model

**The first start asks who serves your agent's model, then which model.** You
can answer both in the command instead, and change either one later.

## Answer the Questions

First choose a service: Anthropic, OpenAI, OpenRouter, one you added, or
your own computer. Local Link never picks a service for you, even when it
finds a key. Then choose from a short table of models, cheapest first.

```text
Which model would you like to use?
     model          maker      price/M  score
  1  Gemini Helium  Google     $9       55     cheapest, recommended
  2  GPT-6.2 Sol    OpenAI     $12      54*
  3  Gemini 4 Neon  Google     $18      59     top score
  4  Show every model   2 more
Pick one, or Enter for 1:
```

### Read the Table

The price is per million tokens, and a higher score means a more capable
model. An asterisk marks a score Local Link placed itself, because the
benchmark doesn't list that model. Press Enter for the recommended one, or
choose "Show every model" to see the rest or type a model's ID.
[Model Recommendations](../../../../../model/docs/agents/models/recommendations/README.md)
explains how the table is made and how to set limits of your own, such as
open weights only.

### Use a Model on Your Computer

"On this computer" lists each model with the program that runs it. If you
have none, it offers to install one with Ollama or connect a server you
already run. These models need no key, and Local Link recommends none of them.

## Answer in the Command

Name an exact model, or name a service and let Local Link recommend one.
In a script, one of these is required, because there's nobody to ask and
`--yes` doesn't choose for you.

```sh
lnk agent start --model.default anthropic/claude-sonnet-5-6
lnk agent start --model.service openrouter --model.level medium
```

### Choose a Level

A level says how capable the model should be: `min`, `low`, `medium`,
`high`, or `max`. Local Link recommends the best value at that level or
above, and uses `low` unless you or the agent's maker say otherwise. When a
service has nothing at your level, it shows the next level up and says so.

### Keep to One Maker

OpenRouter serves models from many makers. `--model.maker` keeps the choice
to one of them, and an unknown maker is refused by name.

```sh
lnk agent start --model.service openrouter --model.maker google
```

## Know What Wins

The model you name in a command always wins, then a service, maker, or level
you name there. With none of them, your agent keeps the model it has.
New recommendations never change a model you already chose.

### Set the Model in a Specification

An agent you share can recommend a level and leave the service to whoever
starts it. Name an exact model with `default` instead when the agent needs
that one.

```toml
schema = 1

[model]
level = "medium"
```

## Teams, Shared Agents, and Boxes

A team asks for one service and one key, then chooses a model for each
member's level. An agent someone shared asks for your own service and key,
since an archive never holds a key. An agent you make on a box asks the same
questions there. Without a terminal, name the service in the command.

## When a Service Can't Be Reached

Local Link checks your choice with the service. If the check fails, it says
why and keeps the model your agent had. It never switches you to another
model, maker, or service. Run the command again, or name another model.
