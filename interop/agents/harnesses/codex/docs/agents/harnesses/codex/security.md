# Security

What `lnk-codex` installs and runs, beyond [what Link's sandbox
guarantees every harness](../../../../../../../../modules/agents/agent/docs/agents/more/security.md).

## What the Adapter Installs

Node from nodejs.org, checked against the SHA-256 in its source, and
`@agentclientprotocol/codex-acp` from npm at its pinned version. npm
resolves that package's own dependencies, Codex's among them, when it
installs: they aren't pinned by Link.

## What the Adapter Runs

The adapter runs its [endpoint](more/runtime.md), and behind it one `codex-acp` on that Node, in
Link's sandbox with Codex's own sandbox off, since Link's replaces it.
Codex there runs any command its model asks for, without asking: Link's
sandbox bounds what that reaches.

### Codex Without Link's Sandbox

With [`lnk agent start --no-sandbox`](../../../../../../../../modules/agents/agent/docs/agents/README.md#start-your-agent),
Link's sandbox is off and Codex's own is on in its place: every command
runs in Seatbelt on a Mac or bubblewrap on Linux, writing only in its
working folders with no network, whatever its settings files say, and a
command that would leave it runs
only if Codex's own reviewer, a call to the agent's model, approves.

### Codex's Settings Set Aside

The first start without Link's sandbox [sets aside](../../../../../../../../modules/agents/agent/docs/agents/more/security.md#set-aside-at-the-switch) all of
Codex's folder but its conversations, its memories, `AGENTS.md`, and each
skill's `SKILL.md`. Its settings, rules, hooks, and plugins go, and so do
a skill's other files. In the agent's files, `.codex`,
`.agents/plugins`, and the `agents` folder of each skill in
`.agents/skills` go, as deep as Codex looks for skills (six folders). You're asked about those in a folder you chose.

### Each Chat Keeps to the Files Folder

A chat's log says which folder it works in, and Codex's sandbox lets it
write there. With that sandbox on, a chat taken up again still works in
the agent's files folder, whatever its log says.

## Secrets Codex Uses

The model's key and the endpoint's are in `.lnk/data/harnesses/codex/link.env`,
mode 600, and the model's reaches Codex in its environment, never on a
command line. With the key held by Link's proxy, the file holds a
placeholder.

## What Codex Sends OpenAI

Codex sends only the model's requests, to the address Link gives it, and
Link takes out [what they say of your repository](#what-codex-says-of-your-repository). On
its own it would also send metrics to Statsig's endpoint at OpenAI
(`ab.chatgpt.com`), analytics events to ChatGPT's backend
(`chatgpt.com`), its logs to Sentry (`o33249.ingest.us.sentry.io`) on
`/feedback`, and a check for updates. In Link's sandbox its proxy
refuses those hosts anyway, since the adapter grants none of them.

### Codex's Keys That Turn Each Off

Link turns each off with keys of Codex's `config.toml`, each replacing
yours: `check_for_update_on_startup = false`, `analytics.enabled =
false`, `feedback.enabled = false`, and `"none"` for each OpenTelemetry
exporter in `[otel]`.

### What Codex Says of Your Repository

With each request, Codex sends your repository's folder, remote
addresses and last commit, whether it has changes, and an ID of this
installation of Codex. No key of its `config.toml` turns that off, so
Link's proxy takes it out on the way to OpenAI, OpenRouter, or an address
of your own over HTTPS, and Codex works the same. Codex sends all of it
where the proxy isn't between: to an address over plain HTTP or on a port
of its own, or with a key Codex holds itself. The prompt still names the
folder Codex works in.
