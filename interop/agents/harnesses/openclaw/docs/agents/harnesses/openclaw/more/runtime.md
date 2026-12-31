# Runtime

The openclaw adapter installs, configures, and runs the native harness for Link. This page describes the process and configuration boundary behind the [agent workflow](../README.md).

## How it runs

[`lnk agent start`](../../../../../../../../../modules/agents/agent/docs/agents/README.md#start-your-agent) installs the OpenClaw release Link pins, with its own
Node, with its programs in read-only `~/.lnk/exec/harnesses/openclaw`
and its mutable home in `~/.lnk/data/agents/<agent>/harnesses/openclaw`.
It runs its gateway in the sandbox, with `openclaw acp` beside it behind
`lnk-openclaw serve`, its endpoint. [Security](../security.md) lists what it installs and
the ports it uses.

### Its gateway first

When it starts a gateway, `lnk-openclaw serve` waits for its listener
and that boot's database-admission readiness record, within the startup
deadline, before launching `openclaw acp`. Recovery after an unclean boot
can delay admission after the port opens. A gateway already listening
there is reused. Its token, `LNK_OPENCLAW_GATEWAY_TOKEN`, is kept in
OpenClaw's `.env` and read back from there.

### Your connections

Link's bridge carries your connections, Telegram, Slack, Discord and
Signal, over the Agent Client Protocol (ACP) to `openclaw acp`, with Link's key for this start as
its key, each chat a session of its own on its default agent.
OpenClaw holds no bot's credential, and [`lnk agent chat send`](../../../../../../../../../modules/agents/agent/docs/agents/chat/README.md#send-one-message-from-a-script) reaches it.

### Its scheduled jobs

Link's scheduler runs them once you add it with
[`lnk agent tool add scheduler`](../../../../../../../../../modules/agents/agent/docs/agents/README.md#tools): each reaches OpenClaw as a message from the
schedule, and its answer goes to the chat the schedule names.

### OpenClaw's Wait for a Tool

OpenClaw would give up on a tool after a minute, less than one waiting for
your yes may take. Link gives each of its tools a `requestTimeoutMs` of a
week in `openclaw.json`, so the tool's own limit ends a call.

### Native Schedule Import

The adapter exports OpenClaw's jobs through the portable `schedules`
state kind, from its `state/openclaw.sqlite` and from a `cron/jobs.json`
it has yet to import. Every job of yours is carried, or named as not
carried with why. A schedule source Link can't read doesn't stop the rest
of the agent from leaving: it's named not carried, with its path, and the
export goes on, while clear refuses to touch a source it couldn't read.
The jobs OpenClaw or a plugin keeps for itself are left to it.

### How a Job Carries

A cron job naming no time zone takes the machine's, as OpenClaw runs it.
An interval keeps the second it counts from. A job sent nowhere, or to
the last chat used, goes to you and never to a guessed chat.

### Revision-checked Commands

`state schedules <native-root>` reads only that source for migration.
Every agent of an install shares its jobs, so `--agent <id>` exports
that agent's jobs alone, and with none the install's own, `main`, whose
a job naming no agent is.
`state clear-schedules <revision> <managed-native-root>` archives its exact
exported revision and clears the managed store and file after its runner
stops, so no job runs twice.
It refuses changes made since export and filesystem links. A retry finds the retained archive. Portable import never
writes jobs into this harness's native cron file.

### Its memory and your files

Its memory, `MEMORY.md`, `USER.md` and `memory/`, stays in its
workspace, in its home. Your files are in the agent's `home`.

## Files it keeps

What Link writes in the harness's home for it, beside OpenClaw's own
files, each in `<harness home>`.

### `.openclaw/link-served.json`

The address of every tool of Link's on its proxy, which the hub passes
OpenClaw's calls on to. Only you can read it, as each address holds a
secret. The file names its schema version.

### `.openclaw/link-tools.json`

The MCP servers Link added to OpenClaw's settings, one per tool, so it
removes only its own. The file names its schema version.

### `.openclaw/link-providers.json`

The model providers Link set in OpenClaw's settings, so when the model
changes it removes only those, and a configure that changes nothing
runs no removal at all. A provider OpenClaw doesn't let go of is removed
at the next start. A provider's address is `LNK_OPENCLAW_MODEL_URL`,
which reaches a model on this machine through Link's proxy with the
proxy's secret in it, so the address is never in the settings file.

### `.lnk/data/harnesses/openclaw/doctor-release`

The release `openclaw doctor --fix` last succeeded for, so it runs once
for each release, and at each start until it succeeds. An older
install's settings file goes to the doctor before Link sets anything in
it, since this release's `openclaw config set` refuses a shape it has
moved on from.
