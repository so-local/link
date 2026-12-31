# Model Recommendations

Model recommendations choose the models worth offering for a selected service. Facts and the owner's policy go in, rows come out, and nothing reaches the network.

## Resolution

The resolver receives the effective facts, the policy, a service, an optional maker, and a level. It lists the models the service serves, removes models that are not eligible, and offers three picks of the level a score reaches. Ties break by higher score, then newer release, then name.

### Serving

A first party serves its own models by their own IDs. OpenRouter serves a model by its listed ID, and a first party's model through its `routed` ID. A service with no models in the facts has nothing to offer, and the picker asks for an exact ID.

### Entered IDs

`Route::on_provider` resolves a native model ID or role after a picker or conversation has selected its service. OpenRouter's native `maker/model` IDs stay on OpenRouter, and a full ID naming another service is refused. `Route::parse` still requires a role or an explicit route when no service has been selected.

### Rows

The default table holds the level's models ordered by price, then higher score, then newer release, then name, with the cheapest, recommended, and top score rows always among at most six. The cheapest is the lowest price. The recommended is the best score per dollar among listed or estimated scores, and the top score is the highest listed score. No model is hidden as beaten, and the count names the models that pass the policy and are not shown.

### Placed Scores

A model with no listed score gets a placed one. It is estimated when its maker has listed models at two or more prices and its price lies between them, and guessed from the four nearest priced models of any maker otherwise. A guessed model can only be the cheapest, except when it is the only model in its level and nothing listed or estimated sits above it. A listed score replaces a placed one at the next refresh.

### Stepping

When no eligible model reaches the level's floor, the nearest level that has a model shows, looking up first and then down, with one line saying so. When no model passes the policy, the resolver reports a shortfall and recommends nothing.

## Files

`link-model-contract` includes `models/rules.toml` for the excluded license, window, and row limits, and `models/regions.toml` for deriving a region from a country, and `models/licenses.toml` for Link's reading of each named license. The owner's optional `~/.lnk/safe/models/policy.toml` is a saved specification of kind `recommendations`. An unreadable or invalid file fails with its path instead of using the default silently.

### Command Policies

The recommendations list action binds the `recommendations` specification. An explicit `--spec` selects the file for that invocation, while field flags overlay that file or the saved owner policy through the shared specification reader. Listing writes neither file.

### Declared Types

`modules/agents/model/types.toml` declares `level`, an enum of `min`, `low`, `medium`, `high`, and `max`, and the strict `recommendations` shape. `recommendations-schema.toml` registers the kind and its saved location, `lnk.model-policy`.

## Existing Custom Aliases

The agent's `[model.aliases]` overrides the level names the runtime generates for the selected service and maker. Expansion never writes generated names into the owner's specification, so a later service change cannot keep an old maker's models.
