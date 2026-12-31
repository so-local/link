# Troubleshooting

What to do when one of `lnk`'s own commands refuses, symptom by symptom. Install problems and module problems are in [Troubleshooting](../../../../docs/more/modules/troubleshooting.md). Start by listing what Link knows.

```sh
lnk --help
```

## Running a Command

What `lnk` says when it can't run the command you typed, from a missing module to a flag in the wrong place.

### "There is no command ..."

The first word you typed is no command group and no installed module. The message may suggest what you meant, so retype that. Otherwise list the groups with `lnk --help`, and the modules with [`lnk module list`](../../../../docs/more/modules/guide.md#get-help), because a command of an uninstalled module has no entry.

```sh
lnk module list
```

### "Put --json after the module's command."

`--json` came before the module's own words, so `lnk` took it as its own. Move it to the end, as [`lnk box list --json`](../../../../modules/compute/box/docs/services/boxes/README.md#list-your-boxes). `lnk <group> --help` lists the command's flags.

### "... is part of the ... module, which isn't installed."

The command belongs to a module you haven't added. In a terminal `lnk` offers to install it, and this message appears when you decline or no one can be asked. Install it by name, then run the command again.

```sh
lnk module add <module>
```

### Module Needs Another That Isn't Installed

Link prints "The ... module needs ..., which isn't installed." The module you called depends on another. Typed in a terminal, `lnk` offers to install what is missing. Without a terminal it stops and names the command that installs it. Run that command, then retry.

```sh
lnk module add <module>
```

### Module and `lnk` Builds Differ

The message reads `The ... module is lnk ..., and this lnk is ...`, naming both versions. The module and `lnk` are from different builds, and they must match. Installing this build's module fixes it, and [`lnk upgrade`](../../../../docs/more/modules/guide.md#upgrade) brings everything to one release.

```sh
lnk module add <module>
lnk upgrade
```

## Reporting and Removing

What `lnk issue create` and [`lnk uninstall`](../../../../docs/more/modules/guide.md#uninstall) say when they refuse.

### "No failure is recorded on this machine."

`lnk issue create` reports the last command that failed, and none has. Run the failing command again, then `lnk issue create` right after it. A usage error or a refusal writes no record, because it ends on what to do next. [When There's Nothing to Report](issue.md#when-theres-nothing-to-report) says which failures count.

```sh
lnk issue create
```

### "There is no part ..."

`--keep` named a word that is no part of Link, so nothing was removed. The message lists the parts. Retype the part exactly, because a typo here would otherwise delete what you meant to keep.

```sh
lnk uninstall --keep <part>
```

### Nothing Removed Without HOME

Link prints "Nothing was removed: HOME isn't set, so Link can't tell where its files are." `lnk uninstall` finds Link's folders from your home folder, and `HOME` is empty. It stops before deleting anything. Run it from a shell where `HOME` names your home folder.

### Nothing Removed Without the Map

The map, `~/.lnk/safe/link/map.toml`, records where your Link folder and each location in it are. When `lnk uninstall` can't read the map, it removes nothing, because a folder you moved would be left behind unsaid. The message names the cause. A map a newer release wrote needs `lnk upgrade` first. A folder that others may write needs the `chmod` the message gives. A damaged map comes back from a backup of `~/.lnk`, or is [moved away](../config/locations.md#mend-a-damaged-map), which still stops an uninstall until each folder you moved is set and the copy deleted. [When the Map Can't Be Read](../config/locations.md#when-the-map-cant-be-read) says what follows from each.

## Installing and Upgrading

What [`lnk module add`](../../../../docs/more/modules/guide.md#add-or-remove-a-module) and `lnk upgrade` say when they stop.

### "Installing ... failed."

A module from outside Link did not install. The message adds the cause from the download or the signature check. [Add a Module from Outside Link](../../../../docs/more/modules/guide.md#add-a-module-from-outside-link) holds how the signer is trusted. Fix the cause it names, then add the module again.

```sh
lnk module add --url https://github.com/<owner>/<repo>
```

### Upgrade Failed

Link prints "The upgrade failed ..." The message adds that the installed `lnk` was left unchanged. The new release was not installed, and your files are as they were. The message adds why, such as a download or signature failure. Check the cause it names, then run the upgrade again. `lnk upgrade --check` reads the release without installing.

```sh
lnk upgrade --check
lnk upgrade
```

### "Couldn't check for a newer ..."

The check could not reach the release or read its list. It changes nothing on your machine. Try again when the network is up, and read the cause in the message.

```sh
lnk upgrade --check
```
