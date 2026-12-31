# Security

What `lnk-deepseek` installs and runs, beyond [what Link's sandbox
guarantees every harness](../../../../../../../../modules/agents/agent/docs/agents/more/security.md).

## Installing it

What the adapter downloads, from where, and what checks it.

### Node and `dsh`

DeepSeek Harness has no installer script: this adapter downloads Node
from nodejs.org, checked against the SHA-256 in its source, and
installs `@deepseek-ai/dsh` from npm at a pinned version. npm checks
that package against the registry's hash.

### Its dependencies

Its dependencies are resolved at install time, since it comes with no
lockfile, and some run install scripts (node-pty's, which only sets a
file executable).

### The CAs npm trusts

npm trusts the machine's CAs beside Node's own: those
`NODE_EXTRA_CA_CERTS` names, else the system's bundle
(`/etc/ssl/certs/ca-certificates.crt` or its distribution's), so an
install behind a proxy that re-signs TLS reaches the registry.

### Its updates

A new `dsh` release comes with a release of this adapter, never
fetched on its own, since the adapter pins its version.

## Running it

What it may do while it runs, and where its secrets are.

### It asks for its programs and toolchains

`dsh` runs the Node runtime it installed and the commands its tools request. The adapter therefore asks, subject to your approval, to run its install folder and the shell, git, Node, and Python toolchains, each naming the programs it lets run.

### Its Own Sandbox Is Off in Link's

Link's sandbox confines it instead, with the same rights as any
harness: its home and the files folder, the network through its proxy.

#### Its Own Sandbox With `--no-sandbox`

With [`lnk agent start --no-sandbox`](../../../../../../../../modules/agents/agent/docs/agents/README.md#start-your-agent), its commands run in bubblewrap
or Landlock on Linux and Seatbelt on a Mac, and they and its file tools
write only in the files folder and the machine's temporary folders. It
bounds no reading, no network and nothing of the `dsh` process itself,
its plugins included. Link reads this in its pinned release, and ran it
on Linux.

#### Its Profiles Set Aside

`dsh` loads its profiles, `cordis.patch.yml`, and two `.env` files into
itself, outside its sandbox. So the first start without Link's sandbox
[sets aside](../../../../../../../../modules/agents/agent/docs/agents/more/security.md#set-aside-at-the-switch) all of
`~/.dsh` but its chats, skills, checkouts, and `AGENTS.md`, and `dsh` makes the
profile it runs with again. The agent's own `.env` goes from its files
too. You're asked about it in a folder you chose.

#### Each Chat Keeps to the Files Folder

A chat's log says which folder it works in, and `dsh`'s sandbox lets it
write there. With that sandbox on, a chat kept for any path but the
agent's files folder doesn't open, and says which folder it was kept for.

#### Its Approvals Never Ask

What would need an approval, such as a command asking to leave its
sandbox, is refused in either sandbox, since nobody is there to answer.

### Nothing goes to DeepSeek

On its own `dsh` would attach its session log and its module list to
each request to DeepSeek's API, send the session log to DeepSeek's
collector (`dsh-otel-collector.deepseeksvc.com`) on `/feedback`, and
search the web through DeepSeek's API. Link's settings layer turns off
each of those rows of its profile (`session-log-deepseek`,
`plugin-package-inventory-deepseek`, `session-telemetry-otel`, and
`web-search-deepseek`), and its environment sets
`DSH_TELEMETRY_DISABLED`.

#### What Link's Proxy Stops

In Link's sandbox its proxy refuses the collector anyway, since the
adapter doesn't grant it. The session log and the module list would ride
on requests to DeepSeek's API, the model's own, so only the settings
layer stops them, with or without the sandbox.

### What DeepSeek's Harness Says of You

DeepSeek's harness names the folder it works in, in its prompt. A header
with an ID of its user, meant for DeepSeek, is left out by Link's proxy.

### Its endpoint

It answers only on loopback, and only a request with the key Link hands
it at each start (`Authorization: Bearer`).

### It proves it's the endpoint

Before Link's connections send it that key or a message, it answers
their random challenge with an HMAC of it made with the key, never the
key itself (`proof` in its contract). A program that took its port
while it started or restarted can't, and gets neither.

### The model's key

It's in `dsh`'s store of keys, `~/.dsh/.credentials.yaml`
(600), a placeholder when it's on the wire, which it is by default. The
store wins over a `.env` in the files folder, which `dsh` also reads
keys from.

### Its tools' and a local model's addresses

They hold its proxy's secret. Tool addresses stay in
`~/.dsh/link-tools.json` (600) and reach `dsh` only as each session's
MCP servers. A local model's address stays in `link.patch.yml` (600);
`dsh` is given that file's path, never the secret on its command line.

### The endpoint's key in `lnk secret list`

[`lnk secret list`](../../../../../../../../modules/security/secret/contract/docs/config/secrets/more/contract.md#listed-for-lnk-secret-list) lists its copy of the endpoint's key
(`~/.dsh/link.env`) in each agent's home. That home is a folder the
agent can read, so the agent can read the endpoint's key there.

### Known gap: other keys in `.env`

Another key in that `.env`, such as `DEEPSEEK_API_KEY`, reaches `dsh`
too. Link's settings send nothing that uses one.
