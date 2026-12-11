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
3. Name the three largest changes from the months before, and any
   subscription or repeat payment that's new or has gone up, each with its rise and its
   yearly cost at the new price.
4. Ask whether a limit should change, and write `budget.csv` only once
   they say yes.
5. Write `reviews/<year>-<month>.md`.
