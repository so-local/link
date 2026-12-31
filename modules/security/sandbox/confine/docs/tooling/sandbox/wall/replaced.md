# Replaced Paths

[A Linux sandbox](README.md#the-sandbox-on-linux) hides a path, or keeps it
read only, with a mount over it. Linux drops a mount once what's under it is
replaced, as an editor replaces a file it saves. So `lnk-sandbox cover` runs
beside a sandbox that hides or keeps something in a folder it shows, and
covers the path again.

## Replacement Helper

The helper joins the sandbox's mounts as their owner, with the right to mount
and to walk into folders alone. It watches the folders above each such path,
and mounts over the very file or folder put there, or the disk mounted there.
The sandbox's program starts once it does, and it ends as the sandbox does.

### Without a Watch

Linux lets each user run 128 such watches unless told otherwise
(`fs.inotify.max_user_instances`), one for a sandbox, and another program may
take them all. The helper then looks at each path itself until it gets one:
up to 250 times a second while the folders above change, and 20 once they rest.
The run says so.

### In a Folder That Keeps Changing

A program can change a folder all the while, and each change is heard. The
helper then rests between looks, for four thousandths of a second at most, so
that costs a small part of one processor.

### What Can't Be Covered Again

A program is stopped where that fails, as when a link is put at a covered
path, and the run says which path it was. Where the helper can't start, neither
does the program. The helper mounts something first to try it. Only on a machine that can't, whoever
asks, [does a run go
on](../../../../../docs/tooling/sandbox/security/gaps.md#where-nothing-is-covered-again),
and says so.

## Files Replaced or Taken

A program that tries all the while can win the moment before a path is covered
again. The program can put its own file there, or move yours to another name.
Both files are the same user's, made in the same folder, so nothing tells whose
is whose. The run names each hidden or read-only path the first time one is
replaced, and lists them all as the run ends, with each that held something at
the start and is gone. Look at what's in each before you use it.

## Second Names

A cover is over one name of a file. A program that opens a file in the moment
before it's covered can give it a second name in a folder it writes, a hard
link, which would stay open after the run. So the helper holds each file it
covers again, and hears of its names.

### One Made Since the Run Started

The program is stopped once such a name is found in what it may write, and the
run says which file to look at and remove. One made as the run ends is said
then. A name where nothing has changed since the run started was there before,
so it stops nothing.

### Editors' Own Files

An editor may save by a second name it removes at once, or keep a backup by
one. The helper waits a fifth of a second for the first to go. A backup in a
folder the program can't write stops nothing, but one in the project does.

### Folders That Can't Be Read

The program is stopped where a folder it could reach can't be looked through,
since a name may be in there. A folder of another user's that this user can't
enter is passed over, as no program of this user's can name a file there.

### One a Hidden File Already Has

A hidden file that has a second name in what the sandbox shows is open by that
one from the start. The run says which, so that you can hide it too.
