# Personal Finance

**Personal Finance is a readymade agent that reads your bank and card statements and sorts your spending.** Personal Finance checks the spending against your budget. Investor is where you put your money, and Personal Finance is how you spend it.

## Who Personal Finance Is For

Personal Finance is for anyone who wants to know where their money goes
and spend it on what matters to them. Every transaction lands in one
CSV that opens in any spreadsheet, sorted into categories you agree to.
Personal Finance says what it sees plainly and without judgment, and
works from a statement from any bank or card, and shows where the money
goes and what to change.

## Start Personal Finance

Bring Personal Finance in as [Readymade Agents](README.md#bring-one-in)
describes, which starts it, and ask it to set up your budget. Personal Finance
asks what you spend on each month and proposes a limit for each of its
starting categories, such as Dining and Subscriptions, which it saves
and says you can change. It sorts with those categories, so a gym
membership counts as a subscription and a cafe as dining.

```sh
lnk agent create personal-finance --from personal-finance
lnk agent chat --agent personal-finance
```

## Bring Your Statements

**You choose how your statements reach Personal Finance.** Put each
statement in `statements/` in its files folder, such as
`~/Link/Agents/personal-finance/home/statements`, and ask Personal
Finance to read it. Personal Finance reads CSV, OFX, QIF, and PDF, and
keeps each file as it came.

### Your Bank's or Card's Export

Most banks and card issuers let you download transactions from their
website or app, under statements, activity, or export. CSV is the
easiest for Personal Finance to read, and a PDF works too.

### Exports From Your Aggregator

Budgeting apps and services that connect to your banks can usually
export every account as one CSV. Personal Finance reads that file as it
reads a bank's, so one export covers every account.

## What Personal Finance Comes With

Personal Finance runs on Link Harness and stays awake, so its weekly
check and monthly review fire without you. It recommends a low intelligence model.
You choose its model service at the first start. Its tools are file,
scheduler, and run, for Python that totals spending exactly, in the
shell and Python its sandbox file allows.

### Skills

Three skills hold its method. `import-statement` reads a statement,
skips what's already there, and sorts each transaction by your rules.
`check-budget` says each category over its limit or on pace to go over.
`monthly-review` compares a month with its budget and the three before,
and names new or rising subscriptions.

### Files

Personal Finance keeps `transactions.csv` for every transaction,
`budget.csv` for each category's monthly limit, `rules.csv` for how
each payee is sorted, and `accounts.csv` for each account by the name
you choose. Each month's review is a Markdown file in `reviews/`.

## What Personal Finance Can Reach

Personal Finance's sandbox writes only its files folder and its own
instructions and skills. Personal Finance runs Python and reaches its
hosted model through its proxy. Personal Finance holds no bank's
secret, reaches no bank, and never writes down an account number,
password, or code.

## Make Personal Finance Your Own

**One instruction makes the budget yours.** A savings goal, a rule such
as paying yourself first, or the categories your household uses goes in
Personal Finance's instructions, and every check follows it.
[Prepare an Agent](../../../../modules/agents/agent/docs/agents/share/worth-sharing.md)
shows how to change each part.

## Contribute Here

**A reader for your bank's export makes Personal Finance better for
everyone.** Each skill is a folder of instructions in the agent's
`agent/skills/`, and [How Each Agent Is Kept](README.md#how-each-agent-is-kept)
shows where Personal Finance's files live and how a release packs them.
Send us the export your bank makes.
