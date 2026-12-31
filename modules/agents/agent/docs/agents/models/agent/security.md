# Security

How model credentials remain outside the agent and how hosting accounts supply managed models.

## Models supplied by a host

A hosting account answering `managed_models` receives no model or
fallback setting in a move's switch. The source keeps a private
checkpoint of model metadata under `~/.lnk/safe/agents/transfers/moved/<id>.models`. The keys
stay in the secret keeper without a running-agent grant. Removing a key
with [`lnk secret delete`](../../../../../../security/secret/docs/config/secrets/README.md#an-agent-that-leaves) also removes that retained value. Link restores
the remaining settings only for the same agent ID returning to this
machine, then removes the checkpoint after the agent saves its credentials.

## Keys and models

Where an agent's keys are kept, and what a local model reaches.

### Selection and credential binding

Service selection precedes credential lookup. An available or handed key
never selects a service. OpenRouter uses its own credential for every maker.
Remote handoff binds a credential to an explicit route or service and sends
it on private input. Runtime aliases stay within the selected service;
changing services uses the explicit model-change command. A missing level
is reported before looking up a credential.

### Secrets

Where the model provider credential and each connection's token are kept.

- The model provider credential and the bot token are kept with your [secrets](../../../../../../security/secret/docs/config/secrets/README.md):
- `~/.lnk/safe/secrets/secrets.toml` (mode 600, or the
  [Keychain](../../../../../../../docs/more/architecture/security.md#secrets-in-the-keychain)
  on a Mac), each under an ID of its own, with no name, kept and
  granted by the agent's ID and its use (its model's key, its Telegram
  bot's token), so an agent made later with its name has none of them.
- The harness's own `.env` in its home holds them too where the harness
  needs it (mode 600). A key still in the agent's settings, or in the
  Keychain as `agent/<agent>/…`, where Link kept it before, is never
  read and never removed: the agent's start names it and how to give it
  again.
- **A secret you grant the agent** (`lnk secret create <NAME>
  --internet-host <host>`, then `lnk secret add <NAME> --to agent:<agent>`) is sealed: its proxy adds it to requests
  for that host alone, and the harness is told only a placeholder,
  `$<NAME>`, and its service's root on the proxy,
  `$LNK_SEALED_<NAME>_URL`.
- A request made at `$LNK_SEALED_<NAME>_URL` with the placeholder in its
  header gets the value, and one made straight to the host goes without
  it, but git's, which Link's settings for the run send there. The agent's
  run tool names each secret, its host and its header.
- One kept plain is never given to an agent, and an agent whose harness
  runs without a proxy of its own (no sandbox, or a harness shared with
  your other agents) doesn't start with one.
- They reach the adapter on stdin, never on a command line or in the
  background service's definition: the LaunchAgent plist is readable by
  other local users. The harness's `.env` stays a file.
- For a harness Link carries connections for (Link Harness), the bot token
  never reaches the adapter, nor the harness's proxy: `lnk-agent`
  hands it to `lnk-<connection> bridge` on stdin, and the bridge service
  (`lnk agent bridge`) reads it from the agent's settings itself, never
  from its definition.
- With keys on the wire (the default for Link Harness and for a harness
  whose adapter says it takes the proxy's address, or `lnk agent secret
  wire`; behind the proxy), the harness's model settings get a
  placeholder instead of a hosted model's key, and the proxy adds the
  real one outside the sandbox.
- A model at the HTTPS address a module declares for its provider never
  takes the provider route, which would send its key to OpenAI or
  another provider. It has a route of its own on the proxy, its fallback
  another, and the harness gets the proxy's address for it and a
  placeholder.
- A key goes only to the address it was given for. A `base_url` you set
  in `agent.toml` names another, so the model there is never sent your
  provider's key. It's sent [the secret you name for it](README.md#use-a-gateway-of-your-own),
  or none, and the start and `lnk agent show` say so. A `base_url` on this machine is a local model's.
- An address over HTTPS that takes no key is still reached through the
  proxy, so `model.allow` holds there and the agent needs no other way to
  it. At an address over plain HTTP, or on a port of its own, `allow`
  holds the agent's settings alone, since its harness reaches it by itself.
- Of a request's headers, the proxy passes on those Link knows. One that
  picks who pays, such as `OpenAI-Organization`, a gateway's own route, or
  says where your repository is, is left out, and Link's log names it once. A compressed request is
  refused, since what it asks can't be checked.
- `lnk agent show` names that address beside the provider. An agent that
  arrives in an archive or a move never brings one, nor an `account_url`:
  its model is reached at its provider's own address until you set
  `base_url` here. What arrived says the command that does.
- A secret named for an address is read from your secrets at each call,
  and sent only when it's sealed for that same host, over HTTPS, in the
  header the provider's API takes. Setting it again is used at the next
  call, and taking it back is refused at the next call. No redirect is
  followed. A secret sealed for a header of another kind can't be used.
- The proxy adds the agent's own model or fallback key at a declared address, for
  that one host alone, as the API its provider speaks there, with the
  same filters as a provider's own below. It adds the key the agent
  started with, never another that replaced it since, which may be for
  another address: the call is refused until the agent starts again.
- An address the proxy can't hold a key or secret to (plain HTTP, a port of its
  own, or an IP address) stops the agent's start rather than send its
  key elsewhere. So does an address speaking OpenAI's API whose path
  doesn't end with its `/v1`, where the proxy couldn't tell inference.
- Link Harness keeps that placeholder in its home's `config.json`, and
  another harness in its `.env`. A command run in the harness's sandbox
  (`lnk agent harness run`) gets the proxy's address, not a key.
- The same goes for a Telegram bot's token: the harness gets the bot's
  id and `:link-wire-` with a tag that's new at each start and its
  agent's alone, never made from the token, and reaches Telegram through
  its proxy, [which adds the token](../../../../../../security/sandbox/contract/route/docs/tooling/sandbox/more/contract/models-and-secrets.md#a-services-secret-added-by-the-proxy) and refuses `setWebhook`, `logOut` and
  `close`, by the rule the Telegram module gives (`lnk-telegram rule
  --json`).
- An agent doesn't start while a connected connection's module can't say
  whether it has such a rule, so its secret never reaches the harness by
  mistake. `lnk agent harness check` reports `LEAK` if the key or the
  token is anywhere in the harness's home. Slack's, Discord's and
  Signal's stay with a harness that speaks them.
- The key proxy passes inference only, at a provider's own address or
  one of its own: messages, completions, embeddings, a voice note's
  transcription and the models' list; never files, batches or the
  account.
- The provider's own tools that run on its servers (web search, web
  fetch, code execution, MCP servers) are removed from each request, with
  any field the proxy doesn't know, and a request asking the provider to fetch a URL, such as an image or a
  document, is refused: they would reach the internet for the agent.

### A local model

`lnk agent start` offers the models [`lnk model list`](../../../../../model/docs/agents/models/README.md#list) finds, or on an
Apple Silicon Mac with none, to install the one [`lnk model list --fit`](../../../../../model/docs/agents/models/local.md#install-a-model)
picks. A local model needs no key: the harness talks to the runtime on
localhost, and nothing leaves the machine for the model. Behind its
proxy, a local model is reached for inference only: its admin API, which
pulls and deletes models, gets a 403.
