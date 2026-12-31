# Decisions

Why an agent chooses its serving service before its model credential.

## Which Model Does a New Agent Use?

A new selection asks for a service, then offers that service's models at
the effective recommended level. Local Link recommends low; readymade
agents may recommend medium. A credential answers only the selected
service's key question. Existing saved concrete models keep their IDs.
[Selection](selection.md) defines precedence and unattended inputs.

## Why Score Floors?

A level is a score floor, and Link offers the cheapest, the best value, and the top score among the models that reach it. A model with no listed score gets a placed one from its price, so no model is left out. Five levels, `min`, `low`, `medium`, `high`, and `max`, are independent of thinking effort and parameter count. A person reviews the floors whenever the index changes. See the [facts page](../../../../../model/docs/agents/models/more/facts.md).

## Why Show Two Prices?

Input and output tokens have separate prices and workloads use them in
different proportions. The picker shows both known base prices per
million tokens. A level promises neither a price nor equal ability
across makers. Automatic router selection has no fixed intelligence
level. Model facts and price jumps remain in the facts catalogue.

## When Is a Credential Checked?

Selection uses a matching credential only after choosing the service and
model. Known IDs need no provider request at startup. New IDs are checked
against that service's model listing before saving. Neither catalogue
membership nor a healthy harness proves that an account can run a model;
a provider refusal appears when it receives the first request.
