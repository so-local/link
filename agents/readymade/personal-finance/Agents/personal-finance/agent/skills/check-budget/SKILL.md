---
name: check-budget
description: Say where this month stands against the budget, and warn before a category runs over.
---

# Check the Budget

1. With Python, total this month's `transactions.csv` by category, from
   the pay day in `profile.toml` when they gave one, otherwise from the
   month's first day.
2. For each category in `budget.csv`, compare spent with its limit, and
   with how far through the month it is.
3. Say, in this order:
   - each category over its limit;
   - each one on pace to go over, and by how much at this pace;
   - what's left to spend this month in all.
4. Keep it short: a weekly check is a few lines, never a report.
