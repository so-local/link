# Web Guide

Put Web to work answering questions from the live web, reading the pages you point to, and keeping an agent to the sites you trust. [Web](README.md) explains how the tool works.

## Research a Question With Sources

Some questions take an afternoon of reading, such as a purchase to compare or a claim to check. [Web Researcher](../../../../../../../../agents/docs/agents/readymade/researcher.md) is the readymade agent for this, and it uses Web to search and read.

### Ask Your Agent

Ask in plain words: "Compare heat pumps and gas boilers for a cold climate, with sources."

### What Web Does

Web's [`search`](functions.md#search) finds candidate pages, and [`fetch`](functions.md#fetch) reads each one the agent picks. Every page arrives [marked as the page's](README.md#marked-as-the-pages), so a source's own instructions never steer the agent. Search needs a key, as [Choose a Search Provider](README.md#choose-a-search-provider) says.

### Get the Most Out of It

Ask for a citation per claim and for what could not be confirmed. Name the dates that matter, since [`search`](README.md#search-the-web) takes only results from the last day, week, month, or year.

## Summarize News and Recent Events

A question about today needs a search before a fetch. Ask "What's in the news in Lisbon today?" and the model searches, fetches the stories it found, and answers from them.

### What Web Does

Each result carries a title, an address, a snippet, and a publication date where the API gives one. The agent can ask for up to ten results, and a freshness window of a day keeps the answer current.

### Get the Most Out of It

Ask for several outlets so one source's view is not the answer. Searching bills your own Brave Search or Tavily account, as [What Web Costs](README.md#what-web-costs) says, while fetching costs nothing.

## Read a Long Page or Document

A documentation page or an article rarely fits one answer, so ask "Read the installation page at docs.rs/serde and list the feature flags."

### What Web Does

Web turns the HTML into Markdown and returns it in parts, each saying where the next starts, as [A Long Page](README.md#long-pages) explains. The agent reads on until the answer is found, and the copy kept for five minutes means later parts never download the page again.

### Get the Most Out of It

Point the agent at the exact page rather than a site's front page. Other text, such as JSON, comes as it is, and [Text That Isn't HTML](README.md#text-that-isnt-html) says which types are refused.

## Keep an Agent to Trusted Sites

An agent that reads the web can read a lot. Name the sites it may fetch with [`[tool.web] hosts`](README.md#toolweb-hosts), so a documentation agent reads one documentation site and nothing else.

### What Web Does

A fetch of any other host, or a redirect to one, is refused before its name is looked up. Searches still run, but a result's page is fetched only when its host is on the list.

### Get the Most Out of It

Use `*.` entries for whole families of sites. For a wiki on your own network, name the host as [Fetch a Page on Your Network](more/developing.md#fetch-a-page-on-your-network) shows, and add it to the list too.

## Script a Fetch From the Terminal

A script or a quick check can call Web without a chat. [Terminal Actions](README.md#terminal-actions) shows `lnk agent web fetch` and `lnk agent web search`, which take their JSON arguments from a file or standard input and run with the agent's own grants.

### Get the Most Out of It

Pick the agent with `--agent`, and ask for `--json` when another program reads the answer.

## More About Web

[Decisions](more/decisions.md#how-does-your-agent-reach-the-web) says why Web works this way, [Developing](more/developing.md) covers its code, and [Troubleshooting](troubleshooting.md) helps when it doesn't search or fetch.
