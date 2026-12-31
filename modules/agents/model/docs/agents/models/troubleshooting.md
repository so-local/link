# Troubleshooting

What to do when `lnk model` finds no [model](README.md), or finds more than one. Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk agent show
```

## `lnk model list` finds nothing

Install a model, or start your runtime on its default port: the
models module finds runtimes at their default ports and at the
addresses you add.

```sh
lnk model install
```

## "A program that isn't yours listens at …"

A runtime that another account of this machine runs isn't asked, since
it could read what your agents send. `lnk model install` and `lnk model
delete` leave it alone too. Add its address if you trust it.

```sh
lnk model runtime add http://localhost:8000
```

## A runtime on another port

Remember it, or pass `--upstream <url>` to
point one command at it.

```sh
lnk model runtime add <url>
```

## "several model runtimes are running"

Name a model, or pass `--upstream` to say which runtime one command
uses: with more than one, `lnk model` doesn't pick for you.

## A model's name on two runtimes

[`lnk agent start --model.default <name>`](../../../../agent/docs/agents/README.md#start-your-agent) takes the one on the runtime you added
(an address at a runtime's default port too, once you add it), and says
so. With neither or both added, it names each and stops: `lnk model runtime add
<url>` the one you want.

## "`lnk model` is part of the model module (lnk-model), which isn't installed"

[Pick your modules](../../../../../../docs/more/modules/install.md#pick-your-modules), which installs it with what goes with it, then run the
`lnk model` command again. In a terminal, `lnk` offers to install it
for you.

```sh
lnk up
```

## The agent answers "nothing answers on port …"

Its model runs on this machine, and the runtime serving it isn't
running. Start the runtime, such as Ollama, then check what it serves
with this command.

```sh
lnk model runtime list
```

## The agent answers "… route's bridge couldn't be reached"

The sandbox couldn't start `lnk-model`'s bridge, which carries every
model call, and what follows says why. The module is usually missing or
from another install. [See which](../../../../../../docs/more/modules/guide.md#get-help) `lnk-model`
is found, then [add the module](../../../../../../docs/more/modules/guide.md#add-or-remove-a-module), which a `lnk` built from source
builds beside itself.

```sh
lnk mod list
lnk mod add model
```
