# Web Researcher

Web Researcher is a readymade research agent that searches the web, reads
its sources, and writes a cited report into its files folder. The full
guide is [Web Researcher](../../docs/agents/readymade/researcher.md) in Local Link's docs.

## Who Web Researcher Is For

Web Researcher is for anyone with a question that takes an afternoon of
reading to answer well: a purchase to compare, a technology to
evaluate, or a claim to check. Every factual claim in a report cites its
source by title and URL, conflicting sources are told apart, and what
Web Researcher couldn't confirm is said rather than filled in.

## What Web Researcher Comes With

Web Researcher runs on Link Harness, stays awake, and reads no repository's
instructions. It recommends a low intelligence model. You choose the model service at its first start.

- **Tools:** file for your documents and its reports, scheduler, and web, which fetches pages and searches with a Brave Search or Tavily key.
- **Skills:** `plan-investigation`, which plans the question and when the report is done, and `check-claims`, which checks each claim against its source.
- **Reports:** Markdown files in `reports/` in its files folder, such as `reports/2026-11-10-heat-pumps.md`.

## Bring Web Researcher In

`lnk agent create researcher --from researcher`
reads `link-researcher.tar.gz` from Local Link's
[latest release](https://github.com/so-local/link-agents/releases/latest),
checks it against the release's signature, imports it, and starts it.
To bring it in from its archive file instead, download it and import it.
Import checks the whole
archive, asks whether to keep the name `researcher`, and places the agent in
`~/Link/Agents/researcher/`, with its settings in `~/Link/Safe/Agents/researcher/`.
Nothing is installed, connected, or started until you say so.

```sh
lnk archive import link-researcher.tar.gz
```

From a checkout of Local Link's repository, pack this folder as the
release does, then import `~/Link/Archive/researcher.tar.gz`.

```sh
lnk archive export --from agents/readymade/researcher
```

## Start Web Researcher and Chat

Bring Web Researcher in, then add Link's web tool, which installs the
`web-tool` module and asks for a search key. Without the key, Web Researcher
reads only the URLs and documents you give it. Then ask a question, such as
`Compare heat pumps and gas boilers for a cold climate, with sources`.

```sh
lnk agent create researcher --from researcher
lnk agent tool add web --agent researcher
lnk agent chat --agent researcher
```

## What Web Researcher Can Reach

Web Researcher's sandbox writes only its files folder and its own
instructions and skills, reaches the internet over HTTPS through its
proxy, and calls Link Web. Web Researcher runs no program.

```toml
# ~/Link/Safe/Agents/researcher/sandbox.toml
schema = 1

[files]
write = [".", "instructions", "skills"]

[internet]
hosts = ["*"]

[tools]
names = ["web"]
```

```sh
lnk agent show --agent researcher --permissions
```


## Make Web Researcher Your Own

**One skill makes Web Researcher an expert in your field.** An imported agent is yours. Edit its standing instructions in
`~/Link/Agents/researcher/agent/instructions/instruction.md`, or ask the agent
to, since its sandbox writes them. Add or remove skills and tools, and
change one key of its specification with a field flag on
`lnk agent start`, which the agent keeps.

```sh
lnk agent skill list --agent researcher
lnk agent tool add memory --agent researcher
lnk agent spec show researcher
```

A house style for reports, such as a summary first or preferred sources, belongs in its instructions.
[Make an Agent Your Own](../../docs/agents/readymade/README.md#make-an-agent-your-own)
covers each change, and
[Export Your Agent](../../../modules/agents/agent/docs/agents/share/export.md)
shows how to export your version for others.

## This Folder

This folder is an archive kept as a folder. `archive.toml` names the
agent and lays out its folders: `Agents/researcher/` holds its instructions,
skills, and Home, and `Safe/Agents/researcher/` holds its `agent.toml` and
`sandbox.toml`. This README and the license files, `LICENSE-MIT` and
`LICENSE-APACHE`, sit beside `archive.toml`, travel in the released
archive, and are left out on import, so the agent's files stay
exactly what the archive names. The Home starts blank, with headings and
empty fields only, and fills as you talk to the agent.
