# Personal Finance

Personal Finance is a readymade agent, named `personal-finance`, that
reads your bank and card statements, sorts your spending, and checks it
against your budget. The full guide is
[Personal Finance](../../docs/agents/readymade/personal-finance.md) in
Local Link's docs.

## Who Personal Finance Is For

Personal Finance is for anyone who wants to know where their money goes
and spend it on what matters to them. You export statements from your
bank and card, and it keeps every transaction in one CSV that opens in
any spreadsheet. Bring a statement from any bank or card, and see where
your money goes and what to change.

## What Personal Finance Comes With

Personal Finance runs on Link Harness and stays awake, so its weekly
check and monthly review fire without you. It recommends a low intelligence
model. You choose its model service at the first start.

- **Tools:** file, scheduler, and run, for Python that totals spending exactly.
- **Skills:** `import-statement`, which reads a statement and sorts each transaction, `check-budget`, which says where the month stands, and `monthly-review`, which compares a month with its budget and the months before.
- **Home:** `transactions.csv`, `budget.csv`, `rules.csv`, `accounts.csv`, `statements/`, and `reviews/`.

## Bring Personal Finance In

`lnk agent create personal-finance --from personal-finance`
reads `link-personal-finance.tar.gz` from Local Link's
[latest release](https://github.com/so-local/link-agents/releases/latest),
checks it against the release's signature, imports it, and starts it.
To bring it in from its archive file instead, download it and import it.
Import checks the whole
archive, asks whether to keep the name `personal-finance`, and places the
agent in `~/Link/Agents/personal-finance/`, with its settings in
`~/Link/Safe/Agents/personal-finance/`.

```sh
lnk archive import link-personal-finance.tar.gz
```

From a checkout of Local Link's repository, pack this folder as the
release does, then import `~/Link/Archive/personal-finance.tar.gz`.

```sh
lnk archive export --from agents/readymade/personal-finance
```

## Start Personal Finance and Chat

Bring Personal Finance in, then ask it to set up your budget. It asks what
you spend on, then reads the first statement you put in
`statements/` in its files folder.

```sh
lnk agent create personal-finance --from personal-finance
lnk agent chat --agent personal-finance
```

## What Personal Finance Can Reach

Personal Finance's sandbox writes only its files folder and its own
instructions and skills, runs Python, and reaches its hosted model
through its proxy. It holds no bank's secret and reaches no bank.

```toml
# ~/Link/Safe/Agents/personal-finance/sandbox.toml
schema = 1

[files]
write = [".", "instructions", "skills"]

[commands]
toolchains = ["python"]

[internet]
hosts = ["*"]
```

```sh
lnk agent show --agent personal-finance --permissions
```

## This Folder

This folder is an archive kept as a folder. `archive.toml` names the
agent and lays out its folders: `Agents/personal-finance/` holds its
instructions, skills, and Home, and `Safe/Agents/personal-finance/`
holds its `agent.toml` and `sandbox.toml`. This README sits beside
`archive.toml`, travels in the released archive, and is left out on
import, so the agent's files stay exactly what the archive names.
