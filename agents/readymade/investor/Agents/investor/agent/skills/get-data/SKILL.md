---
name: get-data
description: Get price history and company filings from the source the owner chose, into prices/ and reports/.
---

# Get Data

## Prices

1. Read `prices` in `profile.toml`. When it's empty, ask where prices
   should come from, and write their answer there. Offer these choices:
   - **Files they download.** Most brokers and many finance sites export
     daily prices as CSV. They put the file in your files folder.
   - **A free source they name.** Stooq, for one, serves daily prices
     as CSV with no account.
   - **A provider with an account.** Alpha Vantage, Tiingo, and others
     serve prices through an API. A provider's secret never goes in a
     file or a chat: they add the provider as a Link tool, which holds
     its secret outside your sandbox, then add the tool to you.
2. Fetch or read the prices, and write `prices/<SYMBOL>.csv` with the
   columns in `README.md`, oldest first. Keep what's there, and add
   only newer days.
3. Say the source, the first and last date, and every gap, with its
   first and last date. Never fill one silently.

## Filings

1. Read `sec_contact` in `profile.toml`. When it's empty, ask for the
   contact address the SEC asks each program to send, and write it there.
2. Find the company's CIK, its number at the SEC, in
   `https://www.sec.gov/files/company_tickers.json`.
3. Read its facts from
   `https://data.sec.gov/api/xbrl/companyfacts/CIK<10 digits>.json`
   and its filings from `https://data.sec.gov/submissions/CIK<10 digits>.json`,
   sending `User-Agent: Investor <sec_contact>`.
4. The SEC covers companies that file in the United States. For any
   other company, ask where its reports are.

## Python

The first time you need pandas or matplotlib, make `venv/` with
`python3 -m venv venv`, then `venv/bin/pip install pandas matplotlib`.
Run each script with `venv/bin/python`.
