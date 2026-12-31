# Model Facts

**Link recommends from facts that each carry a source and a day.**
A model missing a required fact is never recommended.

## What Is Held

The facts file keeps each model's window, longest answer, and price, and the makers table holds each maker's name and country. A region is derived from a country and never stored.

## Required Facts

A recommendation requires four facts. `price` is input plus output in dollars per million tokens, and `released` is the day the catalogue listed the model, which may differ from the maker's own release day, both from the serving catalogue. `tools` says whether the model can call tools, and `maker` keys into the makers table.

## Optional Facts

Optional facts are `license`, the name of the model's own license, `weights`, which is `open` or `closed`, `score`, and the maker's `country`. An unknown license never keeps a model from being recommended.

## Sources

A source is an address and the day it was read. The serving catalogue's listing is the source of a model's price, maker, weights, tool support, and release, recorded once as `listed`. A license names the maker's terms or published model card it was read from. A required fact without a source and a day counts as absent, and an optional fact absent shows blank in the full view.

## Licenses

A model's license fact is the license's name, such as `mit`, `apache-2.0`, or a maker's own named terms, with the address it was read from and the day. What a name allows is Link's reading in `licenses.toml`, which marks each name `permissive` when it allows commercial use with no further grant and `restricted` when it does not. A name with no reading is still recommended, and a restricted one never is. Only a model's own terms count, never a provider's data-use terms. A person approves each reading, and an owner's own `[license."name"]` entry in `facts.toml` wins over Link's.

## Service Terms

A direct service's own terms say whether it may train on your prompts and whether it may keep them. Link reads them, records `trains` and `keeps` with the address and the day, and recommends a service only when its terms rule training out. Anthropic's and OpenAI's terms rule it out and promise no zero retention. A service whose terms Link has not read, or that allows training, is refused with a message, and your `facts.toml` cannot hold this table. Only `data = "training_allowed"` in the policy file lifts the rule. OpenRouter is held to the rule on each request instead.

### Services That May Keep Prompts

Under `data = "zero_retention"`, a service that may keep prompts is sent none until you [confirm your agreement](../recommendations/README.md#confirm-a-zero-retention-agreement) with it.

## Scores

Scores come from OpenRouter's models list, which carries the Artificial Analysis Intelligence Index for many models. The listing states no version, so a score is stamped `listed` with the day it was read, and a release re-reads every score together because scores from different days are not comparable. A model the listing gives no score keeps none, and Link stores no score from anywhere else. The index measures general reasoning at a model's highest reported effort, so an agent that thinks less does worse than its score. Link never fetches a score while a person is choosing.

## Placed Scores

A model with no listed score gets a placed one when Link lists it, never stored as listed. It is estimated from its maker's listed models when they span two or more prices around it, and guessed from the four nearest priced models otherwise. A check refuses a facts file whose scores are not all from the pinned version, or whose facts were read longer ago than the window.

## Which Models Link Holds

Link holds every catalogue model released within the recency window that answers in text, takes tools, and has a price. It leaves out batch, tee, and free variants, routing aliases such as `~` ids and OpenRouter's own, and models whose id names images, audio, code, search, or embedding, matched by word in the id and not by what the model does. The rule reads the listing alone, so no maker is favored by which models Link happened to hold.

### Deprecated and Superseded Models

A deprecated model, one with an expiration date, is not held. A model is superseded when a newer model of its family replaces it. Link keeps the facts of one it held, marked `superseded`, so an agent that names it keeps its window, thinking, and price, and never recommends it. One it never held does not enter. A model typed by its exact ID is still served if the catalogue serves it. An owner's facts may set an optional expires day on a model, which is never recommended on or after that day, and the file check refuses a held model past it.

#### Family Key

The family is the maker and the model's name with version tokens removed (`5.6`, `v4`, `k3.1`, a date) and size tokens kept (`27b`, `a3b`). The replacement is the target of the catalogue's alias for the family, or without an alias the family's newest release. A family with one word of name is never merged without an alias. Prices are a dated snapshot, and a host's own price can change between releases or by time of day. A refresh drops one that has left the window or been deprecated, saying so in its log. A model typed by its exact ID is still served if the catalogue serves it.

## Refreshing

`refresh-models` takes prices, release days, weights, and tool support from OpenRouter's public models list at each release, bound by the committed file. A listing missing any of those fields is no source for the others. A license and a country never come from a listing, and an owner's own `facts.toml` wins field by field. An owner's file is read strictly but is not audited for stale facts or unsourced licenses like Link's own, so a license an owner records there is that owner's word.

### Refresh Report

Each refresh prints, for every service and level, whether the recommended model changed against the previous file and why, such as the old one no longer being held, a new one arriving, or a score or price moving. It also names each model whose level moved or whose score became listed, and ends with how many held models are listed, estimated, and guessed, so a person reads what a release changed before shipping it.

### Checking Weights

OpenRouter's listing says whether a model has open weights, and a person checks that flag against the maker's own Hugging Face page or press coverage before a release. A flag checked that way records where and when in `weights_read`, and a refresh that changes the flag drops it. A model with no public weights is closed, so a maker's promise of weights to come does not make it open.
