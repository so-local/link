# Delivery Protocol

The Discord adapter’s delivery commands connect a shared hosting process to its native service. These commands are run by Link; the normal connection workflow stays in the [guide](../README.md).

## Held for many bots

On this computer, your agent's bridge holds its bot's Gateway, Discord's
websocket, for as long as the agent runs. A machine that packs agents,
which runs one only while it answers, holds the Gateways for it instead,
with three commands of `lnk-discord`.

### Hold the Gateways

`lnk-discord hold` holds many bots' Gateways in one process, with the
bridge's intents, and writes each message one gets. A connection that
drops resumes its session, and Discord sends what it missed. One
Discord refuses for good (the token wrong or revoked, an intent the bot
may not have) is said to be refused, not just down, until the token
changes. It answers nothing and sends nothing.

### Sift each message

`lnk-discord sift` reads each message without the token. One from
anyone you didn't allow, or from the bot itself, is dropped (the bot
known by its `bot_id`, which connecting kept from Discord's
`/users/@me`, so nothing reads the token to learn it), and yours
is kept, as the bridge keeps it (in a server, only a mention of the
bot). So is anyone's mention of the bot in a channel the agent is
shared with, as theirs, by the channels its line names as it comes.

### Pairing Its Owner by a Code

A bot whose host holds its token answers its owner alone, once paired
by a single-use code the host gives when the bot connects. Its settings then
carry `"pairs": true`, with `allowed_users` empty until the owner pairs.
`sift` takes direct messages alone, each named by its sender's user ID:

- **A code:** a direct message from someone not yet allowed that is a
  code alone, one word of letters and digits 16 to 64 long, plain or in
  Discord's code, bold or spoiler styling (`src/pairing-code.toml`), is
  answered `{"pair": {"chat": "<user ID>", "code"}}`. Whatever holds
  the bot checks the code and, where it's the owner's, allows that user
  ID.
- **The owner's messages:** a direct message from the user ID allowed
  is taken, its chat that ID.
- **Anything else:** another person's message, a server's message, a
  mention among them, and the bot's own are dropped.

`lnk-discord send` posts to a user ID that `allowed_users` names in the
bot's direct message with them, opening it first, as it posts to your
direct message channel.

### Answer it

`lnk-discord receive` answers your message, or a shared channel's, as the
bridge does, over Discord's HTTP API, never through the process holding
the Gateway: the agent shown typing, its answer written in as it comes.

### When Discord refuses

When Discord refuses the bot's token, `receive` and `lnk-discord send`
each say so as a failure of its own, apart from any other. So does an
answer Discord refuses, its channel gone or the bot blocked or kept out
of it.
