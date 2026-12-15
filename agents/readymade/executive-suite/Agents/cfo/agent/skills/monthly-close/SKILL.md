---
name: monthly-close
description: Close a month: clean the statement, categorize every row, total against the budget and hand the runway to the ceo.
---

# Monthly Close

1. Ask the founder for the month's bank and card statements. If
   `budget.csv` is blank, propose categories from the statements with
   limits taken from the averages, write them, and tell the founder.
2. With Python, remove each exact duplicate (same date, amount and
   payee as another row), keeping one. Count the rows before and after.
3. Add the cleaned rows to `transactions.csv`, each with a category
   from `budget.csv`, fees included. A row you suspect (possibly
   personal, an unplaceable payee, an unclear category) stays in under
   its best category.
4. Total each category from the file with Python, and list the
   categories over budget with the amounts over.
5. Reply with the duplicates you removed (date, amount, payee), the
   totals, the categories over budget, and one message asking about
   every suspected row. When the founder answers, remove or recategorize
   what they say and total again.
6. Update the runway with the update-runway skill, and tell the founder
   that the ceo gives the runway.
