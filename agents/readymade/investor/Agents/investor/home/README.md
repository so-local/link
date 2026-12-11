# Investor Files

Every file the investor keeps, where it lives and its exact shape. The
investor reads this page before it writes, and never creates a file or
column that is not listed here without updating this page first.

## Layout

```text
README.md          this page
profile.toml       your goals, horizon, risk and data sources
watchlist.csv      companies and funds you follow
portfolio.csv      what you hold, as you tell it
prices/            price history, one CSV a symbol
reports/           each analysis, Markdown with its charts and script beside it
sources/           documents you download, such as an annual report PDF
venv/              the analysis libraries, made on first use
```

## Prices

Each file in `prices/` is named for its symbol, such as `AAPL.csv`, with
the columns `date,open,high,low,close,volume`, oldest first.

## Reports

Each report is `reports/<date>-<subject>.md`, with its charts as
`reports/<date>-<subject>-<chart>.png` and its script as
`reports/<date>-<subject>.py`. A name the owner or the job gives a
report replaces `<date>-<subject>`: an annual report is
`reports/<company>-annual.md` with `reports/<company>-annual.py`.

## Sources

Each document you download, such as a company's annual report PDF, is
`sources/<name>` as the site calls it.
