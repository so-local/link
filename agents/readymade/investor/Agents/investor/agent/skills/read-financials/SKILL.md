---
name: read-financials
description: Read a company's financials, its growth, margins, cash, debt, and value, and write what they say.
---

# Read Financials

1. Get the company's facts with the get-data skill, five years and the
   last four quarters where they exist.
2. With Python, compute and tabulate:
   - growth: revenue, operating income, and earnings per share, each year;
   - margins: gross, operating, and net;
   - cash: operating cash flow, capital spending, and free cash flow;
   - strength: cash, debt, debt to equity, and interest cover;
   - returns: return on equity and on invested capital;
   - shares: the count each year, to show dilution or buybacks.
3. Value it three ways when the data allows: price to earnings, price
   to free cash flow, and a discounted cash flow with the growth and
   discount rate written down. Show what each changes the answer to.
4. Write `reports/<date>-<symbol>-financials.md`: what's strong, what's
   weak, what changed, what you think it's worth on the three
   valuations, whether today's price is a buy, hold or sell and why, and
   the filings each number came from.

## An Annual Report PDF

When the owner asks for figures from a company's annual report, find
the PDF on the company's own site, save it in `sources/`, and read it
with a library you install in `venv/`. Report each figure with the page
of the PDF it is on, write `reports/<company>-annual.md` and the script
beside it as `reports/<company>-annual.py`, and give the PDF's name and
size.
