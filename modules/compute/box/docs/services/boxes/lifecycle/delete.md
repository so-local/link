# Delete a Box

`lnk box delete` ends a box for good, deleting its machine and its disk
after asking. This page says what goes with the box, what stays, and how
to confirm the box is gone.

## What Deletion Does

`lnk box delete` deletes the machine and its disk, after asking, since
everything on the box is lost. On AWS the instance is terminated, its
volume deleted with it, and on Google Cloud it's deleted with
`--delete-disks boot`, its boot disk with it.

```sh
lnk box delete aws-1
```

### What Is Taken Back

After the box goes, Local Link removes what it made for
boxes in that place, such as AWS's security group or a key, once no box of
yours there uses it. Google Cloud's two firewall rules for boxes stay, as
[Its Firewall Rules](../../../../../../../interop/cloud/gcp/docs/services/cloud/gcp.md#its-firewall-rules) says. Each module that gave the box something, such as a
key to its storage, takes it back, and what one can't is said. The box's
pinned host keys are forgotten, since its address can come back as
another machine's.

### Boxes Agents Live On

`lnk box delete` refuses a box that holds what lives only there, such
as an agent you moved to it, so the agent never goes with the box. The
refusal names each agent and the move that brings it home first, `lnk
agent move here --agent <name>`. An agent the box no longer lists,
such as one deleted on the box itself, doesn't count. Once nothing lives
only on the box, `lnk box delete` deletes it.

### Boxes Deleted in Your Cloud

A box deleted in its cloud's console, outside Local Link, has nothing
left there to delete. `lnk box delete` asks its cloud, and a box its
cloud no longer has is only forgotten here, after asking, with no
deletion sent to the cloud. Whatever lived only on it is lost with it,
so the refusal above doesn't apply: each module says instead what was
there and how it comes back, and takes back what it gave the box, as
for any deleted box.

#### Agents That Were on the Box

An agent that was on the box is named with `lnk agent restore --agent
<name>`, which brings it back from its bucket when `lnk agent backup`
saved it there. A bucket that holds only the agent's files, pushed with
[`lnk storage push`](../../../../../../storage/storage/docs/services/storage/guide.md#back-up), gives back its files and not the agent. Local Link
can't tell from here which the bucket holds, so the warning says both.

### Deleting a Box Here

A box here has no machine to delete. `lnk box delete` stops its
environment's services and removes its record, then asks again before
it removes the box's home folder, since that folder is your data.

## Delete by Cloud ID

A machine Local Link no longer has a record of can still be deleted by
its cloud ID, with the account and the region or zone it's in. A machine
already gone counts as deleted, so the command can be run again safely.
A box Local Link keeps a record of under that ID is taken back as one
deleted by its name is: each module that gave it something takes it
back, an agent that lived there leaves [`lnk agent list`](../../../../../../agents/agent/docs/agents/start/show.md#list-your-agents), and what a
module can't take back is said.

```sh
lnk box delete --id i-0abc123 --cloud aws --zone eu-west-2 --yes
```

## What Stays

Deleting a box never deletes what lives apart from it. Your saved images
stay until `lnk box image delete`, resources the specification attached
stay as they were, and snapshots or anything else you made in the
account yourself stay too.

## Confirm the Box Is Gone

`lnk box delete` waits for the cloud to accept the deletion, and says
the box is gone with its disk. `lnk box list --refresh` then asks each
cloud again, and a deleted box is no longer listed. Your cloud's own
console shows the same. An AWS instance stays visible there as
terminated for about an hour, with no disk and no charge, and a Google
Cloud instance disappears once it's deleted.
