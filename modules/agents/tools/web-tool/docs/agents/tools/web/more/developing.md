# Developing

`lnk-web-tool` is Link Web: an MCP server over stdio with two calls,
`fetch` and `search`, for any harness to reach as a tool. How to use
it, and why it works the way it does: [Link Web](../README.md).

## What it reads of a harness

It reads one thing of a harness's. A call's `_meta` may hold
`"link.local/spec"`, the agent's specification's table for the tool: its
`fetch` sets the part's size and its `hosts` the hosts it may fetch.
Link Harness sends it, an empty table where the agent sets neither, and
a fetch that comes without it is refused (`asked` in `src/mcp.rs`).

## Build and test

From the repository root, run:

```sh
cargo build -p link-web-tool
cargo test -p link-web-tool
```

### Its tests

`tests/mcp.rs` drives it over stdio against pages and search APIs
served on this machine, named with `--private-host 127.0.0.1`, and
reaches the search API at `LNK_WEB_SEARCH_URL`, as a [service of your
own](#search-a-service-of-your-own) is reached. No test reaches the internet or spends a search.

### Its limits

`src/limits.toml` holds what the tool admits from its harness, the
longest message line it reads, and how much of a page it reads to
decide how to read it: the start a `<meta>` charset is looked for in,
the start a body of no type is sniffed by, the size of each read, and
the longest character reference. It also holds the most a page's tree and
its Markdown may grow to. They're read once into `limits::Limits`.

### A server's words

`src/said.rs` makes every error that can hold what a server said, its
words fenced after the tool's. An error that repeats a header, an address
a redirect chose or a request's cause is made there, never with a
`format!` of its own.

### A proxy's reason

`src/tunnel.rs` sends each request. When a proxy won't open the tunnel an
`https://` address needs, the HTTP client drops its answer, so the tool
sends the same `CONNECT` once by hand and reads its status, reason and
`Retry-After`. If the proxy opens the tunnel this time, the request is sent
once more. Only an `http://` proxy is asked.

### The pinned-address fixture

The pinned-address unit fixture runs in a child without inherited proxy
variables, so its synthetic hostname is resolved by the client's pinned
resolver. Other tests keep their environment; the fixture never changes
process-wide variables while tests run concurrently.

## Direct Tool Setup

Manual Web registration supplies the search credential and any trusted internal hosts. The managed [Web workflow](../README.md) prompts for a credential and creates the ordinary tool definition.

### By hand

[`lnk agent tool add web`](../../../../../../../agent/docs/agents/README.md#tools) is these three steps: the module, the tool
with its key, and your agent allowed to call it. Set `BRAVE_API_KEY` to
your key in the environment you run these from, and `--env BRAVE_API_KEY`
hands it to the tool.

```sh
lnk mod add web-tool
lnk sandbox tool add web --add fetch --add search --env BRAVE_API_KEY -- lnk-web-tool serve
lnk agent permission add --tools.names web
```

### Choose a Search Provider

For a direct registration, `LNK_WEB_SEARCH=brave` or `tavily` selects
the API and requires its corresponding credential. Pass that variable
with `--env LNK_WEB_SEARCH` as well as the credential variable. Without
an explicit selection, the provider uses Brave’s credential first, then
Tavily’s. Managed agent setup registers only the credential it selects.

### Search a Service of Your Own

A service that answers as Brave's or Tavily's API does can take its place.
Give its address in `LNK_WEB_SEARCH_URL`, and its key in that API's
variable:

```sh
lnk sandbox tool add web --add fetch --add search --env BRAVE_API_KEY --env LNK_WEB_SEARCH_URL=https://search.example.com/web -- lnk-web-tool serve
```

The address is `https://`, or `http://` on this machine alone, which no
proxy of yours carries. An empty one is refused. A 402, 429
or 503 may give a reason as `{"error": {"message": "..."}}`, and a
`Retry-After` in seconds: your agent is told both.

### Renew a Search Key

Run the same command, or `lnk agent tool add web`, with the new key set.
The next search uses it, and no agent restarts. The address stays, so
`LNK_WEB_SEARCH_URL` needn't be given again. A key for another API,
even one the tool already had, isn't sent there unless you say so: give the address again, or
run [`lnk sandbox tool remove web`](../../../../../../../../security/sandbox/docs/tooling/sandbox/reach.md#call-a-tool-that-runs-outside) first for the provider's own.

## Fetch a page on your network

A page on this computer or your network is never fetched, so the tool
can't reach what your agent's sandbox keeps out. Name a host to let it
through, with `BRAVE_API_KEY` set as before.

```sh
lnk sandbox tool add web --add fetch --add search --env BRAVE_API_KEY -- lnk-web-tool serve --private-host wiki.home.arpa
```

`--private-host` takes a name or an address, and can be given more than
once. A port after it, as in `localhost:8080`, opens that port alone. Adding the tool again replaces it, so give its key again too. A
fetch of a page on this computer or your network is refused with this
command, the hosts the tool reaches already and its search kept, and the
next fetch after it reaches the page.
