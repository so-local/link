# Platforms

> Platforms for Your Boxes and Buckets

**Connect your [AWS](../../../../../../interop/cloud/aws/docs/services/cloud/aws.md) or [Google Cloud](../../../../../../interop/cloud/gcp/docs/services/cloud/gcp.md) account once for all your boxes and storage there.** Connecting makes
nothing in the account. Your [boxes](../../../../../compute/box/docs/services/boxes/README.md) and
[buckets](../../../../../storage/storage/docs/services/storage/README.md) there use that one sign-in, and your cloud bills you for them.

- [Amazon Web Services](../../../../../../interop/cloud/aws/docs/services/cloud/aws.md)
- [Google Cloud](../../../../../../interop/cloud/gcp/docs/services/cloud/gcp.md)

<!-- quickstart -->

## Connect a Cloud Account

Connect your Amazon Web Services or Google Cloud account. `connect` reuses
your `aws` or `gcloud` login, or asks you for one. If the cloud's CLI is
missing, `connect` offers to install it in Link's settings folder, with no
administrator rights.

```sh
lnk cloud connect aws
lnk cloud connect gcp
```

### Choose the AWS Sign-In

AWS uses a profile from the AWS CLI's settings (`--profile` or
`AWS_PROFILE`, else asked in a terminal, else `default` or your only
profile). Without a login, give `--key-id` an access key from the AWS
console and `connect` asks for the secret. `--region` sets where new things
go. Left out, the profile's region is used, and a profile with none gets
`us-east-1` unless you pick another in a terminal.

```sh
lnk cloud connect aws --profile work --region eu-west-2
lnk cloud connect aws --name aws-work --key-id AKIAEXAMPLE
```

### Choose the Google Cloud Sign-In

Google Cloud uses your gcloud login, then signs you in once more for
buckets, kept apart from your own default credentials. Both need a
terminal. Without one, use a service account key from the console (Service
Accounts, then Keys). `--project` and `--zone` set where new things go. In
a terminal `connect` asks which project, else takes gcloud's. If Google
Cloud refuses the project, `connect` again with another `--project`.

```sh
lnk cloud connect gcp --project my-project --zone europe-west1-b
lnk cloud connect gcp --name gcp-ci --credential-file key.json
```

### Connect This Machine's Own Account

On a Compute Engine machine, `--machine` connects the service account
attached to it, and Local Link keeps no secret. A machine with none is
refused. [Google Cloud's page](../../../../../../interop/cloud/gcp/docs/services/cloud/gcp.md#this-machines-service-account) says more.

```sh
lnk cloud connect gcp --machine
```

### Work Without the Cloud's CLI

If you decline the CLI install, an AWS account or a Google Cloud service
account key still works for buckets, not boxes. A Google Cloud login can't
connect without gcloud. With no terminal, a Google Cloud `connect` installs
gcloud and says so, and [`lnk box create`](../../../../../compute/box/docs/services/boxes/README.md#create-a-box) installs gcloud when a box needs
it, as [Google Cloud's page](../../../../../../interop/cloud/gcp/docs/services/cloud/gcp.md#its-cli) says.

### Accounts From a Sign-In

An installed module can offer a cloud account from a sign-in it already
holds. `lnk cloud list` and every command using that account find it, with
no `connect`. Sign out through that module to remove the connection.

### Connect Other Clouds

`connect` takes any kind whose adapter, `lnk-<kind>`, Link finds, with the
adapter's own settings given as `--setting`. An adapter may say an account
is one machine rather than a cloud that makes machines: you name that with
`--on`, it bills no one and has no zones. A cloud's name, its kind or its
kind without `-cloud`, always means that cloud's own account.

### Account Names Given as a Kind

A kind with no adapter, most often an account's name typed where the kind
goes, is refused with the command that connects an account by that name,
`lnk cloud connect aws --name <name>`. Any other text that names no kind is
refused as a typo.

## List Your Cloud Accounts

List the connected accounts and the identity each signs in as. `--name`
at connect time lets you keep two accounts of one cloud.

```sh
lnk cloud list
```

### Show a Cloud Account

See one account's kind, place and identity. Secrets are never shown.

```sh
lnk cloud show aws
```

## Disconnect a Cloud Account

Disconnecting forgets the account and its key and deletes nothing in the
cloud, so boxes, disks, images and buckets there keep billing. Delete them
first with [`lnk box delete`](../../../../../compute/box/docs/services/boxes/lifecycle/delete.md#what-deletion-does), [`lnk box image delete`](../../../../../compute/box/docs/services/boxes/image/README.md#delete-an-image) and [`lnk storage delete`](../../../../../storage/storage/docs/services/storage/README.md#delete-a-clouds-buckets)
to stop the charges. An
access key keeps working until you delete it in the cloud's console.

```sh
lnk cloud disconnect aws
```

### Reconnect a Disconnected Account

Boxes and buckets wait until you connect the account again under the same
name. The disconnect prints that command, such as
`lnk cloud connect aws --name aws-work`, because a bare `lnk cloud connect
aws` connects an account called `aws`.
[`lnk storage disconnect`](../../../../../storage/storage/docs/services/storage/README.md#disconnect-a-cloud) forgets the buckets.

```sh
lnk cloud connect aws --name aws-work
```

## Build on Cloud Accounts

Other programs can rely on the commands [`lnk cloud` offers](more/protocol.md),
whichever adapter answers them.

### Contribute Here

An adapter for another cloud lets Local Link run boxes and keep buckets
there. [Cloud Adapters](../../../contract/docs/services/cloud/more/adapters.md)
defines every command and the ownership rules for resources. A controller
that calls an adapter keeps its launch intent and passes account context as
[Cloud Controller Contracts](../../../contract/docs/services/cloud/more/controller-contracts.md) says.

## Fix a Cloud Account

[Troubleshooting](troubleshooting.md) says what each error from a cloud
account means and how to fix it.

<!-- docs-tree:start -->

## Docs

- [Interface](more/protocol.md): What other programs can rely on from `lnk cloud`, and where the commands a cloud adapter, `lnk-<kind>`, answers are
- [Troubleshooting](troubleshooting.md): What to do when `lnk cloud` refuses to connect an account or can't find one

<!-- docs-tree:end -->
