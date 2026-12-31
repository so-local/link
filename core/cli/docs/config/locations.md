# Locations

**Locations show where Local Link keeps each of its folders and files on this machine.** Run `lnk loc` to see each location and move one. `loc` is short for `location`, the group's full
name. The Link folder, `~/Link`, is one of them, and
[File Locations](../../../../docs/more/reference/locations.md)
explains every location.

## List the Locations

`lnk loc list` lists the map, `~/.lnk/safe/link/map.toml`: each location
by its ID, such as `link` for the Link folder, where it is, and whether
it's made yet, starting with the Link folder. A location is made by what
first uses it, so a new install lists many as "when first used". It
names the map itself too. `lnk loc` alone does the same.

```sh
lnk loc list
```

### When the Map Can't Be Read

Local Link never takes a map it can't read for one that moved nothing.
Each command that needs a folder stops and names the map and the cause,
so nothing is looked for, made, or removed at a place you moved a folder
from. [`lnk upgrade`](../../../../docs/more/modules/guide.md#upgrade) still installs a newer release, which reads a map
that release wrote. A failure is recorded in no log until the map reads
again, because the map says where the logs are.

#### Mend a Damaged Map

Restore `~/.lnk/safe/link/map.toml` from a backup, and every folder is
found again. Without a backup, move the damaged map away with the `mv`
command the message gives. Point `lnk loc set` at each folder you moved,
the Link folder first, and check them with `lnk loc list`. Then delete
`map.toml.damaged` with the `rm` command the message gives. Until that
copy is deleted, every other command that needs your folders refuses, so
no agent is started with default settings in place of its own.

#### Agents That Are Running

A running agent, its bridge, and its tools go on with the last good map
they read, and say so once in their log with the Link folder it names.
They keep that map when the damaged one is moved away, and when the map
goes missing. No sleeping agent wakes, and no new agent is carried, until
the map can be read and no damaged copy is left beside it. A message to a
sleeping agent waits up to two minutes for that, then is refused with
why. Each program looks at the map again as it works, so a mended map is
taken up with no restart. A program that never read a good map stops.

## Set a Location

`lnk loc set` moves a location and everything inside it, then
updates the map. Here the Link folder moves into `Documents`:

```sh
lnk loc set link ~/Documents/Link
```

When you already moved the files yourself, the same command points Local
Link at their new place, and leaves whatever is at the old one alone. When the Link folder isn't where the map says,
the next `lnk` command asks where it went, or whether to make a new one
with `lnk loc create`. Creation refuses a nonempty `~/Link` and names
`lnk loc set link ~/Link` to select that folder while keeping its files.
Local Link never searches the disk for it. A move that fails
puts the files back, or says where they are.

### Use Another Disk

A location that holds data can be on another disk, such as Link Drive
(`link.drive`), your agents' work (`link.agents`) or the archive
(`link.archive`). The Link folder can't, since it stays in your home
folder. Settings and grants stay in Link Safe, and programs stay in
`~/.lnk/exec`. `lnk loc set` moves files only within one disk, so copy the
folder to the other disk and delete the original, then set the location:

```sh
lnk loc set link.drive /Volumes/Big/Drive
```

### Finish a Move

A move also points the paths your agents' harnesses keep at the new
place. A file or folder it can't read, write or reach, such as one an
agent made unreadable, keeps none of the others from it. The move names
each one left and fails. Link remembers which files those are and each move
they missed, so once you mend them, or after a move cut short, the same
command finishes it, and so does moving any other location:

```sh
lnk loc set link ~/Documents/Link
```

Only the files left are changed then, or every file in their folders where
there were too many to list, so an old place you use again for
something else keeps its name in every other file. Where a file left is
gone, the folder it was in is changed in its place, in case that's where
you moved it.

## Check for Staging Files

Preparing a run cleans expired atomic-write staging from Link Safe.
`lnk loc check` lists old staging in your data without deleting it,
and `--json` returns an array of paths.
[Abandoned Staging](../../../../packages/files/docs/more/libraries/files/files.md#abandoned-staging)
gives the age, cadence, and scan boundaries.

```sh
lnk loc check
```
