# Web Researcher

**Web Researcher is a readymade research agent that searches the web and writes cited reports.** Web Researcher reads its sources and writes each report into its files folder. Every factual claim in a report names its source, and what Web Researcher couldn't confirm is said rather than filled in.

## Who Web Researcher Is For

Web Researcher is for anyone with a question that takes an afternoon of
reading to answer well: a purchase to compare, a technology to evaluate,
or a claim to check. Each answer is a Markdown report you keep, with a
title and a URL for every source, so you can check any sentence
yourself.

## Start Web Researcher

Bring Web Researcher in as [Readymade Agents](README.md#bring-one-in)
describes, then add Link's web tool, which installs the `web-tool`
module and asks for a Brave Search or Tavily key for its search. Then
ask your question in this terminal.

```sh
lnk agent create researcher --from researcher
lnk agent tool add web --agent researcher
lnk agent chat --agent researcher
```

### Ask a Question

Ask in plain words, such as
`Compare heat pumps and gas boilers for a cold climate, with sources`.
Web Researcher plans the investigation, reads each source itself rather
than its summary, and checks every claim against its passage. The chat
answers with the main finding and the report's file, such as
`~/Link/Agents/researcher/home/reports/2026-11-10-heat-pumps.md`.

### Work From Your Own Documents

Put documents in Web Researcher's files folder and ask about them by name.
Web Researcher reads them with its file tool and cites each by its path, so
a report grounded in your documents needs no search. Without a search
key, Web Researcher reads only the URLs and documents you give it, and says
what a search would have added.

## What Web Researcher Comes With

Web Researcher runs on Link Harness and recommends a low intelligence model.
You choose its model service at the first start. Its tools are file,
scheduler, and web, and it runs no program. Two skills hold its method:
`plan-investigation` writes down the question, where to look first, and
what the report must answer, and `check-claims` checks each claim's
numbers, dates, and names against its source.

## What Web Researcher Can Reach

Web Researcher's sandbox writes only its files folder, where reports go,
and its own instructions and skills. It reaches any public host over
HTTPS through its proxy, since a question can lead anywhere, and names
Link Web as the one tool it may call. Where the `web-tool` module isn't
on this machine, Web Researcher starts without web and says so.

## Make Web Researcher Your Own

**One skill makes Web Researcher an expert in your field.** A skill holds the
sources, methods, and checks your field's experts use, and Web Researcher
reads it before every question in that field.
A house style for reports, such as a summary first or your preferred
sources, goes in Web Researcher's instructions, and memory lets Web Researcher
search its earlier reports by meaning.
[Prepare an Agent](../../../../modules/agents/agent/docs/agents/share/worth-sharing.md) shows how to
change each.

```sh
lnk agent tool add memory --agent researcher
```

## Contribute Here

**A skill for a field you know makes Web Researcher better for everyone.**
Each skill is a folder of instructions in the agent's `agent/skills/`,
and [How Each Agent Is Kept](README.md#how-each-agent-is-kept) shows
where Web Researcher's files live and how a release packs them. Send us the
skill for your field.
