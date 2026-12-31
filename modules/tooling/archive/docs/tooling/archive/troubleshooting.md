# Archives Troubleshooting

Export and import read and write files, so each refusal names the thing or file at fault. Each section below quotes what Link prints, the cause, and the fix.

## Export Problems

Export refuses before it writes anything, so a refusal leaves no partial file.

### Nothing Was Exported

The answer starts "Nothing was exported." and a line after it names the reason. The reasons below each have a section of their own, and the page [Choose What to Export](README.md#choose-what-to-export) explains the selection. Run `lnk archive export --help` to see what exports.

```sh
lnk archive export --help
```

### Nothing Here Exports

Link prints "Nothing here exports." when `--all` finds no thing of a kind that exports. Create an agent first, then export again. The exporter lists the agents on this machine only.

```sh
lnk agent list
```

### Give One of Select, All, and From

Link refuses with "give one of --select, --all and --from" when you give none or more than one. Export takes exactly one of the three. Keep the one you mean.

```sh
lnk archive export --select agent.main
```

### Thing Is Running

Link prints "agent.main is running, so its files may change while they're copied", then the command that stops it. A running thing is refused so the archive holds whole files. Stop it, export, and start it again.

```sh
lnk agent stop --agent main
lnk archive export --select agent.main
lnk agent start --agent main
```

### Name Isn't Here

Link prints "agent.main isn't here" when the selection names a thing this machine doesn't hold. Export reads only this machine's own files, so a thing on a box or a cloud isn't found. List what is here, then spell the selection as `<kind>.<name>`.

```sh
lnk agent list
```

### Export Names Another Name

Link prints "An export keeps each thing's name" when a selection has an `=` in it. Export never renames. Export under its own name, and rename on import with `--select agent.main=agent.work`. See [Rename a Thing Whose Name Is Taken](README.md#rename-a-thing-whose-name-is-taken).

### Agent Is on Another Harness

Link prints "can't be exported" for an agent on another harness, because that harness keeps state outside the archive's locations. Switch the agent to Link Harness through its owner, stop it, and export again. See [Export Refuses Agents on Other Harnesses](README.md#export-refuses-agents-on-other-harnesses).

### Archive File Is There Already

Link prints "is there already, and an archive never overwrites a file: name another with --to". Choose a new file name, or move the old archive away.

```sh
lnk archive export --select agent.main --to main-again.tar.gz
```

### File Is a Link or a Device

Link prints "is a link or a device, which an archive doesn't carry: move it out, then export again". It prints the same for a file with a second name (a hard link). Replace the link with a copy of the file, or move it out of the thing's folder, and export again.

## Import Problems

Import checks the whole archive before it moves anything, so most refusals leave this machine as it was.

### Import Says a Name Is Taken

Link prints "this agent is named main, which one of yours already is" with the fix, or "a agent here is named work already: name it otherwise in --select" when the name you gave is taken too. Without a terminal, import asks nothing and refuses. Import under a free name.

```sh
lnk archive import ~/Link/Archive/main.tar.gz --select agent.main=agent.work
```

### Thing Isn't in the Archive

Link prints "agent.main isn't in" followed by the archive's path. The `--select` list names something the file doesn't hold. Import with no `--select` to take everything, and read the answer for the names it holds.

```sh
lnk archive import ~/Link/Archive/main.tar.gz
```

### No Module Imports That Kind

Link prints "no module here imports" the kind, so the thing can't be imported. The archive holds a kind this machine has no module for. Install that kind's module, or import without it using `--select`.

### File Isn't an Archive

Import refuses a file that isn't an archive, or one with absolute paths, `..`, links, devices, or duplicate entries, and it names the entry. Import reads archives as untrusted data. Get a fresh copy from the sender, and see [Open Archives Safely](README.md#open-archives-safely).

### Import Failed Part Way

Earlier things stay imported and the error names them. Import only the remaining selections with `--select`, and never import the whole archive again. See [Recover a Partial Import](README.md#recover-a-partial-import).

```sh
lnk archive import ~/Link/Archive/research.tar.gz --select agent.scout
```
