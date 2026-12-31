# Security

The model module limits what callers can reach through a served runtime and what discovery exposes about this machine. Hosted typed actions use the proved carrier described below to reach their provider.

## Only the model API is served

`lnk model serve` forwards
only the runtime's OpenAI-compatible API.

- Only the inference API is forwarded, with `GET`, `POST` and `OPTIONS`:
  `/v1/chat/completions`, `/v1/completions`, `/v1/embeddings`,
  `/v1/responses`, `/v1/audio/transcriptions`, `/v1/models`, and
  reading one model at `/v1/models/<id>`. Another method on these paths
  gets 405.
- `GET /` shows how to call it; any other path is a 404, so a runtime's
  own endpoints under `/v1` (Jan's model pulls, LocalAI's file uploads,
  vLLM's adapters) aren't reached.
- Paths with `.` or `..` segments, `%` or `\` are refused, so a visitor
  can't reach management endpoints such as Ollama's `/api/pull`,
  `/api/create` or `/api/delete`.
- When the runtime can't be reached, visitors get a fixed 502 message.
  The details go to stderr.
- Nothing is logged per request: no prompts or completions.

### `--model`

`--model` pins every request to one model and makes `/v1/models` list
only it. The body must then be a JSON object of at most 16 MiB (413).
Such bodies hold at most 64 MiB at once.

### Room for bodies

Each body takes its whole length when it starts (its `Content-Length`,
or 16 MiB without one), so bodies half sent never wait on each other
for room, and holds it until the copy with the model set in it is
written to the runtime, so that copy counts too, and a runtime slow to
answer holds none of it.

### Waits

A body that waits for room for 30 s gets 503; one that sends nothing
for 30 s gets 408, and so does one still arriving after 10 minutes.

## On loopback only

`lnk model serve` listens on a port on 127.0.0.1, and answers only a
request naming this machine (`Host` `127.0.0.1`, `localhost` or
`[::1]`), so a web page that points its own name here (DNS rebinding)
gets a 403.

### Pages of other sites

A browser says which site a page is from (`Origin`). A request from
another site's page gets a 403, so a site you visit can't use your model.
Programs, apps, and pages this machine serves are answered.

### Other local users

Other local users can reach that port while it runs, as they can reach
the runtime's own port.

## Discovery

[`lnk model list`](local.md#see-whats-running), and serving without `--upstream`, send `GET /v1/models`
to the runtimes' default ports on localhost, and to the addresses added
with `lnk model runtime add`.

- An added address is always on this machine: `localhost`, `127.0.0.1`
  or `[::1]`, with no path, query or password. `add` refuses any other,
  and discovery skips one edited into `~/Link/Safe/Models/models.toml` (600).
- `~/.lnk/safe/models/facts.toml`, the models you describe, is read
  strictly: a key Link doesn't know, a window under 1024 tokens or a
  negative price is refused, naming the line, and at most 1 MiB is
  read.
- Link's own facts, built into `lnk`, are refreshed from OpenRouter's
  public models list at each release, bound by the file in the
  repository: a window or longest answer more than halved, a price
  moved more than tenfold, or a model listed under several ids, none
  its own, keeps the reviewed figures.
- An agent takes an added runtime's models as it takes
  Ollama's, so add only a server you trust with the agent's prompts.
- The requests go through no proxy, and read at most 1 MiB back.
- On Linux, a runtime's default port is asked only while what listens
  there is yours, root's, or the `ollama` account's that Ollama's
  installer makes. `lnk model serve` checks again before each request.
  Another user's program there is named and never asked, until you add
  its address.
- On a Mac, `lnk` can't tell whose program listens at a port, so another
  user's program there is asked as yours is.
- A local app of yours on one of those ports that happens to answer with
  a model list is treated as a runtime. `lnk` prints which address it
  exposes.

## Recommendation Files

The optional `~/.lnk/safe/models/policy.toml` is read strictly with a
1 MiB limit. Unknown fields, unsupported schemas, unknown makers, and
bad values are refused with the file's path. Its shape has no
endpoint or credential field. Its filters only remove models from new
recommendations, and a saved concrete model keeps its existing route and
ID. Its data rule is read at every request too, and under
`zero_retention` a [direct service that may keep prompts](recommendations/README.md#zero-retention)
is sent nothing unless the file confirms your agreement with it. A file
that can't be read sends nothing to a hosted provider.

## Installing Ollama

`lnk model install`, and the local model [`lnk agent start`](../../../../agent/docs/agents/README.md#start-your-agent) offers,
install Ollama when it's missing.

- It asks first, unless `--yes`. `lnk agent start` passes `--yes` once
  you picked the local model.
- Each download comes over HTTPS alone, wherever `ollama.com` redirects
  it, and stops past a size limit (4 GiB for the app, 1 MiB for the
  script).
- On macOS, Link downloads Ollama's app from `ollama.com` and
  installs it only if Gatekeeper accepts it (`spctl --assess`: signed by
  its developer and notarized by Apple).
- On Linux, it runs Ollama's own install script from `ollama.com`, which
  asks for sudo and installs Ollama as a system service. That script is
  Ollama's to trust, as when you run it yourself. It's saved to a folder
  made new for it (as `mkdtemp`), only yours, so another user of the
  machine can't swap it before it runs.
- Without sudo, run `ollama serve` from [Ollama's Linux archive](https://github.com/ollama/ollama/releases)
  yourself. Link uses a server that's already running.
- Models come from Ollama's library through Ollama's own API, and
  `lnk model delete` deletes them the same way.

## Typed action grants

The namespaced model routes bind a proved caller to a hosted provider
or local port. Only the grant supplies the backend and key; requests
can choose a plain model name only within its allow list. The bridge
rechecks a named hosted credential at every call. Each registry route
has a time and answer budget, and unknown input fields are refused.
Link's provider mappings bound their reads before parsing. Redirects
are refused. Native protocol carriers remain for outside harnesses, held
to [the same list](#models-an-agent-may-run).

### Models an agent may run

An agent whose specification
[lists the models it may run](../../../../agent/docs/agents/models/agent/README.md#set-its-model-and-how-hard-it-thinks)
is held to them on every route the bridge serves, a runtime's on this
machine too. The bridge checks the model a request names, each of its
fallbacks and each model a provider's own tool in it names before it's
sent, and sends what it checked. Settings saved at the provider are
refused, since they can name others.

#### Models outside the list

A provider's image tool that names no model runs its provider's own, and
OpenRouter's file plugin reads a PDF with the engine it names. An address
of yours that takes no key, over plain HTTP or on a port of its own, has
no route through the bridge: the harness reaches it by itself, and the
list holds your agent's settings alone.

#### Names of one model

A listed model is also allowed by its other names: with a release's date
or `latest`, with its provider before it, and on OpenRouter with a
variant such as `:nitro`. A harness's own small model is refused until
the list names it.

#### Routers

A router such as `openrouter/auto` is refused until the list names it.
Listing one lets it run the models it picks, and its own choice of model
to judge between them, though the list leaves them out. A judge that the
request names has to be on the list.

#### Requests that name no model

A request that names none is for the agent's own model, on OpenRouter or
under a list, since the provider would otherwise pick. A name that isn't
text is refused. So is a request to a runtime here that is under a list
and doesn't say its length, or is larger than 32 MiB.

### Refusals and errors

A refusal says why in Link's own words when the caller's request is the
reason (a window or answer past the grant, a model outside its allow
list). A provider's refusal gives its status and the message of its
JSON error, at most 300 characters, with the credential sent taken out.
Every other error exposes only a fixed message, never a provider URL,
host path, or credential. A provider that can't be reached is named and
nothing more, on a harness's own route too, as is a runtime on this
machine or a key that couldn't be read. The whole error goes to Link's
log.

#### Keys in Answers

A provider's refusal can repeat the key it was sent. On a harness's own
route, the refusal is read whole, up to 1 MiB, and the key is starred out
before the program gets any of it. A successful answer streams as it
comes and isn't looked in, so a provider that repeats the key there tells
it to the program.

#### Unreadable Refusals

Link asks for every answer uncompressed. A refusal that comes compressed
anyway can't be looked in for the key. The program gets its status and
headers, and a fixed message in place of what it said. An answer whose
head can't be read is a 502 that says so.

### What's left out of a request

With a provider's own tools off, a request passes only with what Link
lists as safe. `lnk agent model show` names what was left out of the
agent's requests since the bridge started, the first 20 and then how many
more, and Link's log names each field,
block, or tool once. Neither says what it held. The log takes at most
20 names from one agent's route and 200 in all, so a program that makes
names up can't fill it. A name that isn't plain isn't shown.

### Reused transports

Loopback actions share an HTTP transport without default authorization or
cached responses. Each request still resolves its current grant and model.
Metadata lookups also reuse their transport while reading fresh answers.
These clients use plain HTTP without loading TLS trust roots; a hosted
action's separate client is bound only to its own proved Unix carrier.

### Approved exits

Hosted typed actions use the same native carrier as outside harnesses,
through a private, temporary Unix socket. The carrier adds the credential,
filters server tools and dials through the proved call's approved exit.
The socket is private from creation and removed when the action ends;
its connections end with it. Provider addresses never come from inputs.

### Large requests

Every agent's requests share one bridge. A request of 1 MiB or less waits
for nothing. Larger ones share 64 MiB of room, since a request takes many
times its size in memory while it's checked. An agent's larger requests
are taken in one at a time, whichever route each is on, so the rest wait
unread. A request waits for its room only once it has arrived whole,
so a slow sender holds up only its own. One that waits 30 seconds gets 503,
with nothing done, and can be asked again.

#### Requests to a Runtime Here

Agents that share a runtime on this machine each wait for their own
requests alone. A request sent in chunks, or larger than 32 MiB, is
passed to the runtime as it arrives and never kept.

#### Work on Many Requests at Once

Each call runs on a task of its own, so an agent whose request takes long
to check holds up no other agent's answer. Requests longer than 64 KiB
that need no room are checked as many at once as the machine has cores.

#### Prompts While Answers Stream

An answer can stream for minutes, and the bridge holds none of its
prompt meanwhile. Each copy of a request is dropped once the next is
made, so what was checked is the one thing sent. A request sent on a
connection kept from an earlier one stays until its answer's head,
since a connection closed by then has the same bytes sent once more on a
new one.

### Context records

The bridge keeps each model call's census as names and numbers only:
part paths, sizes, token counts and the model's name, never a word of a
prompt or an answer. A tool's name that isn't plain is kept as `other`.
The records are in a folder only this user can read, a file for each
chat, mode 600. A caller reads only [its own agent's records](context.md): the agent
is the proved caller's, never one a request names.
