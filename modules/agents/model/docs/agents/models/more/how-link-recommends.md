# How Models Are Picked

**Link offers the cheapest, the best value, and the top score model that is good enough for an agent.**
This page says why we chose that, what we hold to, and the places where a better argument could be made.

## Opinionated Choice

We try hard not to make opinionated decisions. Where we can, we carry the opinion in a TOML file you can change, and Link itself stays neutral. Choosing which models to put first is one place we could not avoid choosing. Whatever order we pick favors someone. We're sorry about that. We made the choice as small and as visible as we could, and wrote down where we are unsure.

## What We Hold To

These are the rules we do not bend.

- **Score sets the level, price sets the pick.** A model's level is the highest score floor it reaches, and each level offers the cheapest model, the best score per dollar, and the top score. Price is the one fact every service publishes, and a model with no score gets one placed from it.
- **No maker is preferred.** No shipped rule names a maker, a country, a region, or a kind of weights, and rows are ordered by price. A check refuses a rule that does. Filtering by any of them is yours to do in the [policy file](../recommendations/README.md#narrow-the-policy).
- **Outside data is never required.** Scores, maker countries, and licenses are optional. A missing one shows blank and never hides a model, so missing data cannot favor a maker.
- **A restricted license excludes a model.** A model known to carry terms that limit commercial use is never recommended. An unknown license does not exclude one.
- **Recent models only.** Older models usually cost more for the same ability, so a model released inside the recency window, six months unless you change it, is the one we offer first.
- **Your prompts are not trained on.** Link refuses hosts that train on prompts by default. `data = "zero_retention"` in the policy file narrows that to hosts that keep nothing, or that you [confirm an agreement](../recommendations/README.md#confirm-a-zero-retention-agreement) with, and `data = "training_allowed"` lifts it. This is about how a host treats your data and never about who made the model.
- **Tool support is required.** An agent cannot run on a model that cannot call tools.
- **Show little.** Six rows, three labels, no explanations. The full view shows every model your filters leave, with every column.

## Why Scores Set Levels

A score is one third party's measure of general reasoning, and not of any particular agent's work. We use it because it compares across makers and a price does not: a model can be priced well under what it can do. Listing every model with all three picks keeps the score from hiding anything.

## Why These Floors

The floors come from one index and were fitted so that the Anthropic and OpenAI tiers landed where their makers name them. The `low` floor equals Luna's score and `max` equals GPT-6.3 Astra's, and newer models can outgrow their tier's level: Claude Sonnet 5.6 is `high`, and Claude Opus 5.6 is `max`. We chose the built-in numbers against named makers' models, even though no rule names a maker. No gap in the scores sits at a floor, and a cut of a continuous scale can always be argued with. The floors move only when a person reviews them.

## Where We Are Not Confident

Each item names the choice and the better argument against it.

- **The floors.** A different cut is easy to defend, and every floor comes from one index at one time.
- **Placed scores.** A model with no listed score is placed from its price, and a guessed level is right about half the time. A guess can only be the cheapest pick, except when it is the only model in its level and no listed or estimated model sits above it, and then it takes all three.
- **Best value.** Score per dollar favors cheap models, and the top score pick is the answer when ability matters more than price.
- **Unknown licenses.** A recommendation you can build a product on should come with a read license. We chose not to require one, because requiring it would favor the makers whose terms we had read first. We keep reading licenses, and a person approves each reading.
- **One benchmark.** The scores come from a single index, one version at a time, at each model's highest reasoning effort. An agent that thinks less does worse than its score, and a composite across benchmarks would be better.
- **One price per model.** Hosts of an open-weights model price it up to 38 times apart, and we list one price. For an open model the price says less about capability, and we think it is low partly because open models trail the frontier. We cannot yet separate the two causes.
- **No training by default.** We chose to refuse training hosts by default, not to rank them lower, and it is a setting you can change. It removes some cheaper hosts and may leave a model with no host that passes. Link then says so and steps to the next model.
- **The six-month window.** A good older model drops out of recommendations, and a longer window would keep it. The window is yours to change.
- **Maker country.** It is where the publishing company is registered. It says nothing about where your prompt is processed.
- **Server location and quantization.** We do not hold either, so Link implies nothing about them. Both matter, and both are still to be built.

## What You Can Change

The [policy file](../recommendations/README.md#narrow-the-policy) removes models by weights, a known permissive license, maker, country, region, their exclusions, price, score, and recency. Your own facts file wins field by field over Link's. The [facts page](facts.md) says what Link holds and where each fact comes from.
