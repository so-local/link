# Security

What `lnk-claude` installs and runs, beyond [what Link's sandbox
guarantees every harness](../../../../../../../../modules/agents/agent/docs/agents/more/security.md).

## What the Adapter Installs

Node from nodejs.org, checked against the SHA-256 in its source, and
`@agentclientprotocol/claude-agent-acp` from npm at its pinned
version. npm resolves that package's own dependencies, Claude Code's
among them, when it installs: they aren't pinned by Link.

## What the Adapter Runs

Link runs one [adapter endpoint](more/runtime.md), and behind it one
`claude-agent-acp` on that Node, in Link's sandbox with Claude Code's
own sandbox off, since Link's replaces it. Claude Code there runs any
command its model asks for, without asking: Link's sandbox bounds what
that reaches.

### Claude Code's Own Sandbox With `--no-sandbox`

With [`lnk agent start --no-sandbox`](../../../../../../../../modules/agents/agent/docs/agents/README.md#start-your-agent), Link's sandbox is off and Claude
Code's own is on in its place: every command runs in Seatbelt on a Mac
or bubblewrap on Linux, writing only in its working folder and reaching no
host nobody listed. Claude Code's settings may list more folders, hosts,
and commands that run outside it, and nothing the model asks adds to them. A change to its settings while it
runs [can't turn the sandbox off](more/runtime.md#what-settingsjson-cant-change). Claude Code's file
edits and other tools are bounded only by what Link answers to its asks,
which is yes.

#### Claude Code's Settings Set Aside

The first start without Link's sandbox [sets aside](../../../../../../../../modules/agents/agent/docs/agents/more/security.md#set-aside-at-the-switch) all of
Claude Code's folder but its conversations with their memory, its plans,
and `CLAUDE.md`. Its settings, plugins, skills, subagents, and commands go,
since each can run a program. In the agent's files, `.mcp.json` goes, and
from `.claude` its settings, hooks, jobs, skills, agents, commands, and
workflows. Skills go from every folder's `.claude`. You're asked about those in a folder you chose.

## Secrets Claude Code Uses

The model's key and the endpoint's are in `.lnk/data/harnesses/claude/link.env`,
mode 600, and the model's reaches Claude Code in its environment, never
on a command line. With the key held by Link's proxy, the file holds a
placeholder.

## Saved session routing

The hub refuses unreadable or invalid session bindings before starting the
native process. One native session cannot be assigned to several chats,
and refused resume preserves the original binding. These are routing and
recovery checks. The binding file lives in the harness's writable home
and supplies no trusted execution authority or isolation between native
sessions.

### Foreground ownership

The hub serializes foreground opens, loads and prompts across saved
sessions. This prevents overlapping requests through that endpoint;
it does not settle native background commands or children, enforce
per-invocation grants, or add owner approvals to the adapter's current
permission policy.

### Subagents in the background

A subagent in the background goes on after its turn. In a chat where
anyone but you writes, the hub [ties each tool call to the message being
answered](../../../../../../../../modules/agents/harnesses/portability/hub/docs/agents/harnesses/more/protocol/hub/work-left-running.md#work-left-in-one-conversation),
so work from another person's message never gets your standing.

## What Claude Code Sends Anthropic

Claude Code sends only the model's requests, to the address Link gives
it. On its own it would also send event logs and metrics to Anthropic,
error reports to Sentry (`o1158394.ingest.us.sentry.io`) and event logs
to Datadog (`http-intake.logs.us5.datadoghq.com`), upload a session on
`/bug` or `/feedback`, show surveys, fetch feature flags, and check for
updates.

### Claude Code's Variables That Turn Each Off

Link turns each off with Claude Code's own variables in the
`env` of its `settings.json`, over any you set there:
`CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC`, `DISABLE_TELEMETRY`,
`DO_NOT_TRACK`, `DISABLE_ERROR_REPORTING`, `DISABLE_BUG_COMMAND`,
`DISABLE_FEEDBACK_COMMAND`, `CLAUDE_CODE_DISABLE_FEEDBACK_SURVEY`,
`DISABLE_GROWTHBOOK`, `DISABLE_AUTOUPDATER`, and `DISABLE_UPDATES`, with
`CLAUDE_CODE_ENABLE_TELEMETRY=0` for its OpenTelemetry export.

### Hosts Link's Proxy Refuses

In Link's sandbox its proxy refuses the Sentry and Datadog hosts anyway, since
the adapter grants neither. Its event logs to Anthropic go to
`api.anthropic.com`, the model's own API, so only the variables stop
them, with or without the sandbox.

### What Claude Code Says of You

Claude Code's prompt names your folder, operating system, Git user name,
branch, and last commits. Each request also carries an ID of this
installation, which Link's proxy leaves out unless it goes to Anthropic. At an address
over plain HTTP or on a port of its own, the proxy isn't between, and the
ID is sent.
