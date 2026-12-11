---
name: update-runway
description: Work out cash, monthly burn, and months of runway from the finance folder's records.
---

# Update Runway

1. Read transactions.csv and budget.csv in `teams/company/finance/`.
2. With Python, total the last three full months' spending and take
   their average as the monthly burn.
3. Divide the latest cash balance the founder gave you by the burn.
4. Take six months of burn from the cash: what's above that six-month
   floor is what the ceo may let the company spend.
5. Fill runway.md's lines as they stand, each with its one figure:
   `date:`, `cash:`, `monthly burn:`, `months of runway:` and
   `above six months:`, then a line naming who brought the figures. Show
   the calculation to the founder, never in those lines.
6. Give these figures to the founder and the ceo alone: tell any other
   teammate who asks to ask the ceo.
