# Measure Names

**Every number Measure keeps or exports has a name that says what is counted.** This page lists the names, their units, and how each one adds up.

## Names and Units

Each exported measure is `link.` plus a name below. The last word says how it
adds up: `sum` adds, `max` takes the largest and `own` doesn't add.

| Area | Measures | Unit |
|---|---|---|
| Memory | `memory.used.sum`, `memory.peak.max` | bytes |
| CPU | `cpu.used.sum` | core-seconds |
| GPU | `gpu.used.sum`, `gpu.memory.sum` | GPU-seconds, bytes |
| Disk | `disk.used.sum`, `disk.files.sum` | bytes, files |
| Disk traffic | `disk.read.sum`, `disk.written.sum` | bytes |
| Network | `network.in.sum`, `network.out.sum` | bytes |
| Processes | `processes.sum`, `ports.sum` | count |
| Turns | `turns.sum`, `tool_calls.sum`, `errors.sum` | count |
| Fallback turns | `fallbacks.off.sum`, `.window.sum`, `.overloaded.sum` | count |
| Cost | `cost.sum`, as the provider says, never estimated | microdollars |
| Turn times | `time.to_model.own`, `.first_token.own`, `.turn.own` | seconds |
| Starts and stops | `time.start_cold.own`, `.start_warm.own`, `.stop.own` | seconds |

## Disk, Fallback and Timing Details

An agent's folders are sized every 10 minutes. Fallback counts say why the
fallback model answered: the model was off, the prompt passed its window, or
the provider was busy or failing. Starts and stops are timed when [`lnk agent`](../../../../../agents/agent/docs/agents/README.md#agents)
or [`lnk up`](../../../../../../docs/more/modules/install.md#pick-your-modules) does them, not at login or boot. Stops over 10 seconds aren't kept.

## Token Counts

Tokens come from the usage in each model answer as it passes the agent's
proxy: Anthropic, OpenAI (Chat Completions and Responses), OpenRouter, Ollama
and OpenAI-compatible local runtimes. The names under `link.tokens.` are
`input`, the whole prompt, of which `uncached`, `cached` and `cache_written`
(also `_5m` and `_1h`), plus `output` and `thinking`, each ending `.sum`.

## Requests Without Token Counts

`link.requests.model.sum` counts model requests and
`link.requests.unmetered.sum` those whose usage never came whole: a Chat
Completions stream that didn't ask for usage (the proxy changes no request), a
client that left, or a provider that never answered. A failed attempt that
reported usage is counted and also unmetered. An agent with no sandbox has no
proxy, so only Link Harness reports its tokens.

## GPU Readings

GPU measures appear only where a GPU reports them. NVIDIA (`nvidia-smi`) gives
use and memory per GPU and process memory, not process time. AMD, Intel and
others on Linux give card and process time and memory. A Mac gives the
machine's use and memory. Two GPUs at half use count as one, and an agent's
GPU time is its processes' added up.

## Exported Units

Each exported resource has `link.unit.id`, `link.unit.kind` (`machine`,
`agent`, `sandbox`, `process`, `job`, `stage`, `provider`, or `relay` and
`scheme` from a relay), `link.unit.parent`, `link.unit.name` and
`link.machine.id`. An agent also has `link.owner.id` and, in a team,
`link.team.ids`.

## Relay and Service Measures

Relays and services report what passed through them. A relay's are
`link.relay.connections.sum`, `.unadmitted.sum`, `.requests.sum`,
`.refusals.sum`, `.failures.sum`, `.bytes.sum` and `link.hooks.undelivered.sum`.
A service's, per unit, are `link.messages.arrived.sum` (with `.answered`,
`.queued`, `.refused`), `link.notices.sum`, `link.cost.charged.sum`,
`link.refusals.ceiling_hour.sum` (also `_day`, `_new`),
`link.storage.home.sum`, `.database.sum` and `link.decrypts.sum`.
