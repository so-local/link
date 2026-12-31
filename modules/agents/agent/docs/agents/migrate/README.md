# Migrate Your Agent

> Take Your Agent Anywhere, Keep Its History

**Migration moves an agent between Local Link, Hermes, OpenClaw, and DeepSeek.** Your agent keeps its files, memory, secrets, and
conversations wherever it goes, and the place it left stays whole.

```sh
lnk agent migrate
```

## Choose Where Your Agent Goes

With Hermes, OpenClaw, or DeepSeek already installed, the command above brings
your agent into Local Link. `--from` names the place an agent leaves (`link`,
`hermes`, `openclaw`, or `deepseek`), else the one install found on this
machine, and `migrate` asks you to name one when it finds several. `--to` names
where the agent goes, else Local Link. `--agent` names the agent that leaves
Local Link, or the agent `migrate` makes there, which otherwise takes the
harness's name.

```sh
lnk agent migrate --from openclaw
lnk agent migrate --from link --to hermes
lnk agent migrate --from openclaw --to hermes
```

## Review the Plan Before Anything Happens

`migrate` first says what it found, every stage of the move, and where each
part goes, naming everything the destination can't take. The plan lists every `.env` variable and stored key
with where each is sent, so check that before you confirm. You're asked about
each [schedule](schedules.md) and, with several agents, about each agent.

## See What Comes with Your Agent

Coming in, `migrate` copies the install's home, with the agent's workspace,
media, memory, conversations, and schedules you agree to, and runs the same
harness in Local Link's sandbox. A newer or older release of the harness works
too. The install reached your whole computer, and under Local Link the harness
writes only its home and your agent's files. Once the agent answers, you can
[switch harnesses](../harnesses/use/README.md) with
`lnk agent harness set link --agent <name>`.

### Keys and Secrets

A hosted model's key becomes the agent's model provider API key, kept as
`lnk agent start` keeps one, and the proxy adds it for the provider. A
key for a service Local Link knows is given to the agent sealed for the
API's one host. A bot's token goes to its channel. Any other secret is
left in the original, and the plan names the [`lnk secret create`](../../../../../security/secret/docs/config/secrets/README.md#create-a-secret) that
keeps it sealed and the [`lnk secret add`](../../../../../security/secret/docs/config/secrets/README.md#grant-access-to-a-secret)
that gives it.

### Several Agents and Chat Bots

Every OpenClaw agent folder and every Hermes profile becomes a Local Link agent
of the same name, and you can leave any out. `--agent` brings one alone. A
bot's token (Telegram, Discord, Slack) goes to Local Link's connection instead.
In a terminal, `migrate` ends by connecting the bot with the token given, so
you only confirm the bot is yours.

## Know What Each Destination Keeps

A destination takes what its native format can hold, and the plan names
the rest. Local Link keeps everything. Hermes writes supported
conversations into its own session database. OpenClaw and DeepSeek keep
the complete history beside their own sessions and send the latest of it
with your next message. OpenClaw doesn't take tool server definitions
from another harness. DeepSeek has no native memory, so the agent's
memory stays in its files.

## Know What Happens to the Old Install

`migrate` copies and never changes what it copies from: every file of the
original stays byte for byte as it was. Coming in, the original's background
service is stopped and kept from starting, since two would answer one bot.
Going out, the agent under Local Link stays in `lnk agent list`, stopped.

## Leave Local Link

A move out writes a native install, switching the agent
to that harness first if needed, and turns on the native service. Schedules,
bots, and secrets other than the model's key stay with the agent under Local
Link. The schedules don't run while the agent is out, and the agent's teams go
on without the agent. The native install
runs outside the sandbox, reaches your whole computer, and holds the model's
key as a plain value. A move to OpenClaw is refused while `~/.openclaw`
exists, and to DeepSeek while `~/.dsh` exists.

```sh
lnk agent migrate --from link --to hermes
```

## Go Back

Run the same command again to carry on a migration that stopped partway. To
undo a move in, delete the Local Link copy, which turns the original's service
back on. To undo a move out, start the kept agent, which turns the native
service off. [Resume or Undo a Migration](resuming.md) says what each keeps.

```sh
lnk agent delete main
lnk agent start --agent main
```

## Clear the Old Install

Once the agent answers in its new place, `--clean` clears what a migration
kept, naming every file first. An original is set aside for 30 days by
default, and a stopped Local Link agent is deleted, leaving the files the agent
works in. `--clean` works any time later.

```sh
lnk agent migrate --clean
```

## Look Up the Details

[How a Migration Works](how-it-works.md) says how keys are taken out of the
copy, what each harness keeps apart, and what `--clean` leaves in place.
[Decisions](decisions.md) says why migration copies and never changes. The
[command reference](../../more/reference/modules/agents/agent.md#lnk-agent-migrate) lists every flag.

<!-- docs-tree:start -->

## Docs

### Pages

- [How a Migration Works](how-it-works.md): Migration copies an agent, takes the keys apart and keeps the original
- [Native Schedules](schedules.md): Keep your agent's schedules when you migrate the agent to Local Link
- [Resume or Undo a Migration](resuming.md): Finish a migration that stopped partway, or undo one that finished

### More

- [Decisions](decisions.md): Why bringing an existing agent under Link copies its state and rewrites paths in the forms that own them

<!-- docs-tree:end -->
