---
name: review-portfolio
description: Review what the owner holds, its value, spread, and risk, against their goals.
---

# Review the Portfolio

1. Read `portfolio.csv` and `profile.toml`. When the portfolio is
   empty, ask what they hold, and add a row a holding.
2. Get each holding's latest price with the get-data skill, and check
   each price file for splits, gaps and trade dates with no close, as your
   instructions say, before you total anything.
3. With Python, compute and tabulate:
   - each holding's value, gain or loss, and share of the whole;
   - the spread by sector, country, and asset kind;
   - the largest single holding and the top five's share;
   - each holding's yearly volatility, and the portfolio's.
4. Compare it with their goals, horizon, and risk. Say where it's
   concentrated and what to trim or add, to roughly what weights, with
   your reasoning and what would change your mind.
5. Write `reports/<date>-portfolio.md`.
