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

#### Agents Whose Move Was Cut Off

An agent whose move to or from the box was [cut
off](../../../../../../agents/agent/docs/agents/move/troubleshooting.md#recover-from-a-move-cut-off)
may be on that box alone, so the box is kept. The refusal names `lnk agent
start --agent <name>`, which finishes the move or takes it back, or names
the agent by its ID where another here has its name since. Then delete the
box again. A move taken back can leave a stopped copy on the box: the box
is kept until the agent is whole where it is now, and while that copy runs.

#### While an Agent Is Moving

A box isn't deleted while an agent, or its team, is moving to or from it,
or being made on it. Nothing starts moving or being made there once `lnk
box delete` has begun, even while it waits for your answer. Try again once
the other is over. This holds between commands on one computer: two of
your computers don't see each other's, so don't delete a box from one
while another moves an agent there.

#### When a Deletion Is Cut Off

Cut off once its cloud was asked, `lnk box delete` may still take the box,
so nothing moves to or from it, and no agent is made on it. `lnk box
delete` finishes it. `lnk box start` keeps the box, if it's still there. An
agent that's whole on this computer still starts, though a move left a
stopped copy of it on the box. It doesn't start while that copy runs there,
and isn't deleted until that copy is gone.

#### When Nothing Brings an Agent Home

The box or the account an agent was moving from may never answer again.
The refusal ends with the command that deletes the box [by its
ID](#delete-by-cloud-id) all the same, for a box here too. What lives
only on the box is then lost for good.

### When What Lives There Can't Be Read

When a module can't say what lives on the box, `lnk box delete` keeps the
box and names the module and why. Fix that and run it again, or delete the
box [by its ID](#delete-by-cloud-id), whatever lives there.

### Boxes Deleted in Your Cloud

A box deleted in its cloud's console, outside Local Link, has nothing
left there to delete. `lnk box delete` asks its cloud, and a box its
cloud no longer has is forgotten here, after asking. Whatever lived only
on it is lost with it, so the refusal above doesn't apply: each module
says instead what was there and how it comes back, and takes back what it
gave the box, as for any deleted box.

#### Box That Came Back

A box listed as gone that its cloud has again is a box to delete, disk
and all. `lnk box delete` asks about that, and `--yes` doesn't answer it
the first time, in case you gave it to forget the box: the refusal names
the command that deletes it.

#### Spot Requests That Start a Box Again

An AWS spot request can outlive its box and start another machine in its
place, which you'd pay for. Forgetting a box cancels the request it was
made with, and names and ends any machine that request has started since.
If the cloud can't be asked, the box's record is kept, so you can try
again.

#### Agents That Were on the Box

An agent that was on the box is named with `lnk agent restore --agent
<name>`, which brings it back from its bucket when `lnk agent backup`
saved it there. A bucket that holds only the agent's files, pushed with
[`lnk storage push`](../../../../../../storage/storage/docs/services/storage/README.md#back-up-a-folder), gives back its files and not the agent. Local Link
can't tell from here which the bucket holds, so the warning says both.

### Boxes in Another Cloud Account

Each box is kept with the account of its cloud that it's in, an AWS
account's number or a Google Cloud project. If you connect a different
one under the same name, that account never had the box and can't say it
is gone. `lnk box delete` then names the account to connect again, with
[`lnk cloud connect <cloud> --name <account>`](../../../../../../cloud/cloud/docs/services/cloud/README.md#connect-a-cloud-account).

#### Accounts You Can't Connect Again

In a terminal, `lnk box delete` offers to forget only this computer's
record of the box. It names the cloud's account and says the machine may
still run and be billed there, since nothing is deleted in the cloud. A
key Local Link gave the box stays on it too, and is forgotten here. The
answer is no unless you say yes, and `--yes` doesn't answer it.

#### Closed Accounts

An account that's closed, or whose sign-in was taken back, may stay
connected here but never answers. Forget it with `lnk cloud disconnect
<account>`, then run `lnk box delete` again to forget the box's record.

### Boxes This Computer Has No Record Of

An uninstall that keeps your secrets and not `clouds` deletes the list of
your boxes, though a box may still hold a copy of a secret. Once its
account is connected again, `lnk box list` finds a box that still runs.
For one that's gone, run `lnk box delete` with its name in a terminal and
say so. Local Link then forgets what it gave the box, and deletes nothing
in your cloud. `--yes` doesn't answer it.

#### Several Boxes of One Name

Two boxes can have had one name, one after the other. [`lnk secret delete`](../../../../../../security/secret/docs/config/secrets/README.md#an-agent-that-leaves)
and [`lnk uninstall`](../../../../../../../docs/more/modules/guide.md#uninstall) then name the box as `<name>@<installation ID>`, which
`lnk box delete` takes for that box alone, never the one that has the
name now. An `@` with no ID after it, or one that isn't an ID, is refused
before anything is looked up. By a name alone, what Local Link gave each of them stays noted,
and is said with the command for each.

### Boxes Still Being Made

While a `lnk box create` still waits for its cloud to make the box, `lnk
box delete` waits too, and says so, then deletes the machine the cloud
made. It waits even when what ran the create, such as [`lnk env create`](../../../../../env/docs/services/environments/README.md#create-a-box),
was stopped, so the box's record is never forgotten while its machine
is on the way.

### Boxes Whose Creation Was Cut Off

`lnk box create` keeps a box's name before its cloud says which machine
it made. When it stops in between, `lnk box delete` asks the cloud for a
machine with the box's own ID, and deletes the one it finds. The name is
forgotten only once the cloud answers that it has no such machine.

#### When the Cloud's Answer Is Lost

A cloud can take a moment to list a new machine. When its answer to `lnk
box create` is lost, Link asks it for up to a minute whether the machine
was made. One that's found is kept under the box's name, for `lnk box
delete`. A cloud that can't be asked leaves the name too. For the same
minute, Link doesn't take a cloud's word that a box just made is gone.

### Deleting a Box Here

A box here has no machine to delete. `lnk box delete` stops its
environment's services and removes its record, then asks again before
it removes the box's home folder, since that folder is your data. `--yes`
answers both.

#### What a Box Here Holds

A box here, a VM box too, is refused while [something lives only on
it](#boxes-agents-live-on), with `--yes` or without. After it goes, each
module takes back what it gave the box, as for a box in a cloud.

## Delete by Cloud ID

A machine Local Link no longer has a record of can still be deleted by
its cloud ID, with the account and the region or zone it's in. It's
deleted whatever lives there: Link names what is lost with a box it keeps a
record of, then asks.

```sh
lnk box delete --id i-0abc123 --cloud aws --zone eu-west-2 --yes
```

### Boxes Here by ID

A box here, or a VM box, is deleted by its ID with `--cloud here --zone
here`, as the refusal to delete it by name gives it.

### Checks Before a Delete by ID

Link asks for the machine in the zone you name. One Link didn't make is
refused, and so is a zone other than the one a box is kept with. When
there's no such machine there, `lnk box delete` says there is none and
succeeds, so it can be run again safely. Read what it says: a machine in
another zone still runs.

### Spot Requests of a Forgotten Machine

Once AWS forgets a machine, its [spot request](#spot-requests-that-start-a-box-again)
is found only by the box's record here. Without that record, and once the
request has started another machine, nothing says which box it was made
for. AWS doesn't copy a request's tags to the machines it starts, so a
list by tag doesn't show them either.

#### Requests Named and Left

`lnk box delete --id` then names Link's spot requests still open in that
region, with the machine each has now, and ends none of them, since one
may be another box's. It also says how to list them with AWS's own
command. When none is open, nothing is left to start a machine.

### Boxes Link Keeps a Record Of

A box Local Link keeps a record of under that ID is taken back as one
deleted by its name is: each module that gave it something takes it
back, an agent that lived there leaves [`lnk agent list`](../../../../../../agents/agent/docs/agents/start/show.md#list-your-agents), and what a
module can't take back is said.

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
