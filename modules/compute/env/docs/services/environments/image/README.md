# Environment Images

**An environment image is a box's disk with the environment's setup stages
already run, saved in your cloud account.** A box made from it skips those
stages, so it's ready sooner, and every box made from it starts the same.

## Create an Image

`lnk env image create` builds the image in a connected cloud account. It
asks before it makes anything, since the cloud bills the box that builds
the image while it runs and the image for its storage. `--yes` answers
yes, and with no terminal and no `--yes` it makes nothing and says to add
`--yes`. `--timeout` ends a build that runs too long, as failed.

```sh
lnk env image create --spec env.toml --timeout 1h --yes aws
lnk env image create --spec env.toml --timeout 1h --yes gcp
```

### How an Image Is Built

Local Link makes a box for the build, the least machine that works on
the file's OS, and runs each stage saved in the image there, in order,
each in its own sandbox or as root where the file says so. It then saves
the box's disk as the image, with the file's hash, and deletes the box,
even one whose own setup failed.

### Boxes of Stopped Builds

Ctrl-C while an image is built deletes the box it's built on before the
command ends, and says so. A box its cloud is still making is waited for,
so it's never left unknown, and nothing goes on to use the image. A
closed terminal or a plain `kill` does the same.

#### Build Stopped While Saving

A cloud goes on saving an image it was asked for, so a build stopped
then names [`lnk box image list`](../../../../../box/docs/services/boxes/image/README.md#list-images), which shows it. The next build waits
for one still being saved, and deletes one that failed before it builds
the image again. One that's ready is said, and nothing is built or
billed.

#### What Can Leave a Box

A second Ctrl-C quits at once and names the [`lnk box delete`](../../../../../box/docs/services/boxes/lifecycle/delete.md#what-deletion-does) that deletes
the box, and a build ended by `kill -9`, or a computer that lost power,
says nothing. Until then [`lnk box list`](../../../../../box/docs/services/boxes/README.md#list-your-boxes) shows it. The next build of that
environment on your computer deletes it first, even when its file has
changed since. Otherwise it ends itself at its deadline, the build's
`--timeout` and a quarter hour, or four hours without one.

#### Which Boxes Are Deleted

The box is tagged `lnk-image-build` with its environment and image, and
only one your computer made with that environment's tag, whose build no
longer runs, is deleted. A box of the same name that you or another
computer made stays, and the build makes its own under the next name.

### What Goes in an Image

Only the stages saved in the image run while it's built, the ones with
no `when = "start"`. A stage run at every start, the environment's
services, and its secrets stay out of the image, so no secret value is
ever saved in one. The build box is never signed in to your Link
account, so the image holds no login of yours.

## Where an Image Lands

The image is saved in the cloud account you built it in, as one of your
box images, which [`lnk box image list`](../../../../../box/docs/services/boxes/image/README.md#list-images) shows. On AWS it's an AMI (Amazon
Machine Image) and its snapshot, in the region the build box ran in. On
Google Cloud it's an image in the project, usable in every zone.

### Image Names and Tags

An image is named `<name>-<first 8 of the hash>`, after the environment's
`name`, and tagged `lnk-hash=<hash>` with the whole hash. Local Link finds
an environment's image by that tag, never by its name, so two environments
never share an image by accident.

## Image Hashes

The image's hash is made from what builds the image alone: the file's
name and `workdir`, the OS (the file's, or the box's when it names
none) and the box's processor, the variables, and each stage saved in
the image, its command, its user, its sandbox specification and its
`inputs`. `lnk env check` prints it. A changed lockfile makes a new
image, while a comment, a service or a stage run at every start doesn't,
and a box made from the image is given the file as it is now.

### Built Once

`lnk env create` and [`lnk box create --env`](../../../../../box/docs/services/boxes/README.md#create-a-box) look for a ready image with
the file's hash, and build one only when there's none. Several starts of
one image begun at once on one computer build it once: each waits for
the build under way, then starts from its image. An environment with no
stages saved in an image needs no image at all, and its box starts from
the cloud's own OS image.

## Build on an Existing Box

An image is always a box's, never your computer's. On a box, `lnk env
image create here` runs the stages saved in the image there, root's
included, for the box's OS and processor. It then prints the
[`lnk box image create`](../../../../../box/docs/services/boxes/image/README.md#create-an-image) that saves the image, which you run on the
computer that made the box, since that computer holds the cloud account.
On your computer it's refused before anything runs, as
[Security](../security.md#a-box-or-your-computer) explains.

```sh
lnk env image create here --spec env.toml
```

## Delete an Image

An environment image is one of your box images, so [`lnk box image delete`](../../../../../box/docs/services/boxes/image/README.md#delete-an-image)
deletes it, with its copy of the disk, after asking. Boxes already made
from it keep their disks. The next `lnk env create` with the same hash
builds the image again.

```sh
lnk box image delete app-3f2a9c01 aws
lnk box image delete app-3f2a9c01 gcp
```

## Images and Docker Images

An environment image is a whole machine's disk, the kind a cloud starts a
new computer from, and never a Docker image. [Environments and
Docker](../lifecycle.md#environments-and-docker) explains how the two
differ, and how an environment can still run Docker.
