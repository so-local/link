# Routes

`link-sandbox-route`: a route, [a way out of a sandbox beside the
network](../../../../../../client/docs/tooling/sandbox/more/contract/client.md), which its proxy mounts under `/_link/` and a bridge outside
serves.

## A route

Each of a proxy's `routes` (`link_sandbox_route::Route`) is a way out
beside the network, `{"name", "prefix", "needs_url_secret"?, "ports"?,
"bridge": {"socket", "start"?}, "given", "env"?}`.

### Where it's mounted

The proxy mounts it at `/_link/<prefix>` (behind `/_link/url/<secret>/`
with `needs_url_secret`), and hands each call to it, with `given`, to
[the bridge at `socket`](#routes-bridges), started by `start` when nothing serves it there. `env` is what the program is told
of it, `{proxy}` in each value its address.

### `caller`

`caller` (`link_sandbox_bridge::Binding`, `{"identity", "key"}`) is who calls
the routes, which the proxy proves on each call. With routes and none,
`wrap` binds one for the run, `run-<name>` in this machine's keyring,
which the proxy unbinds as it ends.

### Placeholders

The program reaches the hosted model at
`link_model_contract::models::route::url` with the key's `placeholder`,
a local model at `local_url`, and a secret's service at
`link_secret_contract::secrets::route::url` with the secret's
`placeholder`. Each is made by `link_sandbox_route::Placeholders`,
random for each run and holder, and refused by the route's bridge unless
it's one; a secret's `Sealed` says where it may be sent and what is
refused.

### The value a route was made for

A `made_for` is an HMAC-SHA256 of the route's placeholder, keyed by the
value itself (`link_sandbox_route::MadeFor`). A bridge handed the value
can check it, and the route alone says nothing of it. The provider's
route, an address of a model's own and an agent's own secret each hold
one, and add no other value, since one replaced in the store may be for
another host: the call is refused, saying to start the agent again. A
variable holds none, since the store keeps its host beside its value.

### A route that can't be read

An agent keeps the routes it started with, so one that ran through an
upgrade may hold a route its new bridge can't read, or one with no
`made_for`. The call is refused, naming what makes the agent's routes
again: [`lnk agent restart --agent agent:<id>`](../../../../../../../../../agents/agent/docs/agents/start/README.md#stop-and-restart), or for a person's own run,
its command.

## What each route is given

`given` is what its bridge needs to serve it, in a shape of its own for
each route.

### `model`

A hosted model's key (`link_model_contract::models::route::hosted`):
`given` is `{"provider", "key": "model" | "fallback", "placeholder",
"made_for", "server_tools"?, "at"?}`, naming the caller's key, never
holding it.

### `secret`

Secrets each added to its own service's calls
(`link_secret_contract::secrets::route::route`): `given` is
`{"granted"?: [{"name", "kept": {"own": <use>} | {"variable": <name>} |
{"token": {"grants"}}, "placeholder", "made_for"?, <rule>}], "secrets"?:
[{"name", "value", "placeholder", <rule>}]}`. An `own` secret always has
its `made_for`. A `given` a bridge can't read is refused by its line and
column, never by what was there.

### Secret rules

Each rule is `"host", "paths": [{"prefix", "rest"}], "header"?:
{"name", "value", "basic"?}, "refuse"?, "methods"?, "public"?`.

### `granted` and `secrets`

`granted` names a secret the store grants the caller, and `secrets`
hands a run's with its value, never in a file: a routes file holding one
is refused, written or read.

### Kept by the keeper

A keeper-backed `secret` route replaces `given` with an opaque HPKE
grant before proxy handoff, so proxy configuration holds ciphertext for
this route. The keeper's secret bridge opens it only for the bound
socket UID, agent, owner, proof and current grant. Root binders can name
the helper UID; ordinary callers can name only their own.

### `model-refusal`

Nothing. An agent whose hosted model's key its proxy adds has the route,
at `LNK_MODEL_REFUSAL_URL`, and its bridge answers [what ended that
agent's work](../../../../../../../../../agents/model/docs/agents/models/more/api.md#why-a-turn-failed).

### `local-model`, `mcp` and `open`

`local-model` is this machine's runtimes at `ports`, inference only, a
port in `only` asked just for the models listed there (`local`). `mcp` is tools that run outside (`link_sandbox_client::routes::tools`,
`{"tools", "desktop"?}`), and `open` pages opened in your browser,
asking you (`open`, `{"hosts", "desktop"?}`, `["*"]` any).

## Routes' bridges

`lnk-model bridge`, `lnk-secret bridge` and `lnk-sandbox bridge`,
each `--socket <socket> --keys <keyring> --settings
<dir> --runtime <runtime>` (hidden): a route's bridge
(`link_sandbox_route::bridge`), one a module for each user of a machine,
at `<runtime>/sandbox/bridges/<module>.sock`.
Read by `lnk sandbox proxy`.

### How one starts

The first proxy whose route needs it starts it (`bridge.start`) with
the system's `PATH`, `<dir>` as `LNK_INSTALLATION_DIR` and its home folder
as `HOME`, in its socket's folder, never the proxy's, which may go. Where
systemd runs Link's services and a user manager is reached, that's a
transient user unit, `lnk-bridge-<module>`, its stderr in `<module>.log`
beside its socket, and elsewhere a session of its own, its stderr
in that log, never the proxy's. It logs each call it ends without its answer, never a secret
or a call's path. A lock keeps it to one. It exits:

- once idle, or once its socket isn't its own;
- once an upgrade replaced its program and no call is in flight;
- at once, its calls in flight with it, when no agent it served is
  bound. It asks after each by the agent's own file, so a helper that
  reads one binding in a keyring it may pass but not list
  (`Keyring::passable`) serves on while its agent is bound.

While others go on, [an open call whose own agent is unbound](../../../../../../../bridge/docs/tooling/sandbox/more/bridges.md#a-stream-call)
is ended alone.

### A call

It serves `link-sandbox-bridge`'s stream call, each proved as an agent bound in
`<keyring>`. The action is `link_sandbox_route::Call` (`{"route",
"sandbox", "upstream", "listed"?, "given", "to": {"request": {"head"}} |
{"port": {"port"}}, "inbound"?}`): the route's name, the sandbox's,
where its traffic leaves from, whether its call's host is one of the
sandbox's own, what the route is given, and the request's head, or a
port of the route's to reach. Then comes the request's body as it
comes.

### Its verdict

The bridge answers one JSON line, `link_sandbox_route::Verdict`
(`{"to"?, "outcome": "allowed" | "refused" | "failed"}`, where it goes,
never a path, which the proxy logs), or `link-sandbox-bridge`'s error envelope,
then the answer, as it comes.

### `model` and `secret`

Both read a key or secret the route names from the store at each call
(`link_secret_contract::for_agent`, of the caller's service), refusing one
the store doesn't grant the caller, or another value than the route was
made for. `secret` adds each secret to its own service's calls by its
rule, refusing the rest. While a call using a secret by name is open, a
long poll or a WebSocket, `secret` asks every 5 seconds whether it's
still granted the caller, by the store's list, which reads no value, and
ends the call once it isn't or the store can't be read.

### Agent tokens

A secret kept as `token` is the caller's own access token for the rule's
host, which its machine signs for. The user's own bridge asks the modules
that keep workloads for one (`secret.token`), and keeps it in memory,
never in a file or the sandbox, for that caller, host and grants. It's
used again until a minute before it ends, or until the bridge ends, so a
grant taken from the caller at the issuer stops its calls only then. One
that doesn't say when it ends is made at each call.

### `model`'s answers

`model` adds the hosted key to a request showing its placeholder, its
provider's tools that run on its servers removed, and adds each
answer's token counts to the caller's mapped `Hidden::MeasureTokens`
folder (`~/.lnk/safe/measures/credentials` by default), `<agent
ID>.json` (600, `link_measure_contract::client::Tokens`,
`link_measure_contract::client::tokens`, under a lock), which `lnk
measure` reads as the agent's.

### `local-model` and `sandbox`

`local-model` sends inference alone to `ports`; `sandbox` serves `mcp`
(each tool, asking you where its calls aren't allowed) and `open`,
asking you before each page.

## What a caller may reach

A grant is read as it is at each call, and again after a question.

### What `mcp` and `open` reach now

`given` names what a call may reach as its proxy started; the bridge
never trusts it alone. At each call it asks the modules that keep agents
`sandbox.grants` (`link_sandbox_client::grants`, `{"agent", "sandbox"}`,
answered `{"agent": {"tools", "browser"?, "without"?}}` or `"not_mine"`) what the
agent the call is proved as may reach now, and a call reaches only what
both say. A tool or a page's host taken back since is refused, even as the
call waits for your answer. A busy keeper never holds a call up. A
person's own run, bound as `run-<name>`, reaches what its routes say.

### A tool taken away

[`lnk sandbox tool remove`](../../../../../../../docs/tooling/sandbox/reach.md#call-a-tool-that-runs-outside) asks the modules that keep grants
`sandbox.tool-removed` (the tool's name, answered `{"from", "stays"}`):
each takes the tool out of what it granted, and says from whom, and what
it couldn't take back. A module that can't be asked counts as one whose
grants stay. [`lnk sandbox tool add`](../../../../../../../docs/tooling/sandbox/reach.md#call-a-tool-that-runs-outside) asks it too, where a removal left a grant
or the definition there can't be read, and never for a tool Link defines
itself. The route holds each tool's ID as the sandbox started, so a tool
added under the name since is refused.

### One call of a tool

A namespace may serve two of an agent's tools: `task` reaches both its
run and its scheduler. With one of them off, the namespace stays among
`tools`, and `without` names the calls taken from it, each
`<tool>.<call>`. The bridge refuses those before it asks you anything,
and passes the others on.

### Asked again after a question

A call that asks you may wait minutes, and you may take its tool or host
away meanwhile. So once you've said yes, the bridge asks what the caller
may reach again, just before the call is passed on, and refuses one no
longer granted. A call that asked nothing is checked again if a tenth of a
second passed since it came, as while its body arrives or its tool isn't
reading. One already passed on when you take the grant away runs to its end.

### A keeper that doesn't answer

An agent no module answers for, or whose keeper fails to answer,
reaches nothing. Its `mcp` call is refused with that reason alone, in
the keeper's own words, which name the step that helps, such as a
module built from other sources than the bridge, which says how to
build them together. The refusal adds no step of its own, so an agent
never reads advice meant for another cause.
Only a tool its keeper didn't grant is refused as one the sandbox isn't
granted now.

### A keeper that isn't a module

A service that binds agents into sandboxes, where no module keeps them,
writes what each may reach as it binds it (`grants::keep`): the same
`{"tools", "browser"?, "without"?}`, in `state/sandbox/grants/<agent>.json` of the
settings its bridges serve, and takes it back (`grants::forget`) as it
lets the agent go. The bridge reads that file only when no module keeps
the agent, and never when a module failed to answer.

## Models and Secrets

[Models and Secrets](models-and-secrets.md) explains placeholder replacement,
credential handling, and the bridge's responsibility when a route reaches a model
or a service that requires a secret.
