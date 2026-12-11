# Personal Finance Files

Every file the personal finance agent keeps, where it lives and its
exact shape. The agent reads this page before it writes, and never
creates a file or column that is not listed here without updating this
page first.

## Layout

```text
README.md            this page
profile.toml         your currency, pay day, and time zone
accounts.csv         each bank account and card, by a name you choose
budget.csv           each category's monthly limit
transactions.csv     every transaction, from your statements
rules.csv            how a payee's transactions are sorted
statements/          the statement files you put here, kept as they came
reviews/             each month's review, Markdown
venv/                a library for PDF statements, made on first use
```

## Transactions

`transactions.csv` holds one row a transaction, with the columns
`date,account,payee,amount,category,statement`. A purchase is negative
and money in is positive, in `profile.toml`'s currency. `statement` is
the file in `statements/` the row came from.

## Categories

Until `budget.csv` holds their own, every transaction gets one of these
categories, so a first month reads the same way for everyone:

- **Housing:** rent, a mortgage, and the home's insurance.
- **Groceries:** supermarkets and food shops.
- **Utilities:** power, water, gas, internet, and the phone bill.
- **Transport:** transit, fuel, parking, taxis, and rideshares.
- **Dining:** restaurants, cafes, coffee, bars, and takeaway.
- **Subscriptions:** a charge that repeats for as long as they keep it,
  such as streaming, cloud storage, an app, or a gym membership.
- **Shopping:** clothes, things for the home, and other purchases.
- **Health:** a doctor, a pharmacy, and health insurance.
- **Travel:** flights, hotels, and holidays.
- **Transfer:** money moved between their own accounts, such as a card
  payment from checking (both rows) or a move to savings. It is never
  spending or income, and reviews total it on its own line.
- **Other:** anything none of these fits.
- **Income:** money in, such as pay.

Once they agree to categories of their own in `budget.csv`, those are
the list.
