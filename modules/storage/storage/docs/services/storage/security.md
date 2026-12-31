# Security

What [buckets](README.md) protect: your files and their copies in your
own clouds, against losing the last good copy, and the keys to those
clouds. Files go straight between this machine and your clouds, and
buckets use your own cloud accounts and bills: Local Link holds no
storage for you.

## Cloud keys

Where the keys to your clouds are kept, how they're asked for, and how
each rclone run is handed the one it needs.

### `rclone.conf`

Keys are in `~/.lnk/safe/storage/rclone.conf`: mode 600, in a 700 folder.
Link's edits are atomic, and each holds one lock, so two commands at once
lose neither's. A sign-in token rclone refreshed is saved only while its
cloud is still connected. rclone's own setup works on a private copy,
whose changes are saved once it ends, so no command waits on a browser
sign-in.

### Secrets at a prompt

Secrets are typed at a prompt with echo off. `connect <type> key=value`
refuses any setting rclone marks secret or sensitive, such as passwords,
keys, account ids and hosts. `lnk storage` asks for those itself, and for
what a type's sign-in needs pasted, with echo off, and hands each to
rclone in its environment, never on a command line. rclone prints none of
the settings it wrote. Link also counts as secret a few settings rclone
doesn't mark, such as a WebDAV storage's `headers`.

### Signing in on another computer

Answer no to the web browser, and `lnk storage` shows the `rclone
authorize` command to run on a computer that has one. rclone's own
version of that command holds every setting you gave, a `client_secret`
among them, encoded but not encrypted. Link's holds none of them. It
names the variables to give yours in on the other computer, such as
`RCLONE_DROPBOX_CLIENT_SECRET`.

### AWS and Google Cloud

On AWS and Google Cloud, a bucket signs in as its [`lnk cloud`](../../../../../cloud/cloud/docs/services/cloud/README.md#platforms) [account
and nothing else](../../../../../compute/box/docs/services/boxes/security.md#keys).
`rclone.conf` holds none of that sign-in. Each rclone run on the bucket
gets the account's from `lnk cloud`: its settings in [the run's own
settings file](#a-runs-own-settings-file), and the variables its cloud
reads a login from, such as `GOOGLE_APPLICATION_CREDENTIALS` for a
person's Google login, in that run's environment.

#### The shell's own keys

For those runs the shell's own `AWS_*` and
`GOOGLE_APPLICATION_CREDENTIALS` are removed, so the account used is the
one connected, never whatever the shell says at that moment.

### Encryption passwords

Encryption passwords are kept in the same file, obscured. That is not
encryption: the file's permissions protect it. It's the only stored
copy. [`lnk uninstall`](../../../../../../docs/more/modules/guide.md#uninstall) deletes it unless you keep `buckets`, and says so.

### On a Mac

On a Mac, the cloud keys and encryption passwords Link writes are in the
[Keychain](../../../../../../docs/more/architecture/security.md#secrets-in-the-keychain) instead,
and `rclone-keychain.toml` beside `rclone.conf` lists which.

#### How a run gets them

Each `lnk storage` command reads them from the Keychain once, holds them
in memory while it runs, and writes those a run needs in [the run's own
settings file](#a-runs-own-settings-file). A sign-in rclone saves
itself, such as a Google Drive token, stays in the file.

### Other storage

Other storage (`connect b2`, `drive`, `sftp`, ...) is set up by rclone's
own questions; its keys or sign-in tokens go in the same settings file.
`lnk storage connect` refuses rclone types that wrap other remotes (`crypt`,
`alias`, `union`, ...) or aren't storage (`local`, `http`, `memory`).

### A run's own settings file

For every command, and for another module's objects kept in an owner's
bucket through `lnk storage`'s engine, rclone is handed, for each run, a settings file of its own (mode 600, `~/.lnk/safe/storage/runs/`) holding
only the sections that run reaches, its secrets from the Keychain too,
never any of them in its environment. It's read back and removed once
the run is done; one a killed run left is removed at the next start
(and any after a day). Each engine holds a lock while it runs, which says
whether what's there is still in use.

## Files Link keeps

All in `~/.lnk/safe/storage/`, each named in
[Files](files.md):

- `clouds.toml`: which clouds are connected, and which bucket is which
  folder's.
- `keys-made.toml`: which keys Link made for owners' buckets may still
  work, never a key.
- `rclone.conf`: cloud keys and encryption passwords (see above).
- `manifest-<personal or kind-id>.json`: what went where, each file's
  size and modification time, when each copy was last checked, and
  which version it was then.
- `engine`: the pinned rclone.

### Files a killed run leaves

The engine starts anew for each `lnk storage` command and each call to an
agent's bucket. Each start removes what a killed run left. A file the run
was still writing goes at the first start a minute later.

### Temporary files and folders

Each rclone run gets its file list in a file in
`~/.lnk/safe/storage/runs/`, mode 600 and created new, deleted
afterwards. One a killed run left is removed at the engine's next start. The
files a push of [an owner's folder](#links-stay-inside-the-folders)
sends are copied to a folder there, mode 700, removed as the push ends,
or at the engine's next start after a power cut. The files a pull gets
[arrive in one](#pulled-files-arrive-apart) the same way. Many objects a bucket keeps for an agent, read at
once, pass through such a folder too, decrypted, removed once read or at the
engine's next start.

### Files on a drive

A drive cloud's backup folder is created 700. Beside it,
`local-link/.lnk/drive` holds the drive's ID, a random name and no
secret, which stays when the cloud is deleted. Only a plain file there
is read, and anything else in its place is no ID.

#### On a drive others write to

Someone else who writes on the drive could put a link where Link keeps
a folder, leading to one of yours on this computer. So every command
looks at `local-link` and each folder down to the bucket, and refuses
one that is a link. A file whose own folder in the bucket is a link is
neither sent, brought back nor taken for a copy.

#### A link put there later

What's on the drive can change right after Link looks, so nothing that
writes or deletes there depends on the look alone. Link opens the
drive's folder once, reads its ID there, and works in that same folder,
whatever takes its place meanwhile. It makes and deletes a bucket's folder itself, each folder opened from the one above
it and never through a link: a link inside goes, and what it leads to
stays.

##### How rclone is held

rclone sends and deletes files while the system lets it write only in
the bucket's own folder, which Link opened: with Landlock on Linux and
Seatbelt on macOS. A write that a link leads out of it is refused.
So an rclone flag that writes elsewhere on this computer, such as
`--log-file`, doesn't work when sending to a drive.

##### Copies are read by Link

A pull from a drive that isn't encrypted is copied by Link, not rclone:
each file opened from the drive's own folder, following no link. So no
file of this computer's comes as if it were a copy, for the next push to
send. From an encrypted drive rclone reads, and what isn't encrypted
with its password doesn't open.

#### What that leaves

A few things aren't covered:

- Linux before 5.13, or with Landlock off, can't hold rclone so. Link
  still looks before and after, and says that a link put there in
  between could lead rclone outside the drive.
- Landlock doesn't judge a change of a file's time or permissions, so
  on Linux such a link could have a file's time changed, never what it
  holds. Seatbelt refuses that too.
- Landlock before Linux 6.2 doesn't judge emptying a file. rclone opens
  a file to write before it empties it, and that is refused.
- A check isn't held as it reads. A link put there between the look and
  the read can have a file of yours compared as if it were the copy. It
  gives whoever writes on the drive nothing new: they can delete a good
  copy right after `clean` proved it. Where others may, keep one in
  another cloud too.
- [`lnk storage rclone`](#lnk-storage-rclone-is-unguarded) isn't held to
  anything.

## The engine

rclone at a pinned version, downloaded over HTTPS from its GitHub
releases and installed only if its SHA-256 matches the one in the
module's source. Archives over 100 MB are refused.

### Its pinned sums

The pinned sums come from rclone's `SHA256SUMS`, checked against its
release signer's PGP signature when pinned.

### How it runs

It runs with its own settings file and every `RCLONE_*` variable removed.
File names are always passed to rclone after `--` or in a file list,
never where rclone would read them as options.

### `LNK_RCLONE`

`LNK_RCLONE` points at another rclone, for tests. Whoever can set it can
already run programs as the user.

## Keeping a good copy

What `clean` proves before it deletes, and what `push` does and doesn't
check.

### What `clean` guarantees

At the moment it runs, every connected cloud has a copy of each file
that matches the file here, and every file was reported on. The check is
MD5 on S3 and GCS, through the encryption for encrypted clouds, or a
byte-for-byte read where the copies have no checksum, encrypted or not.
That catches missing, truncated and corrupted copies.

#### On S3, a checksum the uploader set is not taken

S3 computes an object's MD5 only for an upload in one part, in its
ETag. For an upload in parts, rclone takes the MD5 from the object's
`md5chksum` metadata, which whoever uploaded it sets and S3 never
checks. Anyone who can write to the bucket could replace a file with
junk carrying the original's MD5, a box with an owner's bucket's key
included.

#### So it reads them back

On aws, s3 and rclone `s3` clouds, `clean` first asks for each object's
metadata (one request per file) and reads back every copy that carries
an MD5 there, through the encryption too.

#### A copy is proved once

On those clouds, what a `clean` proved (its dry run included) is kept
in the manifest: the file here, by its size, inode, and modification
and change times to the nanosecond (a write here that puts the
modification time back still moves the change time), and its copy, by
its size and the time S3 wrote it, from a listing that reads no file.

#### Why S3's time

Only S3 sets that time, so a copy written since in one request shows
another and is checked again. An upload in parts takes the second it
began, so junk of the copy's size finished after a `clean` from an
upload begun the second the copy was written would list as the copy
does.

#### Uploads not finished

So before it checks, `clean` asks S3 for the uploads in parts begun and
not finished (`rclone backend list-multipart-uploads`): a copy with one
on its name, or written in the second the check began, or on a cloud
that can't say, is checked but not proved. One finished before the
check is read back as the junk it is, and one begun after it begins in
a later second than the copy's.

#### A later `clean`

A later `clean` finding both as they were takes the copy as proved,
without asking for its metadata or reading it back. The first check of a
copy still asks for its metadata, one request per file, 32 at a time:
rclone shows an object's ETag only through it.

#### A copy written during the check isn't taken

The copies are listed again after a check that checked any; one written
in between, to swap a checked copy for junk carrying its MD5, is
reported as written while it was checked, and nothing is deleted.

#### Links and overlapping folders

A "copy" in a drive cloud that is the file itself, by a hard link, is
refused, and so is one [reached through a link](#on-a-drive-others-write-to).
Every command refuses a drive cloud whose backup folder has come to
overlap Link's folders. A file changed or replaced after the check, or
now reached through a link, is kept.

### What reading back costs

Reading back costs what a download does, and takes as long, once per
copy: a dry run then a `clean` reads it once. rclone sends a file over
200 MiB in parts, with its MD5 in that metadata, so those are the copies
read back. An archived copy can't be read until it's restored, so
`clean` keeps such a file here. `push` and `pull` read back only copies
with no checksum at all.

### What `push` takes

`push` takes the checksum the cloud reports, so it doesn't notice a copy
replaced this way and doesn't send the file again, `--replace` included:
reading every copy back on every push would cost a download each time.
`clean` finds it and says it differs. To send the file again regardless
of checksums:

```sh
lnk storage push photos/2019 --recheck --replace -- --ignore-times
```

### A copy changed behind Link's back

Each check that proves a copy keeps how its cloud lists that copy: its
modification time, and its checksum where the listing holds one without
reading the file. A copy written again since, by anyone, lists
otherwise. `lnk storage list --tree --refresh` then marks it `≠`, and
`pull` never brings it back as good. `pull --replace` takes it as it
is, as you choose. A copy written again with its listed time and
checksum set back to the old ones goes unseen until `clean` reads it.

### What no check protects against

A cloud losing data later, a closed cloud account, lost keys or a lost
encryption password, or a cloud that sets out to deceive: the provider
writes the ETag too, and MD5 is not collision-resistant against an
attacker. On other storage rclone reaches, such as Backblaze B2 or
Azure, the checksum of a large upload can also be the uploader's word,
and `clean` takes it.

### Local files

What keeps a bad file here from replacing a good copy, and a file from
being taken for another.

#### Bad local files can't overwrite good copies

`push` refuses to replace a copy that differs unless `--replace`, so
files corrupted or encrypted by ransomware here are reported instead of
sent. Where a bucket won't say whether it has a copy, as with a key that
may list and write but not read, `push` lists the folder and sees it
there. With `--replace`, a copy that one of rclone's flags keeps, such as
`--update`, stays and is reported. Files never pushed are only as safe as
this machine.

#### `push` trusts size and modification time

A file with the same size and modification time, to the nanosecond
where the file system keeps them, as when its copy was checked is
skipped unread, once its cloud still lists that copy as it was. A file
changed without either changing, a copy damaged where it lies, or [one the
listing can't tell](decisions.md#what-the-listing-can-miss) goes unnoticed by
`push`; `push --recheck` and `clean` check every file.

#### Names clouds store differently are skipped

A file whose name has control characters, or the look-alike characters
rclone uses for them, is never pushed or cleaned, so two such files
can't be taken for one another.

#### A name can't draw on your terminal

Anyone who can write to a bucket names its files, so every name `lnk
storage` prints, `lnk storage list --tree` among them, has its control
characters and those that turn text around left out. The exception is
[`lnk storage rclone`](#lnk-storage-rclone-is-unguarded), which hands
rclone your terminal: what it prints is rclone's.

#### Links stay inside the folders

`push` and `clean` skip symlinks. `pull` refuses any file whose way from
the folder goes through a link, which could lead outside it, for
example into `~/Library/LaunchAgents`.

#### An owner may run while its folder is pushed

An agent can swap a folder for a link after `push` looked. So `push`
first copies the changed files of an owner's folder to one only Link
writes to, following no link on the way, and rclone sends and checks
those. A stopped owner's are copied too, since something may start it
meanwhile. A file that can't be reached so is left out with a warning.
Your own files are sent from where they are.

##### What the copies take of the disk

A copy is a clone, which takes no room, where the disk makes one, as
APFS and Btrfs do. Elsewhere up to 1 GiB is copied, sent and removed at a
time, or one larger file alone, never past the length it had when Link
looked. Copies leave 256 MiB free. A file that doesn't fit is left out,
saying how much room is missing, and the others are sent.

#### Pulled files arrive apart

An owner may start again as `pull` runs, or leave a program behind that
writes on, and an agent you gave a folder of yours may write there. Any
of them can swap a folder for a link. So rclone writes what it gets to a
folder only Link writes to. Link then moves each file into place,
following no link on the way, and names one it couldn't. Without
`--replace`, a file written there meanwhile is kept. A file here that
matches its copy isn't downloaded again.

##### What a pull takes of the disk

Up to 1 GiB arrives at a time, or one larger file alone, never more
than is free beside `~/.lnk`, and is in its place before the next. A
file larger than what's free there is left out, saying how much is
missing, and the others come. Moving takes no room, unless the folder is
on another disk. A pull cut off, killed outright too, keeps every part
put in place and removes the rest.

##### rclone's flags for a pull

rclone sees that empty folder, not yours, so Link does what the flags
about files already here say, as it puts each in place:

- `--update` keeps one newer than its copy, and `--ignore-existing` and
  `--immutable` keep every one.
- `--existing` brings only files that are here.
- `--backup-dir` and `--suffix`, with `--suffix-keep-extension`, keep
  the one replaced, once the new one is here whole.
- `--dry-run` says what would come, and asks nothing of a cloud.

Those Link can't do are refused before anything is brought:
`--size-only`, `--compare-dest`, `--copy-dest`, `--refresh-times`,
`--interactive`, and any that picks files, such as `--exclude` or
`--max-age`: name the files to pull instead. From a drive that isn't
encrypted, those that would stop it early, such as `--max-transfer`, are
refused too, and no other flag but `--dry-run` does anything, which the
pull says.

##### Flags refused both ways

A push and a pull refuse `--config`, and any flag for one kind of
storage, such as `--s3-endpoint` or `--crypt-remote`, but those for how
files move or what they're stored as, such as `--s3-chunk-size` or
`--gcs-storage-class`: a cloud's settings alone say where files go, and
that they're encrypted. A push refuses `--files-from` and its kind, and
without `--replace` also `--immutable=false` and `--no-traverse`: it
sends what its paths name, and replaces a copy only when you say so.

#### Cleaned files are deleted in place

`clean` opens each file's folder without following a link, looks at the
file there, and deletes that name through the same open folder. A file
changed, gone, or behind a link by then is kept and named. A program
that swaps two files of one folder in the moment between can have the
other one deleted, and never one outside the folder.

#### What comes can run on its own

Whoever can write to a cloud that isn't encrypted chooses what a pull
brings, and some files run without being asked to: a `.envrc`, Git's
hooks and settings, an editor's tasks. `pull` brings them, since they
may be yours, and warns, naming one.

#### The folders are kept apart

A command that touches files refuses to work when your files' folder
and an owner's are one inside the other, or when either is or holds
your home folder or Link's settings. A module that keeps owners but
can't list their folders no longer stops it. Its folders are [left out
with a warning](#when-a-module-doesnt-answer).

### Deleting from clouds

`remove` counts a copy in another cloud as kept only if a check proved
it the same version as the one removed, and a listing of that cloud, made
now, has it as it was then.

## Who can read the files

Who reads your files in a cloud depends on `--encrypt`, and what a
bucket's name and labels say of you.

### With and without `--encrypt`

Without `--encrypt`, the cloud provider, and anyone with access to the
bucket. Buckets Link makes are private, GCS ones with uniform
bucket-level access. With `--encrypt`, rclone's `crypt` encrypts
contents (XSalsa20-Poly1305) and names before upload.

### Bucket names say nothing about you

`lnk-bucket-` and 12 random characters, since bucket names are global
and anyone can test whether one exists.

### Labels do

An owner's bucket, in a cloud from `lnk cloud`, is labelled
`lnk-folder` (its owner's ID, name-safe), `lnk-folder-name` (its owner's
name) and `lnk-owner` (your account's owner ID, `acct-<id>`). Anyone who
can list the account's buckets can read them, as with a box's tags.

#### Who can change the labels

Only your account changes them, through the
[storage interface](more/protocol.md#lnk-storage-label---owner-kindid-namevalue):
the key a box gets for an owner's bucket reaches its objects alone
(aws's `s3:GetObject`, `PutObject` and the like, gcp's
`roles/storage.objectAdmin`), never its labels.

## Owners' folders

A folder another module says is its own (`storage.folders`) is an
owner's, [its owner named by a stable ID](../../../contract/docs/services/storage/more/contract.md#owners), `<kind>:<id>`.
`lnk storage` treats the kind as data, and keeps only the ID: a person's
`--owner <kind>:<name>` is resolved by the module that keeps the kind
(`storage.owner`). Each owner's folder has its own bucket, always
encrypted, apart from yours. Link backs both up with the key you
connected, which reaches both.

### When a module doesn't answer

The commands that only read or change settings never ask which folders
are owners'. These are `list`, `show`, `create`, `connect`,
`disconnect` and `delete`, which read each bucket from `clouds.toml` by
its folder's key. Only `connect --owner-bucket` without `--owner` asks,
to find the one owner here, and refuses when a module doesn't answer.

#### Commands that touch files

The commands that touch files, `push`, `pull`, `tree`, `clean` and
`remove`, ask every module that answers `storage.folders`. One that
fails doesn't stop them. Its folders are left out, with a warning that
names the module and ends with what it last said on stderr. A path in
one of its folders is then in none of Link's folders, and refused. An
owner's folder is reached only while its own module answers, as before.

#### An owner's folder inside yours

That leaves one gap. While a module doesn't answer, `lnk storage` can't
tell whether one of its folders is inside your files' folder, [which it
refuses whenever it can tell](#the-folders-are-kept-apart). A push of your files could then
send that folder's files to your bucket, and `clean` could delete them
here once every cloud has a checked copy. Fix the module before pushing
or cleaning a folder that holds an owner's.

#### Settings commands without owners' folders

`disconnect` and `delete` count an owner's file as having its only copy
in the cloud whenever no other cloud has one, since where its folder is
goes unasked. A drive cloud is checked against your files' folder when
it's connected, and against every folder that answered before each
command that touches files.

### Its name-safe form

Where a name can't hold a `:`, an owner's ID is written `<kind>-<id>`
(`group-t4m9q2x7k1ab`): its rclone sections, its manifest, its folder
on storage with folders (`local-link/<kind>-<id>`), a cloud only for it
(`<cloud>-<kind>-<id>`) and its `lnk-folder` label. `lnk storage` takes
only an owner whose ID's id is lowercase letters and digits, and whose
form fits a label (63), so the form reads back to one ID alone.

### While it runs

`clean` and `pull` refuse in an owner's folder while its owner runs,
and when the module that keeps it can't say whether it does. `clean`
asks again right before deleting, and refuses if that module doesn't
answer then.

### Its password

Reconnecting an encrypted bucket, or taking an owner's in, needs its
password: `lnk storage connect` and `adopt` refuse one that doesn't decrypt a file
already there. A file's sealed first block decides, not its name: about
one name in 256 decrypts under a wrong password, by chance. A name
decides alone only when every file it checks is empty.

### A box's buckets

When an owner's folder moves here from a box, the box names its
buckets. Link takes only a name it gives an owner's bucket, in any
cloud: `lnk-bucket-` and 12 random characters, or
`local-link/<kind>-<id>` on a folder. In a cloud from `lnk cloud`, the
bucket must also be labelled as that owner's. So a box can't point an
owner's backups at another bucket or folder of yours.

### Found by their labels

Finding an owner's buckets by their labels takes, when you're logged
in, only buckets labelled with your login's `lnk-owner` for `lnk storage
restore`. A box's keys, revoking them and a move's buckets also take one
with no account, made before you logged in, and never one labelled as
another login's.

#### Two buckets for one owner

Labels are only what anyone who can make buckets in the account says,
so two buckets labelled as one owner's in one cloud are refused, both
named: delete the one Link didn't make.

### Objects beside its files

Another module may keep objects of its own in an owner's bucket, through
`lnk storage`'s engine, under `.link/`, which a push, a pull and a clean
of its files never touch. Names and contents are encrypted as the rest
of the bucket is.

## `lnk storage rclone` is unguarded

It runs the pinned rclone with Link's settings file, so it can do anything the
connected keys allow, including `sync` and `purge`, which delete. Link's
refusals apply only to its own commands. It has your terminal to itself,
so Link doesn't clean the names it prints.

## Gaps

What buckets don't protect, and a command whose meaning changed.

### Keys in a file

Outside macOS, keys and passwords are kept in private files. On macOS,
secret rclone settings go to the Keychain; Google Cloud credential files
still contain account authority. One connected account key can reach both
your bucket and owners'. See [known
limitations](../../../../../../docs/more/architecture/security.md#known-limitations).

### A module that doesn't answer

[While a module that keeps owners can't list their folders](#when-a-module-doesnt-answer), an owner's
folder inside your files' folder goes unnoticed, and is pushed and
cleaned as yours.

### Archive tiers

Archive tiers exist only on aws and gcp. Other storage classes need
`lnk storage rclone`.
