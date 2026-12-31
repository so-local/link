# Measure

> Measure What Each Agent Costs, as It Happens

**Measure shows what each of your agents costs you, live.** Measure covers memory, CPU, tokens and spend, for each agent and for this machine. It records
numbers only, never a message, prompt, file, tool argument or answer. You
need macOS or Linux and the `measure` module, which `lnk up` installs.
Measure is free.

<!-- quickstart -->

## See Current Resource Use

See the machine, each agent and each agent's processes, with memory held now,
CPU used since start, network through the proxy, and the last day's tokens,
turns and spend. [`lnk agent list`](../../../../../agents/agent/docs/agents/start/show.md#list-your-agents) shows each agent's memory and day's spend
too, while the watcher runs.

```sh
lnk measure
```

### See One Agent Over a Day

Show one agent's measures now and over the last day, an hour at a time, and
its processes. Memory shows the peak, CPU and network the growth, tokens,
turns and spend the sum, and turn times the median. [`lnk agent start`](../../../../../agents/agent/docs/agents/README.md#start-your-agent) also
starts the watcher that keeps this history.

```sh
lnk measure --agent link-up
lnk measure --agent link-up --pid 4567
```

### Check Machine Capacity

Take a fresh snapshot without the watcher: CPU model, cores, affinity and
quota limits, clock, memory limits and filesystem space. Containers can see
more host cores than they may use, and missing values stay unknown. It's dated
and carries a machine fingerprint; cloned machines need distinct OS IDs or
hostnames to tell apart.

```sh
lnk measure show --json
lnk measure show --path /tmp
```

### Read Job Profiles

Read a retained job's profile by ID, with its child stages, without a watcher.
Missing profiles are errors and unavailable values stay absent. Job totals are
lifetime totals, stage counters are cumulative snapshots, and memory shows the
peak. Exporting a job waits for the endpoint's acknowledgement.

```sh
lnk measure --job <id> --json
lnk measure export set --job <id>
```

## Start the Watcher

The watcher looks every 10 seconds and keeps each look for a day and a summary
each minute for 30 days, in `~/.lnk/data/measures/`. Agent processes are shown
and sent but not kept. [`lnk agent start`](../../../../../agents/agent/docs/agents/README.md#start-your-agent) starts it too. `stop` ends it and
keeps what it saved.

```sh
lnk measure start
lnk measure stop
```

## Show Your Settings

`get` shows each setting, whether it's yours or Link's, and where looks are
sent.

```sh
lnk measure get
```

### Change Your Settings

`set` changes what you name and leaves the rest. `--processes` keeps each
agent's processes too, which takes about seven times the disk.

```sh
lnk measure set --keep-fine 6h --keep-minutes 7d
lnk measure set --every 30s
lnk measure set --processes
```

## Send Looks to Your Tools

Send each look to an OpenTelemetry collector as OTLP (OpenTelemetry Protocol)
over HTTP, at `<url>/v1/metrics`, so Grafana or Honeycomb can read it. Use one
of `--url`, `--off` or `--job`. Headers, such as an API key, come from a file.
Nothing is sent until you set an endpoint. [Export](export/README.md) has more.

```sh
lnk measure export set --url http://localhost:4318
lnk measure export set --url https://api.honeycomb.io --header-file honeycomb.headers
lnk measure export set --off
```

### Where Measure May Send

The endpoint must be `https://`, or `http://` to this machine (`localhost`,
`127.0.0.1`, `[::1]`). Plain `http://` elsewhere, including another container,
is refused so your headers never cross the network in the clear. Give that
collector a TLS receiver, or forward through one on this machine.

## What the Numbers Cover

The live view covers this machine and its agents, not all your boxes or
clouds. Measured use doesn't limit a workload or reserve resources. A guest, a
VM and its host count different things. Every harness is measured from outside,
process by process. Only Link Harness reports turn cost, turns and time to the
model and first word.

### Read the Measure Names

Each measure has a name, such as `link.memory.used.sum`, which your own tools
see when you [export](export/README.md). [Measure Names](names.md) lists every
measure with its unit, and says how tokens and GPU time are counted.

## Use Measure in Scripts

`--json` gives each measure as `{"now", "day"}`, with `now` `null` for values
counted per turn. The [protocol](../../../contract/docs/tooling/measure/more/protocol.md#lnk-measure)
has the rest.

```sh
lnk measure --json
lnk measure --agent link-up --json
```

## Where Things Live

History is in `~/.lnk/data/measures/`: `fine/` has a file an hour and
`minutes/` a file a day, `<date>-<hour>.jsonl`, compressed to `.jsonl.zst` when
over. `watch.log` is the watcher's log, and settings, endpoint and headers are
in `~/.lnk/safe/measures/settings.toml`. A harness's reports sit in its home's
`.lnk/data/measures/`, and start and stop times in each agent's
`logs/times.jsonl`. [Files](files.md) lists each.

## Find Reasons and Fix Failures

[Security](security.md) lists what Measure reads, keeps and sends.
[Troubleshooting](troubleshooting.md) names causes of missing history or
failed export, and [Decisions](decisions.md) explains the choices. The
[protocol](../../../contract/docs/tooling/measure/more/protocol.md) defines the numbers
other programs can supply and read.

<!-- docs-tree:start -->

## Docs

### Pages

- [Measure Names](names.md): Every number Measure keeps or exports has a name that says what is counted
- [Measure Files](files.md): The files `lnk measure` keeps, and what each one holds
- [Measure Export](export/README.md): Send your measurements to a dashboard such as Grafana or Honeycomb

### More

- [Decisions](decisions.md): Why `lnk measure` works the way it does
- [Security](security.md): What `lnk measure` reads, keeps and sends, and what it never does
- [Troubleshooting](troubleshooting.md): What to do when [`lnk measure`](README.md) shows no history, can't watch, or sends nothing

<!-- docs-tree:end -->
