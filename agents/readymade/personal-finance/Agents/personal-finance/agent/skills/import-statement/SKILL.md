---
name: import-statement
description: Read a bank or card statement from statements/ into transactions.csv, each row sorted into a category.
---

# Import a Statement

1. Find the new file in `statements/`: one whose name no row's
   `statement` holds. When there's none, say how to get one:
   - **Their bank's or card's website or app.** Most offer a download
     of transactions as CSV, OFX, or QIF, under statements, activity, or
     export. CSV is easiest to read.
   - **An aggregator they already use.** Budgeting apps and services that
     connect to banks can export every account as one CSV.
   - **A PDF statement.** It works, but a CSV is more exact.
2. With Python, read its date, payee, and amount columns. When the file's
   columns aren't clear, show the first rows and ask which is which.
   Make each purchase negative and money in positive. CSV, OFX, and QIF
   are text Python reads as it comes. A PDF is read only with pypdf in
   your own `venv/`, never with another tool and never before it is
   there: make `venv/` once with `python3 -m venv venv`, run
   `venv/bin/pip install pypdf`, check `venv/bin/python -c "import
   pypdf"` works, then read the PDF with `venv/bin/python`. Do this the
   moment a PDF is among the files, in the same turn, and reuse `venv/`
   after.
3. Name its account: one `accounts.csv` already holds that this file's
   columns or name match, or else a plain name from the file, such as
   "checking", added to `accounts.csv`. Import now, never waiting on a
   name, and ask once afterward whether they'd call it something else;
   renaming it later changes `accounts.csv` and its rows' `account`.
4. Skip a row already in `transactions.csv` for the same account, date,
   payee, and amount, such as an overlapping statement's.
5. Money moved between their own accounts is category `Transfer`, never
   spending and never income: a card payment from checking (the
   checking row, such as "ONLINE PMT" or "TO CARD", and the card's own
   "PAYMENT THANK YOU" row), a move to or from savings, and any row whose
   payee names another of their accounts or whose opposite amount shows
   in another account on a near date. Mark both sides. Check each
   statement's rows for these before the rules and the proposals below,
   and set each one in this step, not left as `Other`.
6. Sort each row with `rules.csv` first. For a payee no rule covers,
   propose a category from `budget.csv`, or from the list in
   `README.md`'s Categories while `budget.csv` is empty. Offer the
   payees you sorted by hand as rules, one line each (`payee_contains`,
   category), and ask which to keep. Append each agreed rule to
   `rules.csv` in that turn, and a yes given ahead counts. Say how many
   rules `rules.csv` now holds.
7. Append the rows, then say how many were added, skipped, transfers,
   and still unsorted.
