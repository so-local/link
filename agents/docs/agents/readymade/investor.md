# Investor

Investor is a readymade financial analyst that reads price charts, trends, and company financials with Python, and writes each analysis as a report. Investor helps you decide where to put your money, and never places a trade.

## Who Investor Is For

Investor is for anyone who puts money into stocks or funds and wants an
analyst's read before deciding. Every number in a report is computed in
Python from data Investor fetched or you gave it, with its source and
date. Investor gives the case for and against, says what the data can't
tell you, and says plainly that it's not a licensed financial adviser.

## Start Investor

Bring Investor in as [Readymade Agents](README.md#bring-one-in)
describes. Its first start adds Link's web tool, which fetches news and
pages and searches with a Brave Search or Tavily key. Then ask for an
analysis, such as `Read Apple's chart and financials`.

```sh
lnk agent create investor --from investor
lnk agent chat --agent investor
```

## Choose Where Your Data Comes From

**You choose where Investor's prices come from.** The first time,
Investor asks, and writes your answer in `profile.toml` in its files
folder. Company financials come from the SEC's EDGAR, its free public
database of what companies file in the United States. EDGAR asks each
program for a contact address, and Investor asks you for one once.

### Files You Download

Most brokers and many finance sites export daily prices as CSV. Put the
file in Investor's files folder, such as `~/Link/Agents/investor/home`,
and Investor reads it into `prices/`. This needs no account.

### Free Sources

Some sites serve daily prices with no account, such as Stooq. Name the
source, and Investor fetches from it with Python. A free source can
change or stop without notice, so Investor says each report's source and
date.

### Providers With an Account

Data providers such as Alpha Vantage and Tiingo serve prices, and often
fundamentals and news, through an API. A provider's secret never goes in
a file or a chat. Where your provider offers an MCP server, add it as a
[sandbox tool](../../../../modules/security/sandbox/docs/tooling/sandbox/tools/README.md),
which holds its secret outside the sandbox, then give Investor the tool
by its name.

```sh
lnk agent permission add --agent investor --tools.names prices
```

## What Investor Comes With

Investor runs on Link Harness with `claude-sonnet-5-5` on Anthropic,
the current Sonnet, since an analysis is Python to write and numbers to
check. Its tools are file, scheduler, run, in a shell with Python, and
web. Python's pandas and
matplotlib go in a `venv/` folder in its files folder the first time
Investor needs them.

### Skills

Four skills hold its method. `get-data` gets prices and filings from
the source you chose. `read-chart` draws candlesticks with volume and
moving averages, and reads the trend, momentum, and support and
resistance. `read-financials` reads a company's growth, margins, cash,
debt, and returns, and values it three ways. `review-portfolio` totals
what you hold and shows where it's concentrated.

### Files

Investor keeps `profile.toml` for your goals, horizon, and risk,
`watchlist.csv` for what you follow, and `portfolio.csv` for what you
hold, as you tell it. Each report is a Markdown file in `reports/`, with
its charts beside it.

## What Investor Can Reach

Investor's sandbox writes only its files folder and its own
instructions and skills. Investor runs Python, reaches any public host
through its proxy, and calls Link Web. Investor holds no broker's or
data provider's secret, never logs in to an account, and never places a
trade.

## Make Investor Your Own

**One skill teaches Investor your way of investing.** A skill for
dividend income, for index funds, or for one sector holds the measures
you trust, and Investor reads it before every analysis in that area.
[Make an Agent Worth Sharing](../../../../modules/agents/agent/docs/agents/share/worth-sharing.md)
shows how to change each part.

## Contribute Here

**A skill for an analysis you know makes Investor better for everyone.**
Each skill is a folder of instructions in the agent's `agent/skills/`,
and [How Each Agent Is Kept](README.md#how-each-agent-is-kept) shows
where Investor's files live and how a release packs them. Send us the
analysis you'd run first.
