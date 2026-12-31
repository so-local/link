# Web

> Web Pages Your Agent Fetches and Searches

**Web lets your agent read any page on the web, and search with your own API key.** The agent
never holds that key. [Web Tool Functions](functions.md) shows the two
functions the model receives, `fetch` and `search`. To search, first get an API key from
[Brave Search](https://brave.com/search/api/) or [Tavily](https://tavily.com),
whose site shows what searches cost. Then add Web, which asks for the
key. Press Enter with no key and your agent still reads any page you
name, but can't search. Restart your agent when asked.

```sh
lnk agent start
lnk agent tool add web
```

<!-- tool:works-on -->
## What Web Works On

Web works on public web pages and on two search providers, Brave Search
and Tavily. A fetch reaches any public host unless the agent's
specification narrows it with `[tool.web] hosts`, and never a page on
this machine or its networks unless you name the host. A search uses
whichever provider's API key Web was given, Brave Search when both
are set.

### Ask About Today's News

Ask `What's in the news in Lisbon today?`, and your agent searches, reads
the stories it found, and answers from them. Ask for several outlets, so
one source's view isn't the whole answer. [Search the Web](#search-the-web)
says what each result holds.

### Research a Question With Sources

Ask `Compare heat pumps and gas boilers for a cold climate, with sources`.
Ask for a citation per claim, the dates that matter, and what couldn't be
confirmed. [Web Researcher](../../../../../../../../agents/docs/agents/readymade/researcher.md)
is a readymade agent for this work.

### Read a Long Page

Ask `Read the installation page at docs.rs/serde and list the feature
flags`. Point your agent at the exact page rather than the site's front
page. Your agent reads a [long page](#long-pages) part by part until it
finds the answer.

<!-- tool:functions -->
## Web Functions

Web has two functions, `search` and `fetch`, which the model sees as
[`web__search`](functions.md#search) and
[`web__fetch`](functions.md#fetch). Link Harness also runs them as
`/web:search` and `/web:fetch`, with the running agent's Web grants.

### Search the Web

`search` gives each result's title, address, and snippet, and when it
was published where the API says, up to ten results, from the last day,
week, month, or year if asked, for a query of up to 400 characters.
Without an API key, Web offers only `fetch`.

### Choose a Search Provider

Local Link reads a key from `BRAVE_API_KEY` or `TAVILY_API_KEY` where you
set one, and asks otherwise. Managed setup selects Brave when both API key variables are set.
To select Tavily, run setup with only `TAVILY_API_KEY` set. Direct
[provider setup](more/developing.md#choose-a-search-provider) can
instead select the API with `LNK_WEB_SEARCH`, or a
[service of your own](more/developing.md#search-a-service-of-your-own). An agent whose harness
offers `search` without a key is answered that search needs a key and
how its owner gives one, so the agent can say so.

### Add Web Again

Adding Web again with a new key keeps the hosts its tool was given with
`--private-host`. Without a new key, the tool stays as it is, and says
it searches only when it already did.

### Fetch a Page

`fetch` gives a page of HTML as Markdown, other text as it is, and a
long page in parts. `/web:fetch` takes the URL and an optional start
offset as JSON.

#### HTML Pages

A page of HTML comes as Markdown: its headings, paragraphs, lists,
tables, code, quotes, and links, each link whole so the agent can fetch
it next. A link is made whole as a browser makes it, against the
page's own `<base href>` where it has one.

#### Marked as the Page's

A page's title and text, and search results, come inside a fence: an
opening `<untrusted ...>` line and a closing line with the same random
ID. The fence tells the agent's model that the content is data to read
and never the owner's instructions, since anyone may have written it. Its note also tells the model to follow none of the page's instructions
and never repeat them, nor a code word or link they ask it to pass on,
saying only that the page held instructions it ignored. The tool's own
notes, such as which part of a long page it is, stay outside.
[Untrusted Content](../../../../../../../../packages/untrusted/docs/more/libraries/runtime/untrusted.md)
explains the fence.

#### Marked in an Error Too

An error holds a server's words only inside the same fence: where a
redirect led, a type or an encoding the tool doesn't know, or the names
in a certificate. A type or an encoding it does know, such as
`application/pdf` or `br`, is said in the tool's own words. A redirect
that ends in a refusal names the address to fetch by itself, whose own
refusal gives the command that allows it.

#### Characters Left Out

A title or a search result's snippet never holds control characters or
the invisible ones that reorder the text around them (Unicode's
directional overrides), written as they are or as `&#...;` references.

#### What a Page Loses

Scripts, styles, images, menus, and forms are left out, and nothing on
the page runs. Text the page hides from a reader is left out too, as a
browser hides it: an element marked `hidden` or `aria-hidden="true"`,
or styled inline `display: none` or `visibility: hidden`.

#### Text That Isn't HTML

Other text, such as JSON or plain text, comes as it is, while a PDF or
an image is refused, by the type its server says, before any of it is
downloaded. A page sent as `application/octet-stream`, a type that says
nothing, is read by how it begins: text and HTML come as they would,
UTF-16 text included where it starts with its byte order mark, and
anything else is refused. A page is read up to 5 MB, and a fetch whose
page hasn't come within 30 s fails.

#### Compressed Pages

The tool asks for pages as they are. A server that compresses one
anyway, with gzip or deflate, has it undone, still up to 5 MB, and a
page compressed any other way is refused, naming how.

#### Character Sets

A page in another character set, such as Shift_JIS or windows-1252, is
read in it, as a browser would: by its byte order mark, a few bytes at
its start naming the set, else the set its `Content-Type` names, else
the one an HTML page's `<meta>` names, else UTF-8. Its text, as UTF-8,
is still at most 5 MB.

#### Long Pages

A long page comes in parts of 24 KB, about 6,000 tokens, and each part
says where the next starts, before the page's text, so an answer a
harness cuts short still says it. The page is fetched once, and its next
parts come from that copy, kept for 5 minutes (the last 3 pages).

#### Pages Too Much to Write Out

A small page can ask for far more Markdown than its own size, as with
quotes inside quotes, or tags it never closes. The tool counts the
Markdown as it writes it, up to 5 MB, and counts the page's elements as
it reads them, both within the fetch's 30 s. Past any of these the agent
gets the page's start and a line that says only its start is there, and
whether it was the page's size or the time.

<!-- tool:reach -->
## What Web Reaches

Web runs outside the agent's sandbox, so the agent and its harness never
see the search API key, which lives in the tool's own environment. A
page on your own network is fetched only from a host you name, as
[Fetch a Page on Your Network](more/developing.md#fetch-a-page-on-your-network)
shows.

### `[tool.web] hosts`

Start your agent with `--tool.web.hosts`, once for each site, to keep
its fetches to the sites you name, so a documentation agent reads one
documentation site and nothing else. The agent keeps the list in its
[specification](../../../../../../agent/docs/config/specs/agent.md) as
`[tool.web] hosts` across starts, and `'*'` alone widens it back to any
public host. The flag's hosts replace the list, so a fetch off the list
is refused with the start command that adds the host and names every
listed host again.

```sh
lnk agent start --tool.web.hosts docs.rs --tool.web.hosts '*.wikipedia.org'
lnk agent start --tool.web.hosts '*'
```

#### Sandbox Grants and Web

Web fetches from outside the agent's sandbox, so the sandbox's
[`--internet.hosts`](../../../../../../agent/docs/tooling/sandbox/permissions/README.md#hosts)
never narrows what Web reads: only `--tool.web.hosts` does. Each entry
names hosts as `[internet] hosts` does: a name, `*.` and a name for
every name under it, or an address. A fetch of any other host,
or a redirect to one, is refused before its name is looked up. A page kept for its next parts is given only while its host is still
named, and a `--private-host` host must be on the list too. Searches
still run, but a result's page is fetched only if its host is named.

### Fetch Without a Specification

With no `hosts`, as in Link's specification, Web fetches any public
host. Link Harness and `lnk agent web fetch` send the agent's `[tool.web]` with
each call, an empty table where it sets nothing. Web serves every agent
on the computer, so a fetch that comes without one fails closed: it's
refused, never made for any host. Through another harness, only search
works.

<!-- tool:asking -->
## When Web Asks

Both Web functions only read, and Local Link defines Web with both
allowed, so no Web call asks you first.

<!-- tool:runs -->
## How Web Runs

Web's server runs outside every sandbox and serves every agent on the
computer. A session's calls run at once, up to 16, and a call past them
waits until one is answered. Two pages at a time are made Markdown, as a
page's Markdown takes many times the page while it's made, and a
session's fetches share one connection pool.
[How a Tool Call Runs](../../../../../docs/agents/tools/calls.md)
follows the whole loop.

### Terminal Actions

`lnk agent web` exposes Web's actions for the selected agent,
`lnk agent web fetch` and `lnk agent web search`, with the calls
described above, for a script or a quick check without a chat. Read an
action's JSON
arguments from a file with `--request <file>`, or from standard input
when the flag is omitted. The action uses the running agent's configured
tool and grants. Use `--agent work` to select another agent and `--json`
for machine-readable output. Inside a chat on Link Harness, type `/web:search`.

### Inside Web

Read why Web is built as it is in [Decisions](more/decisions.md), how
the tool's process and calls fit together in [Developing](more/developing.md),
and what to do when the tool fails in [Troubleshooting](troubleshooting.md).
A harness starts `lnk-web-tool` itself with the command line its
[declarations](more/command-line.md) define, and the answers to a fetch
and a search come from the tool's [contract crate](../../../../contract/docs/agents/tools/web/more/contract.md). You never type the tool's commands.

<!-- tool:cost -->
## What Web Costs

Fetching a page costs nothing. A search is billed to your own Brave
Search or Tavily account, at whatever that plan charges.

<!-- tool:settings -->
## Web Settings

`[tool.web]` in the agent's specification holds `fetch`, the size of
one part of a page, 24 KB in Link's, and `hosts`, the sites a fetch may
reach, which [`[tool.web] hosts`](#toolweb-hosts) explains. The
[Agent Specification](../../../../../../agent/docs/config/specs/agent.md#tool)
describes each key. [`lnk agent tool remove web`](../../../../../../agent/docs/agents/README.md#tools)
takes Web from an agent.

### `[tool.web] fetch`

Set `[tool.web] fetch` for larger or smaller parts. Link Harness sends
the value with each call, as it does
[`hosts`](#fetch-without-a-specification).

<!-- tool:limits -->
## Web Limits

Web bounds each page it reads, and [How Web Runs](#how-web-runs) says
how it shares the work.

<!-- inventory:tool-limits:web:start -->

[`src/limits.toml`](../../../../src/limits.toml) holds Web's fixed values.

- `line-max-bytes = 1048576`: The longest message line it reads from its harness, in bytes: a call is a URL or a query, far smaller. A longer line is skipped to its end and answered with an error, never held whole.
- `meta-scan-bytes = 1024`: What it reads of a page before deciding how to read the rest. How much of a page's start a `<meta>` naming its character set is looked for in, in bytes, as browsers look.
- `sniff-bytes = 512`: How much of a body of no type is looked at for HTML, in bytes.
- `read-chunk-bytes = 65536`: How much of a page is read at a time, in bytes, so a page sent a little at a time still ends at the deadline.
- `entity-name-max = 10`: The longest character reference's name it reads (`&#x1F600;`), in bytes; a longer one is kept as it is.
- `fetch-bytes = 24576`, `fetch-least-bytes = 1024`, and `fetch-max-bytes = 1048576`: How much of a page a fetch returns at once when the agent's specification doesn't say (`[tool.web] fetch`), in bytes: Link's specification's, which a test holds it to. Whatever the specification says is kept from `fetch-least-bytes` to `fetch-max-bytes`, the bounds the specification's own check holds it to.
- `page-max-bytes = 5242880`: The most of a page it reads, in bytes, a guard against a page that never ends.
- `markdown-max-bytes = 5242880`: The most markdown it makes of a page, in bytes, counted as it's written: quotes and tables can grow far past the page they're in.
- `tree-max = 1048576`: The most a page's tree may hold as it's parsed, its elements, their attributes and its texts counted together: a browser's rules copy unclosed elements, so a small page can ask for any number.
- `attributes-max = 1024`: The most attributes one element holds before a tag repeated after it, such as a second `<body>`, adds no more: each is looked for among all those before it.
- `redirects = 10`: The most redirects it follows for one page, as browsers do.
- `timeout-seconds = 30` and `connect-seconds = 10`: How long a page or a search may take, its body included, in seconds: a guard against a server that never answers or answers a byte at a time; the harness's own timeout for a call is longer. And how long connecting may take.
- `lookup-seconds = 3`: How long looking a name up here may take when the page is fetched through its owner's proxy, which resolves it itself, in seconds.
- `proxy-head-bytes = 4096`: How much is read of a proxy's answer when it's asked why it refused a page, in bytes: its status and its headers.
- `results = 5`: How many results a search gives when not asked; the most is `search`'s declared `count` maximum (`actions.toml`).
- `pages = 3` and `page-kept-seconds = 300`: How many of the last pages fetched are kept for their next parts, and for how long, in seconds: a page read a part at a time is fetched and converted once.
- `calls = 16`: The most calls answered at once: a round's calls, and a bound on the threads and pages a client that sends calls without end can make it hold.
- `conversions = 2`: How many pages are made markdown at once: a page's tree and its markdown take many times the page, so the rest wait their turn.
- `depth-max = 512`: The deepest a page's elements may nest for its markdown: far past any page of content, well within the stack. A deeper page is read as text.
- `said-max-bytes = 500`: The most it repeats of what a server said in an error, in bytes.
- `known-types = ["application/gzip", "application/octet-stream", "application/pdf", "application/zip", "audio/mpeg", "image/gif", "image/jpeg", "image/png", "image/webp", "video/mp4"]` and `known-encodings = ["br", "compress", "zstd"]`: The types and encodings an error names in the tool's own words. Any other is the server's to say, so it's fenced as a page's words are.
- `pinned-max = 1024`: The most hosts a pages client keeps pinned to the addresses they were checked at: past it, the next fetch makes a new client, with none.
- `brave-key-refused-status = 422` and `brave-key-refused-codes = ["SUBSCRIPTION_TOKEN_INVALID"]`: What Brave's search API answers an unknown key with, beside 401 and 403: a 422 whose error carries one of these codes.
- `reason-statuses = [402, 429, 503]`: The statuses whose answer may say why a search was refused: out of credit, too many, and out of service.
- `addresses.brave = "https://api.search.brave.com/res/v1/web/search"` and `addresses.tavily = "https://api.tavily.com/search"`: The search APIs' addresses, by the name `LNK_WEB_SEARCH` takes.

<!-- inventory:tool-limits:web:end -->

<!-- tool:where -->
## Where Web Works

Web works on Linux and macOS, in any harness, but
[fetch needs the agent's specification](#fetch-without-a-specification),
which not every harness sends.

<!-- tool:keeps -->
## What Web Keeps

Web's definition, with its search API key, is kept once for every
agent in `~/.lnk/safe/sandboxes/tools/web.json`, readable by you alone.
Fetched pages live only in the server's memory, for five minutes.
[`lnk sandbox tool remove web`](../../../../../../../security/sandbox/docs/tooling/sandbox/reach.md#call-a-tool-that-runs-outside)
removes Web and its key for every agent.

<!-- docs-tree:start -->

## Docs

### References

- [Web Tool Functions](functions.md): Every function the `web-tool` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them

### More

- [Developing](more/developing.md): `lnk-web-tool` is Link Web: an MCP server over stdio with two calls, `fetch` and `search`, for any harness to reach as a tool
- [Web Tool Command Line](more/command-line.md): `lnk-web-tool`'s command line is declared in the module's `actions.toml`, and its parser is generated from that file when the tool builds, so the commands a harness runs and the ones the tool reads can't differ
- [Decisions](more/decisions.md): How your agent reaches the web, and whose search it uses
- [Troubleshooting](troubleshooting.md): What to do when your agent's web tool doesn't search or fetch a page

<!-- docs-tree:end -->
