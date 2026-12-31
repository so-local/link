# Troubleshooting

What to do when [a `lnk storage` command](README.md) refuses or misses files. Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk storage list
```

## "is in none of Link's folders"

Move the files into `~/Link/Drive` or an owner's folder: `lnk
storage` takes only paths in them.

## "Leaving out the folders the ... module keeps"

A module that keeps owners, such as `agent`, failed when asked which
folders are its owners'. The warning ends with what it last said. The
command goes on with your files, and refuses a path in that module's
folders. Fix or update the module, then run the command again.

```sh
lnk upgrade
```

## `clean` or `pull` refuses in an owner's folder

`pull` and `clean` refuse while the folder's owner runs, or when the
module that keeps it can't tell, since it could change the files
meanwhile. Stop the owner with that module's command first.

## "names no owner here"

`--owner <kind>:<name>` is resolved by [the module that keeps that kind](../../../contract/docs/services/storage/more/contract.md#owners).
With no such module installed, or no owner of that name, there's nothing
to name: install the module, or check the name with its own list.

## `tree` misses files from another machine

`tree` works offline, from the manifest this machine keeps. `lnk storage list --tree
--refresh` lists the clouds again first, and finds them.

## "... is a link, and Link keeps a folder there"

Something put a link on the drive in place of one of Link's folders. It
could lead to any folder on this computer, so [nothing was done through
it](security.md#on-a-drive-others-write-to). If you moved the folder
yourself, move it back in place of the link. If you didn't, remove the
link, not what it leads to, then push again.

## `create` killed while making a bucket

It names each bucket right before making it, and saves it once it's
tested. Killed in between, it can leave an empty bucket: delete the one
it named in your cloud's console, then create again.

## "is already connected"

Each cloud counts as a copy of its own, so one drive or bucket can't be
connected under two names: with one copy there, Link would take it for
two and could delete the only one without a warning. Storage with
folders, such as SFTP or WebDAV, is one place whichever folder you name.
Use the name in the message, or `lnk storage disconnect` it first to
give it another.

### Disks copied from connected ones

Copied whole, it says it's the same drive, and a push sends it what it
lacks, as if it were that one. To use both, delete the
folder `local-link/.lnk` on the copy, then connect it: it gets an ID of
its own.

### What Link can't tell

Storage you sign in to in a browser, such as Google Drive, doesn't say
which account it is in its settings, and one address can be written two
ways, as a name and as a number. Connect one account once.

## Files changed during a pull

A program wrote the file as the pull ran, so it was kept. Move it away
and pull again, or pull with `--replace` to take the cloud's copy.

## "that password doesn't open the files already in ..."

`lnk storage connect` and `adopt` refuse a password that doesn't decrypt a file
already there: use the bucket's original password.
