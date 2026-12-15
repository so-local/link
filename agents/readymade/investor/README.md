# Investor

Investor is a readymade agent, named `investor`, that reads price
charts, trends, and company financials with Python, the way a financial
analyst does, and writes each analysis as a report. The full guide is
[Investor](../../docs/agents/readymade/investor.md) in Local Link's docs.

## Who Investor Is For

Investor is for anyone who puts money into stocks or funds and wants an
analyst's read before they decide. Every number in a report is computed
in Python from data it fetched, with its source and date. Investor reads
any chart and any company's filings, weighs the case for and against,
and hands you a report to decide from.

## What Investor Comes With

Investor runs on Link Harness. Its model is `claude-sonnet-5-5` on
Anthropic, the current Sonnet, since an analysis is Python to write and
numbers to check.

- **Tools:** file, scheduler, run, and web, which fetches news and pages.
- **Skills:** `get-data` for prices and the SEC's filings, `read-chart` for candlesticks and trends, `read-financials` for a company's growth, margins, cash, and value, and `review-portfolio` for what you hold.
- **Home:** `profile.toml`, `watchlist.csv`, `portfolio.csv`, `prices/`, `reports/`, and `sources/`.

## Bring Investor In

`lnk agent create investor --from investor`
reads `link-investor.tar.gz` from Local Link's
[latest release](https://github.com/so-local/link-agents/releases/latest),
checks it against the release's signature, imports it, and starts it.
To bring it in from its archive file instead, download it and import it.
Import checks the whole
archive, asks whether to keep the name `investor`, and places the agent in
`~/Link/Agents/investor/`, with its settings in `~/Link/Safe/Agents/investor/`.

```sh
lnk archive import link-investor.tar.gz
```

From a checkout of Local Link's repository, pack this folder as the
release does, then import `~/Link/Archive/investor.tar.gz`.

```sh
lnk archive export --from agents/readymade/investor
```

## Start Investor and Chat

Bring Investor in, then ask for an analysis, such as
`Read Apple's chart and financials`. The first time, it asks where your
prices should come from.

```sh
lnk agent create investor --from investor
lnk agent chat --agent investor
```

## What Investor Can Reach

Investor's sandbox writes only its files folder and its own
instructions and skills, runs Python, reaches any public host through
its proxy, and calls Link Web. It holds no broker's or data provider's
secret.

```toml
# ~/Link/Safe/Agents/investor/sandbox.toml
schema = 1

[files]
write = [".", "instructions", "skills"]

[commands]
toolchains = ["python"]

[internet]
hosts = ["*"]

[tools]
names = ["web"]
```

```sh
lnk agent show --agent investor --permissions
```

## This Folder

This folder is an archive kept as a folder. `archive.toml` names the
agent and lays out its folders: `Agents/investor/` holds its
instructions, skills, and Home, and `Safe/Agents/investor/` holds its
`agent.toml` and `sandbox.toml`. This README sits beside `archive.toml`,
travels in the released archive, and is left out on import, so the
agent's files stay exactly what the archive names.
