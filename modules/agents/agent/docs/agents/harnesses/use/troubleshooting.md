# Troubleshooting

What to do when [switching harnesses](README.md) goes wrong, one
symptom to a heading. Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk agent show
```

## `harness set` says there's no harness by that name

Add it first, from Link or from its own repository, then switch to it
by its name: [Use another harness](README.md#use-another-harness).

## "runs in a terminal"

Stop the foreground agent with Ctrl-C in that terminal or
`lnk agent stop --agent <name>`, then switch its harness.

## "<harness> doesn't speak Slack"

[Upgrade](../../../../../../../docs/more/modules/guide.md#upgrade), in case the harness's module is older than the
connection, or set the harness the message names.

```sh
lnk upgrade
lnk agent harness set <harness>
```

## `start` says the harness asks for more than Link's defaults

Run it in a terminal to answer its question, or add `--yes` to agree
ahead in a script.

## A harness's need you said no to

Add the permission with the flags its start shows, such as
`--network.mode host`, or a risk's name; or reset the harness to be asked again on its next start.

```sh
lnk agent harness-permission add --network.mode host
lnk agent harness reset --harness <name>
```

## A harness's step failed

Installing, configuring or linking a harness runs its adapter's step,
which writes what it's doing on your terminal. When the step fails,
the error names its exit status and ends with the last lines the step
wrote there, so a reason such as the sandbox refusing a program reaches
the error, its record and [`lnk issue create`](../../../../../../../core/cli/docs/tooling/issue.md#report-a-bug).
