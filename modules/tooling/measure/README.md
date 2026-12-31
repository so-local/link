# Measure Module

The measure module, `lnk-measure`, shows what each agent and this machine
use, watched from outside them. A watcher keeps the numbers. It can also
send them to an OTLP (OpenTelemetry Protocol) endpoint you name.

<!-- docs-tree:start -->

## Docs

### Pages

- [Measure](docs/tooling/measure/README.md): Measure shows what each of your agents costs you, live
  - [Measure Names](docs/tooling/measure/names.md): Every number Measure keeps or exports has a name that says what is counted
  - [Measure Files](docs/tooling/measure/files.md): The files `lnk measure` keeps, and what each one holds
  - [Measure Export](docs/tooling/measure/export/README.md): Send your measurements to a dashboard such as Grafana or Honeycomb

### References

- [Measure Commands](docs/more/reference/modules/tooling/measure.md): Look up what each command does and the flags it takes

### Packages

- [Measures](contract/README.md): `link-measure-contract` holds Local Link's measures

### More

- [Decisions](docs/tooling/measure/decisions.md): Why `lnk measure` works the way it does
- [Security](docs/tooling/measure/security.md): What `lnk measure` reads, keeps and sends, and what it never does
- [Troubleshooting](docs/tooling/measure/troubleshooting.md): What to do when [`lnk measure`](README.md) shows no history, can't watch, or sends nothing

<!-- docs-tree:end -->

## Code

- [`cli.rs`](src/cli.rs): its command line and outputs, generated from `actions.toml` and `types.toml`, with its check hooks in `checks.rs`
- [`export.rs`](src/export.rs): sending measures as OTLP
- [`main.rs`](src/main.rs): `lnk measure`'s commands
- [`sample.rs`](src/sample.rs): one look at this machine
- [`watch.rs`](src/watch.rs): the watcher
