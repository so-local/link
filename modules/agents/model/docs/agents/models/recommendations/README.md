# Model Recommendations

**Link offers the cheapest, the best value, and the top score model that is good enough for an agent.**
An agent names a level while you choose the service, and Link offers the few models worth choosing between with what each costs.

## Inspect the Policy

`lnk model recommendations` groups the recommendation policy commands. Show the policy as it is read, or add `--json` for structured output. The [recommendations specification](../../../config/specs/recommendations.md) describes every field.

```sh
lnk model recommendations spec show
lnk model recommendations spec show --json
```

## List Recommendations

`lnk model recommendations list` prints the level's models, cheapest first, with the cheapest, recommended, and top score rows labelled. Add `--level`, `--maker`, and `--rows` to change them, and `--json` for structured output.

```sh
lnk model recommendations list openrouter --level medium
```

### Preview a Policy

Recommendation previews read `--spec` instead of the saved policy. Field flags such as `--filter.max_price` override that file for this command, or the saved policy when no file is given. Previewing leaves the saved policy unchanged.

```sh
lnk model recommendations list anthropic --spec recommendations.toml --filter.max_price 20
```

### Every Model

`--all` lists every model that passes your policy's filters and any `--maker`, with every column, restricted ones included. A maker you name is one more filter, and lists and refuses the same as the same maker in your policy. Link's recency window applies only when you set `window_months`, and with one set, models older than it are not listed either. A model a filter removes is not listed, and `lnk model recommendations spec show` shows the filters.

```sh
lnk model recommendations list openrouter --all
```

## Choose an Agent's Model

A new agent asks for a service before asking for its model and missing credential. Give a service and level to answer the question without a terminal, and the recommended row is the answer. When a level has no model, the one line saying which level was used still prints. See [agent model selection](../../../../../agent/docs/agents/models/agent/selection.md) for the table, other models, and local runtimes.

```sh
lnk agent start --model.service openai --model.level medium
```

## Levels

A level is the highest score floor a model's score reaches. The floors are `low` at 24, `medium` at 50, `high` at 55, and `max` at 61, on the Artificial Analysis Intelligence Index, and a score under 24 is `min`. A person reviews the floors whenever the index changes.

### Three Picks

Each level offers three models. The cheapest has the lowest price, the recommended has the best score per dollar among models whose score is listed or estimated, and the top score has the highest listed score. A guessed model can only be the cheapest, except when it is the only model in its level and no listed or estimated model sits above it, where it takes all three picks. Price is input plus output, in dollars per million tokens.

### Placed Scores

A model with no listed score gets a placed one, marked with an asterisk. It is estimated when its maker has listed models at two or more prices and the model sits between them, and guessed from the four nearest priced models otherwise. Guessed levels are right about half the time, and a line under the table says so when the row Enter accepts is a guess.

## When a Level Has No Model

A level with no eligible model, or with only guessed ones, on the chosen service shows the nearest level above that has a listed or estimated one, else a lone guessed model, else the nearest level below, and says so in one line. Only a policy that leaves no model on the service recommends nothing, and then Link names the filters that removed them and the flags that choose a model instead.

## Which Models Are Eligible

A model is eligible when its price, release date, tool support, and maker are known, its license is not classified restricted, it was released within the recency window, the chosen service serves it, and the policy allows it. A model outside the window stays selectable by its exact ID. The [facts page](../more/facts.md) lists what Link holds and where each fact comes from.

## Narrow the Policy

Create `~/.lnk/safe/models/policy.toml` to remove models from every recommendation. A policy only removes models, except `zero_retention_agreements` and `pick`, which sets whether Enter accepts the `cheapest`, `recommended`, or `top` row. `not_countries` and `not_regions` remove only models whose maker's country is known to be listed, so a maker with no known country stays. Fields combine as "and", and an unknown field, a maker Link does not know, or a bad value is refused with the file's path.

```toml
# ~/.lnk/safe/models/policy.toml
schema = 1

[filter]
weights = "open"
license = "permissive"
max_price = 20.0
window_months = 12
```

### Filter Keys

Every key the `[filter]` table accepts has a subsection below, and each only removes models, except `pick` and `zero_retention_agreements`. A bad value is refused with the file, the line, and what is allowed. The [specification](../../../config/specs/recommendations.md) holds the exact types.

#### `weights`

Takes `open` or `closed`, and keeps only models whose weights are published, or only those whose are not.

#### `license`

Takes `permissive`, and keeps only models whose license Link has read as permissive.

#### `makers` and `not_makers`

Take maker keys such as `anthropic`, and keep only the models of those makers, or drop the models of those makers. A maker key unknown to Link is refused.

#### `countries` and `not_countries`

Take two-letter codes such as `US`, and keep only makers registered there, or drop them.

#### `regions` and `not_regions`

Take region names such as `Europe`, and keep only the models of makers whose country is in them, or drop those. A maker with no known country stays under the `not_` form.

#### `max_price`

Takes dollars per million tokens, input plus output, and drops models that cost more.

#### `min_score`

Takes 0 to 100, and drops models whose listed or estimated score is lower. A guessed score never counts.

#### `window_months`

Takes 1 to 60, and sets how recent a model must be, in months since its release.

#### `data` and `zero_retention_agreements`

Takes `no_training`, `zero_retention`, or `training_allowed`, and sets the [data rule](#keep-prompts-private) for hosts. `zero_retention_agreements` takes what you [confirm keeps none of your prompts](#confirm-a-zero-retention-agreement): `anthropic`, `openai`, or the host of a server of your own. It removes no model, and matters only under `zero_retention`.

#### `pick`

Takes `cheapest`, `recommended`, or `top`, and chooses the row Enter accepts and an agent that names a level is given. It removes no model, and `recommended` is the default.

## Countries and Regions

A maker's country is where its company is registered, as commonly known. A maker whose country Link does not know is matched by neither `countries` nor `regions`, and kept by `not_countries` and `not_regions`.

## Keep Prompts Private

Link refuses any host that trains on your prompts, with no setting needed. On OpenRouter, each request carries `provider.data_collection = "deny"`, whatever the program asked, so only hosts that do not train see the prompt, embeddings included.

```toml
# ~/.lnk/safe/models/policy.toml
schema = 1

[filter]
data = "zero_retention"
```

### Zero Retention

Setting `data = "zero_retention"` asks OpenRouter for hosts that keep nothing, and to keep no answer itself. Anthropic's and OpenAI's terms let them keep prompts, so Link neither recommends them nor sends them a request with your own key: a chat, an embedding, a token count, or a voice note. A model on this computer is unaffected. An address of your own (`base_url`) or a service whose terms Link has not read is refused too, until you [confirm its host](#confirm-a-server-of-your-own).

### Confirm a Zero-Retention Agreement

Anthropic and OpenAI can agree with an account to keep none of its prompts. Link cannot see that agreement, so you confirm it, and requests to that service are then sent. Each service is confirmed by its own name, and confirming one does nothing for another.

```toml
# ~/.lnk/safe/models/policy.toml
schema = 1

[filter]
data = "zero_retention"
zero_retention_agreements = ["anthropic"]
```

### Confirm a Server of Your Own

A company gateway, a server on another machine, or any other service whose terms Link has not read is confirmed by its host, as in `zero_retention_agreements = ["anthropic", "gw.example"]`. Confirming a host says two things about it: it keeps none of your prompts, and it does not train on them. Link then sends it requests, and still recommends no model for it, since it has read no terms.

#### How to Write a Host

Write the host as the refusal names it: the whole name in lower case or an IP address, with no `https://`, port, path, or `*`. It confirms that host alone, on any port, and none under it. A machine whose name has no dot is reached by its full name or IP address in `base_url`, and confirmed by that, since a bare name could be a mistyped provider.

### When No Host Passes

When no host passes, Link says so, sends nothing, and the agent's fallback model answers if its harness is Link Harness and it has one. The refusal names the ways forward: the same model through OpenRouter, or the agreement or host to confirm. Setting `data = "training_allowed"` lifts the rule. The picker and list command name the rule only if changed.

### Keys Held by the Harness

A harness that holds its provider's key itself would bypass the rule, so Link refuses to start it. For OpenRouter, that lasts until the proxy holds the key (`lnk agent secret wire`) or `data = "training_allowed"` is set. For a direct service under `zero_retention`, it lasts until you confirm the agreement, or the host of a server of your own. An address the proxy cannot carry, such as one over plain HTTP, is held the same way. A preset cannot loosen the rule.

### Requests the Rule Does Not Reach

The rule covers the model Link gives an agent, with the key Link holds for it. A harness you signed in to a provider yourself, or a program using a key you gave it as its own secret, sends its own requests, and Link does not judge them.

#### Warnings at Start

Under `zero_retention`, [`lnk agent start`](../../../../../agent/docs/agents/README.md#start-your-agent) asks the agent's harness which providers it keeps a login of its own for, and warns you of each one whose agreement you have not confirmed. The agent still starts. A start in the background also writes the warning to the log [`lnk agent log show`](../../../../../agent/docs/agents/start/log/README.md#read-the-log) prints. When Link could not tell, it says that instead.

#### Bring Requests Under the Rule

To bring those requests under the rule, sign out in the harness, then give Link the provider's key or use OpenRouter. Hermes and OpenClaw can keep such a login. Claude Code, Codex, and DeepSeek Harness send every prompt to the address Link sets, whatever they are signed in to, and Link Harness has no sign-in.

## Reasons for These Rules

The [reasoning behind these rules](../more/how-link-recommends.md), and where we are unsure of it, has its own page. No shipped rule names a maker, a country, a region, or a kind of weights. Rows are ordered by price, and no label or position depends on who made a model. A repository check reads the rules and the resolver and refuses any such name.
