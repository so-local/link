# Storage

> Storage Keeps Your Folders in Your Clouds

**Storage backs up your folders to the clouds you connect, verifies each copy, and restores files when you ask.** Your cloud provider bills
for storage and transfers.

<!-- quickstart -->

## Create a Bucket

Create a bucket in your Amazon Web Services or Google Cloud account. Local
Link connects the account first if needed, then asks before it makes the
bucket. Add `--encrypt` to [encrypt your files](#encrypt-your-files) so only
you can read them.

```sh
lnk storage create aws
lnk storage create gcp
```

### Know What Storage Costs

Standard storage costs about $20 per TB a month and archive about $1.
Downloading from AWS or Google Cloud costs about $90 per TB. To stop paying,
[remove your copies](#remove-from-your-clouds) or
[delete the buckets](#delete-a-clouds-buckets). Disconnecting or
uninstalling deletes nothing in your clouds, so the bill continues.

### Approve a New Bucket

`create` makes one private bucket per cloud and tests the keys, deleting the
bucket if a test fails, or saying which it couldn't. A bucket bills for what
it stores, so Link asks first, here and at the first `push` that needs one.
`--yes` answers ahead. With no terminal and no `--yes`, nothing is made. A
folder on a drive or a bucketless rclone type isn't asked about.

```sh
lnk storage create gcp --yes
```

### Use a Bucket Name You Chose

`create` names each bucket `lnk-bucket-` and 12 random characters. To choose
the name, make the bucket in your cloud first, such as with `gcloud storage
buckets create gs://my-files-0123 --location US`, then connect it. Names are
3 to 63 lowercase letters, digits, `-` and `.`, unique across the cloud.
`--region` and `--project` place a bucket `create` makes.

```sh
lnk storage connect gcp --bucket my-files-0123
```

## Back Up a Folder

Copy a folder to every connected cloud and check every copy. Paths are in
Link Drive, `~/Link/Drive`, your own folder for files, or an [owner's
folder](#back-up-an-owners-folder). A relative path starts from the current
folder when you're inside one, else from Link Drive.

```sh
lnk storage push photos/2019
```

### How Push Behaves

`push` skips files unchanged since their check, never deletes anything in a
cloud, and keeps a cloud copy that differs unless you pass `--replace`.
Ctrl-C prints the command to run again, which skips all but about the last
5,000 files or 1 GiB. A file written while it's sent is named as not
checked, so push it again. Small files move 32 at once; if a bucket limits
requests, `--transfers 4 --checkers 4` is faster.

```sh
lnk storage push photos --cloud aws -- --bwlimit 10M --transfers 8
```

### See What Is Stored

See which files are here and in each cloud, even offline. Marks: `✓` checked,
`A` checked in an archive tier, `?` not checked, `≠` differs from the file
here, `✗` missing. `--refresh` finds files pushed from another machine and
copies changed behind Link's back.

```sh
lnk storage list --tree --level 2
lnk storage list --tree photos --refresh
lnk storage list --tree --dirs-only --level 3
lnk storage list --tree --json
```

### Archive Old Files

Archive tiers (S3 Glacier Deep Archive, GCS Archive) are cheap to hold and
costly to read back, so `lnk` asks before archiving or restoring. On AWS a
restore takes up to 12 hours; run `pull` again afterwards. Deleting early is
still charged for 180 days on AWS and 365 on Google Cloud, whether by
`remove` or `delete`.

```sh
lnk storage push old/scans --archive
```

### Free Up Space

`clean` checks every cloud again, then deletes files here only when every
cloud has a copy with the same checksum, and says what's missing otherwise.
No other Link command deletes your files here. `pull` brings them back.
[Security](security.md#what-clean-guarantees) says exactly what it proves.

```sh
lnk storage clean photos/2019 --dry
lnk storage clean photos/2019
```

## Restore Files

`pull` copies files back from the cheapest cloud that has them and checks
them. Quote globs and use `**` to span folders. It asks before an archive
restore or more than 1 GB of charged downloads. A file here that differs is
left alone unless you pass `--replace`.

```sh
lnk storage pull 'photos/2019/**/*.jpg'
lnk storage pull photos/2019 --cloud gcp
```

### Copies Changed in a Cloud

A copy rewritten in the cloud since its check is named as differing and isn't
written here. `pull` reads only the latest version any check saw. If that is
on an unmounted drive or a cloud you didn't name, nothing comes back. Take an
older copy by naming its cloud (`--cloud`, or `--remote` for a drive) with
`--replace`.

```sh
lnk storage pull photos/2019 --replace
```

## Connect a Cloud

Connect as many clouds as you like, and `push` copies to every one. A `drive`
is a folder, such as on an external disk, and costs nothing. Every other
non-AWS, non-Google storage is named with `--name` and picked with
`--remote` in `push`, `pull` and `remove`.

```sh
lnk storage create aws --profile work
lnk storage create s3 --endpoint https://0123abcd.r2.cloudflarestorage.com --key-id AKIAEXAMPLE
lnk storage create drive --path /Volumes/MyDrive
lnk storage create b2
lnk storage list
```

### Pick the Cloud Account

On AWS and Google Cloud, storage uses the [cloud account](../../../../../cloud/cloud/docs/services/cloud/README.md#connect-a-cloud-account)
your boxes use, and takes its name. `--cloud` picks the account, by default
the one named `aws` or `gcp`. An account connected for boxes holds no storage
until `lnk storage create` makes some.

```sh
lnk storage create gcp --cloud gcp-ci
```

### Show a Connected Cloud

Inspect one cloud: its folders, buckets, encryption, files and size, and when
a copy last matched. It never prints a secret or password. `lnk storage list`
summarizes every cloud, and both take `--json`.

```sh
lnk storage show aws
lnk storage show gcp
```

### Use a Bucket From Another Machine

`lnk storage connect` takes the same options as `create` but makes nothing,
and stops if the bucket is missing. `lnk storage list` on the first machine
shows bucket names. An encrypted bucket needs `--encrypt` and the password,
[checked against a file](security.md#its-password) and typed once in a terminal.

```sh
lnk storage connect gcp --bucket lnk-bucket-a1b2c3d4e5f6 --encrypt
lnk storage connect aws --bucket lnk-bucket-a1b2c3d4e5f6
lnk storage connect drive --path /Volumes/MyDrive --bucket local-link/personal
```

### Other rclone Storage Types

Storage copies files with rclone, a free program that knows many clouds. Any
type it knows, such as `b2`, connects by name. `--setting KEY=VALUE`
gives a setting, once for each; in a terminal you're asked for the rest, so
no secret is typed on the command line.

```sh
lnk storage create b2 --setting hard_delete=true
```

### When a Drive Is Not Mounted

Link marks a drive with an ID, so an empty mount or another disk is never
taken for it. `push` and `pull` go on with your other clouds and say what
wasn't done. `clean`, `remove`, `delete` and `list --tree --refresh` change
nothing until you mount it. If you erased or replaced the drive, disconnect
it and create it again.

### Use rclone Directly

Each cloud is an rclone remote with its own name, for what `lnk storage`
doesn't do, such as `mount`, `sync` and `serve`. Link's safety checks don't
apply, and `sync` deletes. Afterwards run `lnk storage list --tree --refresh`.
`lnk storage rclone config` is rclone's own setup.

```sh
lnk storage rclone lsd aws:
lnk storage rclone mount aws: ~/mnt
```

## Encrypt Your Files

With `--encrypt`, files and their names are encrypted on this machine before
they're sent (rclone's `crypt`, XSalsa20-Poly1305), so only holders of the
password can read them. Sizes and modification times stay visible to your
cloud. Link makes a 32-character password and shows it once. Save it in a
password manager: without it and this machine's copy, nobody can read your
files.

```sh
lnk storage create gcp --encrypt
```

### Keep Encryption Settings in Mind

Encryption is fixed per bucket when you create or connect it. A bucket with
unencrypted files can't switch: disconnect it, create a new encrypted one and
push again. A bucket you named yourself asks you to choose a password. It's
kept in the Keychain on a Mac, else in `~/.lnk/safe/storage/rclone.conf`,
[obscured, not encrypted](security.md#encryption-passwords), and no command shows it again.

```sh
lnk storage connect gcp --bucket my-files-0123 --encrypt
```

## Back Up an Agent on a Box

When you move an agent to a box in Google Cloud, its buckets and password go
with it, with a service account key that reaches only those buckets. The box
holds none of your cloud accounts, so the agent never reaches your own files.

```sh
lnk agent move gcp --agent work
```

### Back Up an Owner's Folder

Some folders belong to an agent or a team rather than to you, such as an
agent's files or a team's shared folder. Storage calls that agent or team the folder's owner. Each gets its own bucket in every cloud, made on first push
after your yes, and always encrypted with one password per owner. The same
commands work on it, but `pull` and `clean` refuse while its owner runs, so
stop the owner first. [Security](security.md#owners-folders) has the details.

```sh
lnk storage push <folder>
lnk storage clean <folder>
```

### Connect an Owner's Bucket

`--owner-bucket` adds the bucket of an [owner's folder](#back-up-an-owners-folder) and asks for its
password. `--owner <kind>:<name>` says whose, and defaults to the only owner
with a folder here.

```sh
lnk storage connect aws --bucket lnk-files-0123 --owner-bucket lnk-owned-0123 --owner group:research
```

### Folders That Move or Live Elsewhere

An owner's buckets move with its folder. On a box, the folder backs up with a
key that reaches only its bucket, and buckets are found by their labels if a
machine is gone. A folder a module keeps on a cloud account is pushed and
pulled through that module; a file that differs is kept without `--replace`,
and only rclone's `--dry-run` works.

## Remove From Your Clouds

`remove` deletes copies in every cloud, or only those named with `--cloud`
and `--remote`, and keeps the files here. It takes files and folders, never
a cloud's name. It keeps a file's last copy unless
you pass `--everywhere`. A copy counts only if it's there now, checked and the
same version, so `push` or `pull` first to check. A full, read-only cloud
still allows `remove`.

```sh
lnk storage remove old/drafts --cloud gcp
```

### Disconnect a Cloud

`disconnect` forgets a cloud and deletes nothing in it, printing the command
to bring it back. Save the cloud's encryption password first, because this
computer forgets it. `disconnect` asks first when a file's only copy or an
agent's data is there. A box backing up there stops until you move its agent
home and out again.

```sh
lnk storage disconnect gcp
```

### Delete a Cloud's Buckets

`delete` deletes the buckets `create` made, yours and owners', or Link's folders
on a drive, and always asks first. It refuses a cloud that holds a file's only
copy or an agent's conversations, memory and jobs, or that it can't list. Add
`--everywhere` to delete those too.

```sh
lnk storage delete aws
```

### Remove Storage From This Computer

Settings, keys and passwords are in `~/.lnk/safe/storage/` (Keychain for
secrets on a Mac), listed in [Files](files.md). [`lnk mod remove storage`](../../../../../../docs/more/modules/guide.md#add-or-remove-a-module)
keeps that folder. [`lnk uninstall`](../../../../../../docs/more/modules/guide.md#uninstall) deletes it unless you keep `buckets`, along
with the only copy of passwords Link made, so save them first. Nothing in
your clouds is deleted.

## Trust a Copy and Fix Failures

[Security](security.md) says when a copy is trusted and what encryption
protects, [Troubleshooting](troubleshooting.md) fixes transfer and sign-in
failures, and [Decisions](decisions.md) explains the design.

### Build on Storage

Programs reach storage as the [Interface](more/protocol.md) documents. The
[Storage Contract](../../../contract/docs/services/storage/more/contract.md)
defines owner folders and the typed requests between modules.

<!-- docs-tree:start -->

## Docs

### Pages

- [Storage Files](files.md): The files `lnk storage` keeps in `~/.lnk/safe/storage/`, and what each one holds

### More

- [Interface](more/protocol.md): What other programs can rely on from `lnk storage`
- [Decisions](decisions.md): Why buckets work the way they do
- [Security](security.md): What buckets protect: your files and their copies in your own clouds, against losing the last good copy, and the keys to those clouds
- [Troubleshooting](troubleshooting.md): What to do when [a `lnk storage` command](README.md) refuses or misses files

<!-- docs-tree:end -->
