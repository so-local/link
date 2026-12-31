# Amazon Web Services

**Run your boxes and keep your storage in your own AWS account.** The AWS adapter, `lnk-aws`, works with accounts, buckets, boxes and images, through the `aws` CLI. `lnk cloud`, `lnk box` and
`lnk storage` run it by [the cloud contract](../../../../../../modules/cloud/cloud/contract/docs/services/cloud/more/adapters.md);
nobody types it. Connect the AWS account you want Link to use.

```sh
lnk cloud connect aws
```

## Adapter Interface

The AWS adapter implements the requests defined by
[Cloud Adapters](../../../../../../modules/cloud/cloud/contract/docs/services/cloud/more/adapters.md).
It reads each request as a typed command line and dispatches it to
AWS's resource APIs. Use the public cloud, box, and storage
commands for interactive work.

## An account

`lnk-aws connect` connects an AWS account from your aws login (a
profile) or an access key, and checks it with AWS. Its questions go to
stderr, since stdout is the account, as JSON.

### Its flags

[`lnk cloud connect aws`](../../../../../../modules/cloud/cloud/docs/services/cloud/README.md#connect-a-cloud-account) passes its flags on: one type, read from flags
or a specification file alike.

### Its CLI

When boxes need the AWS CLI and it's missing, it installs it for you
with AWS's own installer, from `awscli.amazonaws.com`, into Link's
settings folder (`~/.lnk/safe/aws`), for you only: no administrator rights,
and nothing else on the machine changes.

## Boxes

Each box is an EC2 instance of Ubuntu LTS in the account's default VPC,
named `lnk-<box id>` and tagged with its name, ID and owner, reached
over SSH with Link's certificates, which its first boot trusts.
It's launched with no key pair.

### Another computer's key

Another computer's key is pushed with EC2 Instance Connect for a
minute, for [`lnk box`](../../../../../../modules/compute/box/docs/services/boxes/README.md#boxes) to append over SSH while the box is made to trust
that computer's certificates. `remove-keys` has nothing to do on AWS.
The host key its first boot pinned is kept in a tag, `lnk-host-key`.

### What it shares per region

Link makes a security group per region, shared by its boxes there and
deleted with the last one. An older `lnk box` gives a key too, which
gets a key pair named by its hash (`lnk-box-<hash>`). With the last box
in a region, every `lnk-box-*` key pair there goes too.

### Its security groups

`lnk-box` lets SSH in from anywhere, for a box reached at its port 22;
`lnk-box-tunnel` lets nothing in, for a box reached only through
Systems Manager, whose agent calls out over HTTPS. Each is made the
first time a box needs it and deleted with the last box.
Boxes made at once may each find no group and make it. AWS refuses all
but the first as duplicates, and each of those boxes then uses the group
the first one made. A box whose group goes with another computer's last
box before it's in it gets another.

### A security group of yours

A group you made under either name is used while it lets in no more than
Link's own does, and stays when the last box goes. Link knows its own
by their tag, `lnk-shared=boxes`, so one an older Link made without it is
never deleted.

### A security group you open

Open another port on a group, 80 and 443 to serve a site from a box,
say, and Link leaves it as it is. The next box goes in a clean group
beside it, `lnk-box-2` or `lnk-box-tunnel-2`, which [`lnk box create`](../../../../../../modules/compute/box/docs/services/boxes/README.md#create-a-box) says
and later boxes share. Every group Link made in a region goes with the last
box there, the one you opened too.

### A security group you close

Take the SSH rule off Link's `lnk-box` and it stays off. The next box is
still made in it, and [`lnk box create`](../../../../../../modules/compute/box/docs/services/boxes/README.md#create-a-box) says the `aws ec2` command that
lets in your own address. Link tells a rule you took off from one a
launch cut short never added by a tag, `lnk-ssh=opened`, which it puts on
the group once SSH is let in.

### Its Tunnel

Whoever is allowed `ssm:StartSession` on the instance can open a tunnel
to a box. They still meet the box's SSH, which takes only Link's
certificates. The box's Systems Manager service also takes other
documents, a shell as `ssm-user` among them, which needs no SSH key:
give the users that open tunnels `ssm:StartSession` on
`AWS-StartSSHSession` alone.

### What a box is launched as

A box is launched from its image and disk, with its tags and spot
options, as one of the instance types its region offers. Resources a box
attaches that it doesn't own are attached and kept when the VM is
terminated.

## Images

An image is an AMI named `lnk-<name>`, its snapshot with it, both
tagged `lnk-image=<name>` and `lnk-owner=<owner>`, and
`lnk-hash=<hash>` when it's saved with a hash.

### Where an image lives

AMIs live in one region: a box from one is made there. Only the
account's own AMIs (`--owners self`) are ever used or deleted, never a
public one.

## Buckets

S3 bucket tags are Link's labels, and a key reaching only one bucket
is an IAM user of its own with a policy for that bucket and nothing
else.

### Its user's boundary

The user is named as the bucket, under the path `/lnk/`, and made with
the permissions boundary `lnk-bucket-boundary`. That managed policy
allows a bucket credential's actions on the bucket named `${aws:username}`
alone, so any policy the user is given reaches no more than its bucket.
`lnk-aws` makes it in the account the first time. It refuses to make a
key under one of that name whose document isn't Link's.

### A New Key Works at Once

IAM takes seconds to honor an access key it just made, and S3 refuses
the key until then. `lnk-aws` lists the bucket with the new key, once a
second for up to two minutes, and hands the key over only once S3
accepts it. A restore on another computer pulls with that key right
away.

### Users from before

An older `lnk-aws` named the user `lnk-<bucket>`, with no boundary.
Making the bucket's key again, or revoking it, deletes that user, its
keys and its policy, when `lnk-storage` is the only policy it has.

### A user of yours

Link changes and deletes only a user it made, under `/lnk/`. When a user
of yours has a bucket's name, its keys stay as they are. `lnk-aws` then
refuses to make the bucket a key of its own.

## Reading an Object

`object-read` asks S3 for the bytes up to one past the contract's limit,
so a larger object is refused by name.

## Prices

What AWS charges in a region, from its Price List Query API (`aws
pricing get-products`, the same CLI): each instance type's on-demand
Linux price an hour, a GB-month of gp3 (balanced) and io2 (fast)
storage, a public IPv4 address an hour and a GB out to the internet.

### How often

Prices are read once in a while and kept in the cloud contract's shared
price cache. An answer without a price gives none, never a guess.
