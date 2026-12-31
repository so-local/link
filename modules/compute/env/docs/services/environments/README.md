# Environments

> Environments Make Every Run Feel at Home

**An environment is one file that says what a machine has before work starts.** Every box made from an environment is set up the same way. The file,
`env.toml`, names the OS, the values every run is given, the stages that
set the machine up, and the services it runs. Each stage, such as
cloning a repository, runs in its own sandbox.

<!-- quickstart -->
<!-- quickstart:steps -->

## Check an Environment File

Add the environment module. An environment file lives in the
repository it sets up, so run the rest from a folder of your own, such as
a new `link-env-example` folder.

```sh
lnk mod add env
```

Save this file there as `env.toml`. It is the smallest environment there
is, with a name, a version and nothing to set up yet.

<!-- quickstart-file: env.toml -->
```toml
schema = 1
name = "app"
version = 1
```

Check the file. The check reads it as every other command does, runs
nothing, and prints what it sets up and the hash its image is found by.
[Environment Files](../../../contract/docs/services/environments/files.md)
shows how the values, stages and services fit together.

```sh
lnk env check --spec env.toml
```

<!-- quickstart:end -->

## Write the Environment File

Save the file as `env.toml` in the repository it sets up. Stages run in
order, each in its sandbox. Stages without `when = "start"` are saved in the
image, and the rest run at every start. `workdir` is where services and start
stages begin. Leave out `os` for any OS. Variables are written in the file,
so they're never secret. This example shows every part, and needs its own
`clone.toml`, `deps.toml` and `redis.toml` beside it, the sandbox files its
stages name. [Write the Stage Sandboxes](../../../../box/docs/services/boxes/README.md#write-the-stage-sandboxes)
shows the first two. Keep only the parts you need.

```toml
# env.toml
schema = 1
name = "app"
version = 1
os = "ubuntu-24.04"
workdir = "app"

[variables]
REDIS_URL = "redis://localhost:6379/0"

[[stage]]
name = "system"
run = "apt-get install -y python3-pip redis-server"
user = "root"

[[stage]]
name = "clone"
run = "git clone https://github.com/me/app app"
sandbox = "clone.toml"

[[stage]]
name = "deps"
run = "python3 -m pip install --no-cache-dir --target app/.deps -r app/requirements.txt"
sandbox = "deps.toml"
inputs = ["requirements.txt"]
timeout = "10m"

[[stage]]
name = "pull"
run = "git -C app pull --ff-only"
sandbox = "clone.toml"
when = "start"

[[service]]
name = "redis"
run = "redis-server --dir /var/lib/redis --port 6379"
sandbox = "redis.toml"
ready = { port = 6379 }
reset = "sh app/scripts/reset-db.sh"
```

### Follow the File Rules

Paths in `sandbox` and `inputs` are relative to the file's folder, with no
`..` or links. Names are lowercase letters, digits and dashes; variable names
are capitals, digits and `_`, not ones Link sets (`LNK_...`, `PATH`, `HOME`).
`inputs` count in the image's hash. An unknown key, a missing file or a bad
value is refused with its line, and an older file shape names what replaces
each key. Write a sandbox's own paths from `~/`. Every key is in the
[specification](../../config/specs/env.md).

### Choose Who Runs a Stage

A stage names a sandbox, or `user = "alice"` to run as a [user of the
box](../../../../box/docs/services/boxes/user/README.md#add-a-user), or `user = "root"` to run outside any sandbox. A service takes
`sandbox` or, on a box of its own only, `user = "root"`, Docker included.
`ready` is a loopback port or a command, waited on 60 seconds by default; a
specification reaching that port lists it in `[localhost] ports`.

### Run Stages in Parallel

A stage can hold a named `parallel` array of command stages, which start
together, each in its own sandbox, and finish before the next stage. Members
use the same `when` and can't be groups. A group `timeout` bounds every
member, output lines start with `[name]`, and the first failure is returned
after the rest finish.

### Give Secrets to an Environment

Keep a private value as a [secret](../../../../../security/secret/docs/config/secrets/README.md#create-a-secret), named under `[secrets]`, and approve
it for the file with [Environment Approvals](approval/README.md). Image builds
get none, only start stages do. An unapproved secret in an unattended run is
refused with the approval command. A variable named like a secret (`token`,
`key`, `secret`, `password`, `auth`) is refused.

## Create an Image

An image is a box's disk with the setup stages already run, saved in your
cloud account, so boxes start ready. Local Link asks first, because your cloud
bills the box that builds it while it runs and then the image's storage.
[Environment Images](image/README.md) explains `--yes`, `--timeout`, where an
image lands and how it's found by hash.

```sh
lnk cloud connect aws
lnk cloud connect gcp
lnk env image create --spec env.toml aws
lnk env image create --spec env.toml gcp
```

## Create a Box

`lnk env create` makes a cloud box, building the image first when there's
none for the file's hash, then starts the services and waits until each is
ready. Your cloud bills the box and the image, so it asks first (`--yes`
without a terminal). `--box` picks a box specification, otherwise the least
machine that works, and `--name` names the box.

```sh
lnk env create --spec env.toml --cloud aws
lnk env create --spec env.toml --cloud gcp
lnk env create --spec env.toml --cloud aws --box box.toml --name web-1
```

### Start a Box Again

A box keeps its own copy of the file and the files it names, so editing yours
changes no box already made. [`lnk box start`](../../../../box/docs/services/boxes/lifecycle/README.md#start-a-box) runs the start stages and
services again from that copy. If one service fails, those just started stop
again. [`lnk box create --env`](../../../../box/docs/services/boxes/README.md#create-a-box) makes a box from
a file too, with the box's own options.

### Reset a Service

Put a service back as the image had it, using its `reset` command, for a
fresh run without a new box. It uses the file recorded when this computer made
the box; otherwise pass `--spec`.

```sh
lnk env reset redis --on web-1
```

## Set a Machine Up Without an Image

`lnk env setup` runs the image's stages on a box you have or on this computer,
and saves no image. On your computer a `root` stage is refused before anything
runs, so use sandboxed stages there. A file naming an OS is refused on a box
of another OS.

```sh
lnk env setup --spec env.toml --on web-1
lnk env setup here --spec env.toml
```

### What Setup Asks

Setup reads the files once, shows what each sandbox opens, then asks. It asks
again when that changes, for a file in another folder, and for a box remade
under the same name. A `root` stage on a box you already have is asked about
every time, with its command, since the box may hold other agents. Without a
terminal, pass `--yes`.

## Remove What You Made

No command deletes an environment, since it's your file. To stop paying,
delete the boxes and images made from it. `lnk env approval remove` takes
back a yes.

```sh
lnk box delete web-1
lnk box image list aws
lnk box image delete app-3f2a9c01 aws
```

## Find Limits and Fix Failures

[Environment Life Cycle](lifecycle.md) says where records live and how
environments differ from Docker. [Security](security.md) covers stage
isolation and secrets, [Troubleshooting](troubleshooting.md) fixes file,
build and service failures, and [Decisions](decisions.md) explains the
choices.

### Call an Environment From Another Program

The [Interface](more/protocol.md) lists the commands other programs run. The
[Environment Contract](../../../contract/docs/services/environments/more/contract.md)
defines the file and shared types.

<!-- docs-tree:start -->

## Docs

### Pages

- [Environment Life Cycle](lifecycle.md): An environment goes from a file you write to a machine set up as the file says
- [Environment Approvals](approval/README.md): Manage the permission an environment file needs to receive secrets you hold
- [Environment Images](image/README.md): An environment image is a box's disk with the environment's setup stages already run, saved in your cloud account

### More

- [Interface](more/protocol.md): The environment module exposes process commands for running setup and services on another machine
- [Decisions](decisions.md): Why environments work the way they do
- [Security](security.md): An environment file determines setup, services and the values they receive
- [Troubleshooting](troubleshooting.md): An environment failure names the file line, stage or service involved

<!-- docs-tree:end -->
