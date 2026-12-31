# Google Cloud

> Google Cloud, Your Agent's Next Address

**Run your boxes and keep your storage in your own Google Cloud account.** The Google Cloud adapter, `lnk-gcp`, works with accounts, buckets, boxes and images, through gcloud. `lnk cloud`, `lnk box` and `lnk
storage` run it by [the cloud contract](../../../../../../modules/cloud/cloud/contract/docs/services/cloud/more/adapters.md);
nobody types it. Connect the Google Cloud account you want Link to use.

```sh
lnk cloud connect gcp
```

## Adapter Interface

The Google Cloud adapter implements the requests defined by
[Cloud Adapters](../../../../../../modules/cloud/cloud/contract/docs/services/cloud/more/adapters.md).
It reads each request as a typed command line and dispatches it to
Google Cloud's resource APIs. Use the public cloud, box, and storage
commands for interactive work.

## An account

`lnk-gcp connect` connects a Google Cloud account as one identity
that gcloud, rclone and Google's libraries all act as. The identity is
a credential file, or the Compute Engine machine's own service account.

### The credential file

A service account's key (`--credential-file`), or your own login's application
default credentials (`gcloud auth application-default login`, once).
The file is kept in Link's settings (`gcp/credentials/<name>.json`,
only yours), so every part of Link using the account is the same
identity.

### Connecting With Another Key

A new key is kept beside the one the name had, and the old one is removed
only once Google Cloud accepts the project with the new key and the account
is saved. A `connect` that fails changes nothing. Without `gcloud`, the key
can't be tried, and `connect` says it wasn't checked.

### Signing In With Your Login

Signing in with your login runs `gcloud auth login` when gcloud has no
account signed in, then `gcloud auth application-default login`. Both
open a Google page where you approve the sign-in and read its code back
from your terminal, so they run only in a terminal. With no terminal,
`connect` refuses before anything starts and names `--credential-file`
and `--machine`, which need no sign-in.

### When gcloud Is Signed In as a Service Account

gcloud may already be signed in as a service account, as after `gcloud
auth activate-service-account --key-file key.json`. Link acts as a
service account through its key, and gcloud doesn't hand the key out.
When `GOOGLE_APPLICATION_CREDENTIALS` names that account's key, the
variable Google's libraries read it from, `connect` connects with that
key as `--credential-file` would, says so, and needs no terminal. When
the variable is unset, or names another account's key or a file that
isn't a key, `connect` refuses and names `--credential-file`.

### Link's Own Sign-In Folder

The second sign-in runs in a gcloud settings folder of Link's own
(`CLOUDSDK_CONFIG`, `gcp/credentials/sign-in`), so your own application
default credentials, in your gcloud folder, stay as they were. Link keeps
what it saved as the account's credential file and removes the folder.

### This Machine's Service Account

On a Compute Engine machine, `--machine` connects the service account
attached to that machine, and Link writes no credential file. A
Compute Engine machine has a metadata server, an address only programs
on that machine reach, where Google Cloud says what the machine is. The
adapter reads the account's email, the project and the zone there, and
`--project` and `--zone` replace the project and the zone it reads.

```sh
lnk cloud connect gcp --machine
```

The account's settings name the metadata server (`GCE_METADATA_HOST`)
and the account (`CLOUDSDK_CORE_ACCOUNT`). gcloud, rclone and Google's
libraries each fetch short-lived tokens from the metadata server
themselves, so no secret leaves Google Cloud's hands. A machine with no
metadata server is refused, and so is a machine with no service account
attached. `--machine` is never given with `--credential-file`.
Signing a result upload has no key to sign with, so IAM signs it, and
the account needs permission to sign as itself (the Service Account
Token Creator role on itself).

### Saved Identity

Both credential-file kinds explicitly select the saved file for gcloud too.
Previously saved accounts with only `GOOGLE_APPLICATION_CREDENTIALS`
receive the same SDK override at each call. See
[credential isolation](gcp/security.md) for its limits.

### Its flags

[`lnk cloud connect gcp`](../../../../../../modules/cloud/cloud/docs/services/cloud/README.md#connect-a-cloud-account) passes its flags on: one type, read from flags
or a specification file alike.

### Its CLI

When boxes need gcloud and it's missing, it installs it for you from
Google's own archive at `dl.google.com`, unpacked into Link's settings
folder (`~/.lnk/safe/gcp`), for you only: no administrator rights, and its
installer runs without touching your shell's settings. The archive is the
version the adapter pins, checked against the SHA-256 it pins with it
before it's unpacked.

#### When It Installs

`connect` asks first in a terminal, and with no terminal it installs
gcloud and says so. Every command [`lnk box`](../../../../../../modules/compute/box/docs/services/boxes/README.md#boxes) and [`lnk storage`](../../../../../../modules/storage/storage/docs/services/storage/README.md#storage) run that
calls gcloud installs it first, so [`lnk box create gcp`](../../../../../../modules/compute/box/docs/services/boxes/README.md#create-a-box) works on a
machine that never had gcloud. One install runs at a time,
and a second command waits for it, then uses it.

## Boxes

Each box is a Compute Engine instance of Ubuntu LTS in the default
network, named `lnk-<box id>` and labelled with its name, ID and owner.

### Its keys

It's reached over SSH with Link's certificates, which its first boot
trusts, and is made with no key in its `ssh-keys` metadata. Another
computer's key is merged in there while the box is made to trust that
computer's certificates, and `remove-keys` takes Link's out again. The
host keys its first boot pinned are kept in its metadata too,
`lnk-host-keys`.

### Its Host Keys

It's made with `enable-guest-attributes=TRUE` in its metadata, so
Google's guest agent on the box publishes its SSH host keys in its guest
attributes, under `hostkeys/`, one attribute for each key type.
`hostkeys` reads those keys before the serial console's block, since
other boot output written to the console can land inside that block. A
box with no keys kept and none published yet is read from its console.

### Its Firewall Rules

Link makes two firewall rules per project for machines tagged
`lnk-box`, shared by its boxes: `lnk-box-ssh` lets SSH in, and
`lnk-box-deny` refuses everything else, ahead of the default network's
own rules, which let in every port from inside the network, RDP and
ping. Both are declared once, in the cloud contract's
`ownership/firewall.toml`, which a project's setup also reads to make
them for journaled launches.

### Firewall Rule Lifetime

Link makes the rules on a project's first launch and never deletes
them, not even with the project's last box: a launch that found them
could otherwise start its box after another computer's delete removed
them, with nothing refusing the network's other ports. With no box
carrying the tag, the rules match nothing. An owner who wants them gone
deletes them with `gcloud compute firewall-rules delete lnk-box-ssh
lnk-box-deny`, and the next box made there outside a job makes them again.

### A Changed Firewall Rule

A launch checks each rule before it makes a box. One that is disabled, on
another network, or lets in more is refused by name, since the box behind
it would be open. `lnk-box-ssh` may let SSH in from fewer addresses.

#### To open a port

Give the port a rule of its own for the tag `lnk-box`, with a priority
below 65000, and leave Link's two as they are: every box in the project
is then open on it. If you opened it in Link's own rule, make yours before
deleting that one, so what it serves stays up.

### A box that ends itself

It gets its own job identity, granted only on its VM, and its cloud
deadline in its first boot; the identities are reclaimed once their VM
is gone.

### Journaled Launches

A launch with `LNK_RESOURCE_JOURNAL` instead requires the existing `lnkBoxEnd` role to grant only `compute.instances.delete`.
It preserves that role and other jobs, records the project number and a fresh
nonce before making its service account, and records its immutable account ID
before the exact VM-deletion grant. Lost replies leave durable cleanup evidence.
Default-network launches also require the two existing Link firewall rules
and preserve them during cleanup. The adapter explicitly advertises this
job-identity capability.

### Its Tunnel

Whoever has `roles/iap.tunnelResourceAccessor` in the project can open
an IAP tunnel to a box. They still meet the box's SSH, which takes only
Link's certificates. gcloud's own error output is held, never passed on.
A tunnel that fails says one line instead: that Google Cloud no longer
has the instance when it's gone, else gcloud's last line.

### What it attaches

Resources a box uses that it doesn't own are looked up and attached
only, never created or deleted.

## Images

An image is `lnk-<name>` in the account's project, labelled
`lnk-image=<name>` and `lnk-owner=<owner>`, and `lnk-hash=<hash>` when
it's saved with a hash.

### Where an image lives

An image is the whole project's, so a box from it can be in any zone.
Only the project's own images are ever used or deleted.

## Buckets

Bucket labels are Link's labels, and a key reaching only one bucket is
a service account of its own (`lnk-<...>`) given
`roles/storage.objectAdmin` on that bucket and nothing else.

### When IAM Doesn't Know an Account

IAM (Identity and Access Management), Google Cloud's service for
accounts and permissions, can take a moment to know a service account
it has just made. Until then its key calls answer "Unknown service
account" or "denied on resource (or it may not exist)". The adapter
tries the key calls again for about a minute until IAM knows the
account.

### When a Key Is Revoked Already

IAM also refuses to delete an account deleted already, with the same
"denied on resource (or it may not exist)". Revoking a key checks the
project's service accounts when IAM says so. An account the project no
longer has is revoked already, and an account still listed is a real
refusal, said as IAM said it.

## Prices

What Google charges in a region, from its Cloud Billing Catalog API
(`services/<Compute Engine>/skus`, reached with the account's own
`gcloud` sign-in, as the API has no `gcloud` command): each machine
type's on-demand price an hour, from its family's core and memory
rates, a GB-month of a balanced and an SSD persistent disk, and an
external address an hour.

### How often

The catalogue reader uses the configured per-page byte limit in
`price_catalog.toml`, because a full catalogue page can exceed the
generic HTTP client's cap. It follows page tokens within a fixed page
budget. An incomplete catalogue, a repeated token or an oversized page
is refused and never cached as a complete quote.
Completed catalogues are kept in the cloud contract's shared price cache.
A machine type whose family's rates aren't there, or with GPUs, gives none, never
a guess.

### When the Catalogue Fails

A catalogue that can't be read leaves every size without a price. The
sizes still answer, and the adapter says beside them what failed, such
as a sign-in with no access token or a project without the billing
catalogue. `lnk` shows that warning with the sizes, so a missing price
always comes with its reason.
