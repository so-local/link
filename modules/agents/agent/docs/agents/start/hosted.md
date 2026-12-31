# Agents on a Hosting Account

**A cloud account that hosts agents makes, runs and bills the agents there.** Commands you type here reach a hosted agent through the account's adapter.

```sh
lnk agent create work --on <account>
```

## Create on an Account

`lnk agent create work --on <account>` uses the account's harness and model
defaults, and makes no local copy. `lnk agent list` shows the agent there. A
box name after `--on` still [creates the agent on the box](create.md#create-on-a-box).
An account that answers with an ID an agent has or had here is refused,
since an agent's ID is its own for good.

### Create From an Archive

`lnk agent create fit --cloud <account> --archive fitness-coach.tar.gz` sends an
archive, the `.tar.gz` file [`lnk archive export`](../../../../../tooling/archive/docs/tooling/archive/README.md#export)
writes, to the account, which makes the agent from its settings,
instructions and skills. The archive travels whole as a transfer
through the account's adapter, before the call that creates the agent
names it.

### Left to Connect

An archive never carries a secret, so the agent made from it has none
of the connections it talked on. `lnk agent create` prints them under
Left to Connect, each connection and each of its secrets by name, such
as `telegram` and `telegram.token`, and never a value. Connect each one
there again with [`lnk agent connect`](../../../../connections/docs/agents/connections/README.md#connect-an-app).

### Archives an Account Refuses

The account reads the archive and may refuse it. `lnk agent create`
then makes nothing and prints the account's refusal in its own words.
On this computer, [`lnk archive import`](../../../../../tooling/archive/docs/tooling/archive/README.md#import) brings an archive
in instead, and `--archive` is refused.

## Every Command Goes There

Every command on an agent an account hosts, but the moves (`move`,
`backup`, `restore`), is one typed call of its action, sent through that
account's adapter (`agent-call`) to the account's own API, the agent
named by its ID. A command the account's API doesn't take is refused
by name before anything is sent, pointing to this machine or a box,
where it runs.

## Connecting a Hosted Agent

`lnk agent connect telegram --agent work` asks the account for a
pairing link, its `telegram.chat.connect` action, and prints the link
it answers. Opening it on your phone pairs your direct message with
the agent there. No token of yours is asked for.

### Discord and Slack

`lnk agent connect discord --agent work` reads the bot's token from
the variable the connection reads it from (`LNK_DISCORD_TOKEN`), or
asks for it without echo, and keeps it as a secret of yours on the
account. Slack's asks for its app's bot token and signing secret
(`LNK_SLACK_BOT_TOKEN`, `LNK_SLACK_SIGNING_SECRET`) and keeps them
together. Each then connects with that secret's ID.

### Secret Names

The secret's name is the connection's own and then the agent's ID in
capitals: `TELEGRAM_BOT_TOKEN_<ID>`, `DISCORD_BOT_TOKEN_<ID>`, or
`SLACK_BOT_TOKEN_<ID>`, declared once in the agent module for every
client that keeps it. Connecting the same agent again replaces it.

### Secrets Kept Already

`--secret secret:<id>` names a secret kept already instead, for any
connection: on Telegram, your own bot's token, which connects your own
bot rather than pairing with the account's. A call carries no input, so
a token is never a flag's value.

## Delete a Hosted Agent

`lnk agent delete` of an agent that a cloud account hosts goes to that
account, as every other command on it does. It asks first, and `--yes`
answers yes. The agent's
name or its ID, `agent:<id>`, chooses it. The account deletes the agent
and its files, and nothing on this computer is deleted but the note of
its move from here, so its name finds it no more. What it left here
when it moved stays its 30 days, and the delete says where and until when.
