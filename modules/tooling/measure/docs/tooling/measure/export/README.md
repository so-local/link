# Measure Export

**Send your measurements to a dashboard such as Grafana or Honeycomb.** Measure keeps
each reading on this machine unless you name an OTLP (OpenTelemetry
Protocol) endpoint.

## Set Where Looks Go

`lnk measure export set` does one of three things, and its flag says which.
`--url` sends every look to an endpoint, `--off` stops sending, and `--job`
sends one retained job's profile once. `lnk measure get` says where looks
go now. The guide explains [what is sent and where it may go](../README.md#send-looks-to-your-tools).

```sh
lnk measure export set --url http://localhost:4318
lnk measure export set --off
```
