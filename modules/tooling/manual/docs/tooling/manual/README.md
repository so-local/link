# Manual

> Every Page, Offline

**The manual browses the documentation tree offline with `lnk man`.** The name `man` is short for
`manual`, the command's full name. [Troubleshooting](troubleshooting.md) covers its refusals.

<!-- quickstart -->

## Read a Topic

Alone, `lnk man` shows the documentation's front page and lists every
topic. A path selects the same topic as the website. Flags select the
topic's reference views, and `--command <name>` reads one command's
reference.

```sh
lnk man services/boxes
lnk man services/boxes --commands
lnk man services/boxes --command "box create"
lnk man services/boxes --variables
```

## See What the Manual Shows

Installed programs carry their own pages. The documentation site's configured
front page and general guides come with the manual and work offline.
A topic that belongs to an uninstalled program shows the program's registry
entry, installation command and website address. Reading the topic installs
nothing. The core's ordinary `--help` works without the manual.

## How the Manual Is Made

**Each program carries its own pages, put inside it when it's built.**
A module's build script embeds the docs pages its package owns, and the
commands and variables its `actions.toml` and `variables.toml` declare,
through [Component Build](../../../../../../packages/component/build/docs/more/libraries/types/component-metadata/build.md).
So the manual needs no network, and it shows exactly what's installed.

### Finding a Topic

`lnk man` asks `lnk` for its registry, the list of installed modules
and the pages each owns. It then asks the module that owns the topic for
its pages, through the
[module protocol](../../../../../../core/framework/docs/more/modules/protocol.md#lnk-id---link-documentation).
The front page and the general guides are the manual module's own
pages. The `--commands` and `--variables` views come from the same
declarations as `--help` and [`lnk variable list`](../../../../../../core/cli/docs/config/variables.md#list-a-commands-variables).

### Commands Without a Topic

**A command named with no topic is found in whichever topic holds it.**
`lnk man --command "agent start"` reads the registry's commands for the
one of that whole name and shows its reference, as an agent's manual
tool may call it with a command alone.

## Fix a Failed Lookup

A topic that doesn't exist, or a path that isn't a canonical
documentation path, exits with the usage code and suggests `lnk man` to
list the topics. `--commands` or `--variables` with no topic, or two
reference flags at once, exits with the usage code and the command's usage
before anything is read. A `--command` name that matches no command of
its topic, or more than one, exits with the usage code and suggests
`--commands` to list the topic's commands. With no topic, a name no topic
holds, or one several hold, exits with the usage code and suggests `lnk
man` to list the topics.

<!-- docs-tree:start -->

## Docs

- [Manual Troubleshooting](troubleshooting.md): What to do when `lnk man` refuses a lookup, symptom by symptom

<!-- docs-tree:end -->
