# Boxes

> Boxes Are Computers in Your Own Cloud

**Create and manage computers in your own cloud account, with Local Link
installed.** A [Box Specification](../../config/specs/box.md) says what machine you
want, as a file or as flags.

<!-- quickstart -->

## Create a Box

Connect your cloud account, then create an Ubuntu machine there. You need a
Mac or Linux with OpenSSH; [`lnk up`](../../../../../../docs/more/modules/install.md#pick-your-modules) adds the modules. `create`
shows the machine, its disk and the price when the cloud gives one, then
asks before anything bills. A new box is Ubuntu 24.04 on x86_64 with a
20 GB disk and only SSH open.

```sh
lnk cloud connect aws
lnk cloud connect gcp
lnk box create aws
lnk box create gcp
```

### Know What a Box Costs

Your cloud bills you, and Local Link adds no charge. A running box bills
for its machine and disk, a stopped one for its disk, and a saved image for
storage until you delete it. To stop paying, [delete the box](#delete-a-box)
and [its images](image/README.md#delete-an-image).
[Box Costs](lifecycle/README.md#box-costs) has more.

### Choose the Cloud, Zone and Size

Pick a zone, a machine size by name, or the CPUs and memory you need.
[`lnk agent move aws`](../../../../../agents/agent/docs/agents/move/README.md#move-your-agent-to-the-cloud) also creates a box, and bills for it, when you have
none in `aws`.

```sh
lnk box create gcp --zone europe-west1-b --machine.gcp.size e2-standard-4
lnk box create aws --machine.cpus 4 --machine.memory.min "8 GB" --machine.memory.max "16 GB"
```

### Preview Machines First

List the machines that match before you create anything. Nothing is made or
reserved. [Machine Sizes](size/README.md) has more.

```sh
lnk box size list aws --machine.cpus 4 --machine.memory.min "8 GB"
```

## Open a Shell on a Box

Open a shell on the box you created, as its `ubuntu` user. Name the box when
you have more than one.

```sh
lnk box ssh
```

### Run Commands and Copy Files

Run one command, run `lnk` on the box, or copy files into a folder in its
home. [Reach a Box](ssh.md) covers each command, how the connection is
secured, the cloud tunnel for blocked port 22, and `lnk box forward`, which
sends a box's traffic out through this computer.

```sh
lnk box ssh aws-1 -- uptime
lnk box run aws-1 -- module list
lnk box copy aws-1 deps.toml install.sh setup
```

### Give Other People Logins

Other people can SSH into your box with a Linux user of their own, confined
by a sandbox specification. [Box Users](user/README.md) shows how to add and
remove them.

## List Your Boxes

See every box tagged as yours, with its account, place, size, address and
state, including boxes made from your other computers. `--refresh` asks each
box's state now, `--here` asks no cloud, `--all-regions` searches every AWS
region, and `--tag` finds boxes by tag across owners.

```sh
lnk box list
lnk box list --refresh
lnk box list --all-regions
lnk box list --here
lnk box list aws --tag project=research
```

### Show One Box

`lnk box show` reads the saved record: last seen address, size, place and
state. It asks no cloud, so run `lnk box list --refresh` first for a fresh
view.

```sh
lnk box show aws-1
```

### Boxes Missing From a List

When a cloud can't answer for an account or place, `lnk box list --tag`
shows what it found, names what's missing and exits with 1, so a script
never takes a missing box for a gone one. When your accounts can't be read,
it lists nothing and fails. A region your policy denies is named and left
out, and a box made there before the denial isn't listed. Denied in every
region, the command exits with 1.

### Use Boxes From a New Computer

Sign in to the same Link account and connect the same cloud account, and the
new computer finds your boxes by their tags. Its first connection pins each
box's host keys from the cloud and lets this computer in, as [Reach a
Box](ssh.md#first-connection-from-another-computer) explains.

## Stop and Start a Box

Stop a box when you don't need its compute and start it again later. The
disk is kept, and a stopped box still bills for it. A box usually comes back
at a new address, checked against the same pinned host keys. Replace `aws-1`
with your box's name. [Spot boxes and deadlines](lifecycle/README.md#start-a-box) behave differently.

```sh
lnk box stop aws-1
lnk box start aws-1
```

## Delete a Box

`lnk box delete` asks, then deletes the machine and its disk, so everything
on it is lost. Images, attached resources and snapshots you made stay, as do
Google Cloud's two firewall rules for boxes. A box holding something only it
has, such as an agent you moved there, is refused with the move that brings
it home. Confirm with `lnk box list --refresh`. [Delete a
Box](lifecycle/delete.md) covers cloud IDs, cut-off creations and more.

```sh
lnk box delete aws-1
```

## Describe a Box in a File

A file makes the same box on any cloud you've connected. Save this as
`web.toml` anywhere and pass it to `--spec`. Its `name` names boxes `web-1`,
`web-2` and so on. The box gets the smallest machine that fits: `min` is
what it needs, `max` the most you'll pay for. A flag wins over the file.
Every field is in the [box specification](../../config/specs/box.md).

```toml
# web.toml
schema = 1
name = "web"

[machine]
cpus = { min = 2, max = 8 }
memory = { min = "4 GB", max = "16 GB" }
disk = { min = "40 GB" }

[machine.aws]
region = "eu-west-2"
```

```sh
lnk box size list aws --spec web.toml
lnk box create aws --spec web.toml
lnk box create gcp --spec web.toml --machine.spot
```

### Print a Box's Specification

`lnk box spec show` prints the specification a box was made from, with the
machine pinned for its cloud, or what your flags make. Save it as a file to
make [exactly that box](../../config/specs/guides/box.md#what-lnk-box-spec-show-prints) again. A specification's `[attach]` can also use an
existing [network, identity, address and disks](../../config/specs/guides/box.md#attachments).

```sh
lnk box spec show web-1
lnk box spec show --machine.cpus 4 --machine.disk.min 40GB
```

### Make a Box From Your Own Build

`--bundle` makes the box from a [bundle](../../../../../tooling/bundle/docs/tooling/bundle/README.md#make-a-dev-box) of your checkout. Give a
kept name such as `devbox` (the newest one) or a folder path such as
`./devbox`. The box keeps that copy, and every module added later, by
`lnk box run`, `lnk agent move` or a command typed on the box, comes from
your bundle, never from public releases.

```sh
lnk box create gcp --name gcp-1 --bundle devbox
lnk box create gcp --name gcp-2 --bundle ~/builds/devbox
```

## Set a Box Up With an Environment

An [environment file](../../../../env/docs/services/environments/README.md) lists the values, setup stages and services a
machine needs. Name it with `--env` and each box is set up the same way,
with its image built once and reused. [Use an Environment on a
Box](lifecycle/README.md#use-an-environment-on-a-box) says what the box keeps.

```sh
lnk box create aws --env env.toml
```

### Set a Box Up in Stages

You can also set a box up with your own commands. Run each stage that fetches
or builds in a sandbox of its own, so cloning reaches only GitHub and
installing only the package registry. A failing stage exits with its own
status; earlier stages have run, so fix the command and continue.
[What's on a Box](lifecycle/on-a-box.md#setting-a-box-up) covers what stages can write.

```sh
lnk box ssh web-1 -- sudo apt-get install --yes python3-pip
lnk box run web-1 -- sandbox check --ready --yes
lnk box copy web-1 clone.toml deps.toml setup
lnk box run web-1 -- sandbox run --spec setup/clone.toml --yes -- git clone https://github.com/me/app app
lnk box run web-1 -- sandbox run --spec setup/deps.toml --yes -- python3 -m pip install --no-cache-dir --target app/.deps --requirement app/requirements.txt
```

### Write the Stage Sandboxes

Keep `clone.toml` beside your setup files. `deps.toml` is the same with no
`write_dot_files`, reaching only `pypi.org` and `files.pythonhosted.org` and
allowing only `python3`. [Sandbox](../../../../../security/sandbox/docs/tooling/sandbox/README.md) explains each section.

```toml
# clone.toml
schema = 1
name = "clone"
version = 1

[files]
write = ["~/app"]
write_dot_files = ["~/app"]

[internet]
hosts = ["github.com"]

[commands]
allow = ["git", "/usr/lib/git-core/"]
```

### Save a Box as an Image

An image is a box's disk kept in your cloud account, billed monthly by size.
Saving needs a running box with no agent and none of the usual secrets,
signs the box's `lnk` out, and stops the box while the disk saves. New boxes
can start from it. [Saved Images](image/README.md) covers listing, deleting
and what [saving refuses](image/images.md#what-saving-refuses).

```sh
lnk box image create web-1 web-ready
lnk box create aws --image web-ready --spec web.toml
```

### Reuse an Image by Hash

Save an image with a hash of what made it, such as the first characters of
`shasum -a 256` over your setup files and lockfile, and a change makes a new
hash. List by hash. When none shows, create a box, set it up, save it with
the hash and delete it. Later boxes start from the newest ready image with
that hash.

```sh
lnk box image list aws --hash 3f2a9c
lnk box create aws --name build-1 --yes
lnk box image create build-1 app-3f2a9c --hash 3f2a9c --yes
lnk box delete build-1 --yes
lnk box create aws --name web-1 --image-hash 3f2a9c --yes
```

## Make a Box on This Computer

`lnk box create here` needs no cloud account and costs nothing. The box is a
folder, `~/Link/Boxes/<name>/home`, that its commands start from. It runs in
the sandbox you name, or Link's own, which runs no program, so name the
programs you want, a shell among them. [Security](security.md#boxes-here)
says what each choice lets in.

```sh
lnk box create here --name here-1 --isolation.sandbox box-sandbox.toml
lnk box ssh here-1
```

### Choose How a Box Here Is Isolated

The sandbox specification is read once, when the box is made. See the
[`isolation`](../../config/specs/box.md#isolation) settings.

| Configuration | Flags | What runs the box's commands |
|---|---|---|
| Sandbox, the default | none, or `--isolation.sandbox <spec>` | This machine, inside the box's sandbox |
| Directly | `--isolation.no_sandbox` | This machine, with your own access |

### Commands on a Box Here

`lnk box run`, `ssh` and `copy` act in the box's home, and `start` and `stop`
control its environment's services. `delete` removes the record, and removes
the home folder only once you confirm. `lnk box user` is refused inside a
box here, since a box user needs a machine of its own. An `--env`
environment runs its stages in the sandbox too, or directly with
`--isolation.no_sandbox`.

## Find Files and Fix Failures

Local Link keeps your cloud accounts and box records under `~/.lnk/safe/`,
and [Files](lifecycle/files.md) lists each one. [Box Life Cycle](lifecycle/README.md)
follows a box from creation to deletion. [Security](security.md) says who can
reach your boxes, [Troubleshooting](troubleshooting.md) fixes boxes that won't
create, start or save, and [Decisions](decisions.md) explains the choices.

### Implement an Adapter

A new cloud gets boxes through an adapter that implements the box
[interface](more/protocol.md) and the
[Box Contract](../../../contract/docs/services/boxes/more/contract.md), which
[More](more/README.md) describes.

<!-- docs-tree:start -->

## Docs

### Pages

- [Saved Images](image/README.md): Save a configured box as an image, then reuse its disk in new boxes in the same cloud account
- [Machine Sizes](size/README.md): Preview the machines that match a box specification before you create a box
- [Box Users](user/README.md): Give people Linux logins on a box, each confined by a sandbox specification
- [Box Life Cycle](lifecycle/README.md): A box lives from `lnk box create` until `lnk box delete`
- [Reach a Box](ssh.md): Reaching a box means opening a shell on the box, or running one command there, over OpenSSH

### More

- [More](more/README.md): An adapter implements the operations behind the box commands
- [Decisions](decisions.md): Why clouds and boxes work the way they do
- [Security](security.md): What's protected: your cloud accounts, whose keys `lnk cloud` keeps, and the machines `lnk box` makes in them, against anyone but you reaching them
- [Troubleshooting](troubleshooting.md): What to do when a box won't make, start, show or save, symptom by symptom

<!-- docs-tree:end -->
