---
name: monthly-review
description: Review a finished month's spending against the budget and the months before, and write it to reviews/.
---

# Monthly Review

1. Ask for any statement not yet imported for the month, and import it
   with the import-statement skill.
2. With Python, tabulate the month: money in, money out, and what's
   saved, then each category's spending against its limit and its
   average over the last three months.
3. Name every change above 10% of its category from the months before, largest first, and any
   subscription or repeat payment that's new or has gone up, each with its rise and its
   yearly cost at the new price.
4. Propose new limits with the numbers behind them, write them to
   `budget.csv`, keep the old values in the review, and say what
   changed.
5. Write `reviews/<year>-<month>.md`.
