# Locations

`lnk loc` shows where Local Link keeps each of its locations on this
machine, and moves one. `loc` is short for `location`, the group's full
name. The Link folder, `~/Link`, is one of them, and
[Where Local Link Keeps Things](../../../../docs/more/reference/locations.md)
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

## Set a Location

`lnk loc set` moves a location and everything inside it, then
updates the map. Here the Link folder moves into `Documents`:

```sh
lnk loc set link ~/Documents/Link
```

When you already moved the files yourself, the same command points Local
Link at their new place. When the Link folder isn't where the map says,
the next `lnk` command asks where it went, or whether to make a new one
with `lnk loc create`. Local Link never searches the disk for it.

## Check for Staging Files

Preparing a run cleans expired atomic-write staging from Link Safe.
`lnk loc check` lists old staging in your data without deleting it,
and `--json` returns an array of paths.
[Abandoned Staging](../../../../packages/files/docs/more/libraries/files/files.md#abandoned-staging)
gives the age, cadence, and scan boundaries.

```sh
lnk loc check
```
