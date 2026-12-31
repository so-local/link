# Troubleshooting

What to do when your agent's [web tool](README.md) doesn't search or fetch a page. Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk agent show
```

## Your agent has no `web__search`

The tool was added without a search key, so it offers only `fetch`.
Add the tool again with a key: [`lnk agent tool add web`](../../../../../../agent/docs/agents/README.md#tools), and paste it.

## "search API refused the key"

The API rejected the credential. Check its validity and access to Brave
Search or Tavily, then add Web again with the corrected key.

### "refused the search" or "too many searches for now"

The search service reached a limit or is out of service. Where it gives a
reason, the error holds it as the service's own words, with how long to
wait. Otherwise wait for your plan's limit to reset.

## "on this machine or its networks"

The page is local, on this computer or your network, which the tool
fetches only from a host you name. The refusal gives the command that
names it, with the hosts the tool reaches already kept, and the next
fetch reaches it with no restart:

```sh
lnk sandbox tool add web --add fetch -- lnk-web-tool serve --private-host 127.0.0.1
```

`--tool.web.hosts` never lifts it: that list narrows which sites Web
fetches, and a page on your own network also needs `--private-host`.
[Fetch a Page on Your Network](more/developing.md#fetch-a-page-on-your-network)
says more.

## "isn't a host the agent's spec lets this tool fetch"

Your agent's [`[tool.web] hosts`](README.md#toolweb-hosts) doesn't list
the site. The refusal gives the [`lnk agent start --tool.web.hosts`](../../../../../../agent/docs/agents/README.md#start-your-agent)
command that adds it, every host on the list named again, since the
flag's hosts replace the list.

## "didn't resolve" or "timed out"

The page's name took too long to look up, or the page too long to
answer: a fetch has 30 s for all of it. The error says which, and a
refused connection or a certificate the tool doesn't trust says so too.
Check the address, or try again once the site answers.

## "Through Your Proxy" in an Error

On a machine that reaches the internet only through a proxy (`HTTPS_PROXY`
set, as a company's network does), a name this machine can't look up is
sent to the proxy, which looks it up. An error saying a page was fetched
"through your proxy" with its address means that proxy refused the page
or couldn't reach it, and never that the name doesn't resolve. Where the
proxy says why, the error gives its status, how long it asks you to wait,
and its own words. Ask the proxy's owner whether it lets the host through. A name `NO_PROXY` lists is
looked up here and never sent to the proxy.

## "is application/pdf, not a page of text"

Link Web reads only text, and refuses a PDF or an image by the type its
server says, before any of it is downloaded. A type the tool doesn't know
is shown inside a fence, as the server's words.

### "came compressed as br"

The server compressed the page in a way the tool didn't ask for and
doesn't undo. It undoes only gzip and deflate. Fetch the page from a
server that sends it as it is, or in one of those.

## "redirected to an address that wasn't read"

The page sent the tool on to an address it doesn't fetch or that failed,
shown inside a fence with the reason, since the server chose it. Ask your
agent to fetch that address itself, and the refusal names what allows it.

## "only its start is here"

The page's Markdown, its elements or the time to write them passed the
tool's limits, which [Pages Too Much to Write Out](README.md#pages-too-much-to-write-out)
explains. The start of the page is read, and its later parts end there.
Where the line says the time ran out, a new fetch may read more.

## Each call asks you first

A manually registered tool may require approval for each call. Review
its definition with [`lnk sandbox tool list`](../../../../../../../security/sandbox/docs/tooling/sandbox/tools/README.md#tools-and-asking); the [manual setup](more/developing.md#by-hand)
shows how to register the provider with `--add fetch --add search`.
These flags belong to [`lnk sandbox tool add`](../../../../../../../security/sandbox/docs/tooling/sandbox/reach.md#call-a-tool-that-runs-outside), rather than
`lnk agent tool add`.
