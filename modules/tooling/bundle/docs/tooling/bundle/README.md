# Bundle

> Build Link's Programs Into One Signed Folder

**A bundle builds any set of Local Link's programs from source into one signed folder.** Every installer already reads the folder. Every bundle has one
stage, development, staging or production, and the stage says what the
bundle's `lnk` trusts. Use `lnk bundle` to make Local Link's release, a
staging build, a dev build for your own boxes, a production bundle of your
own, or a bundle of your own programs beside Local Link's. The
[Bundle Specification](../../config/specs/bundle.md) lists the fields, as a file or
as flags.

```sh
lnk bundle list
```

## Before You Begin

Run `lnk bundle` from the root of a checkout of Local Link's public source,
the folder holding `core/cli/install.sh`, with every tracked change
committed or stashed. A file Git doesn't track, such as a log, is never
built, so it doesn't stop a build. You also need Rust installed through
`rustup`, Git, `tar`, `curl` and OpenSSH 8.1 or later, and `zstd` for an
outside program from a Debian package. Building for another machine's
target also needs Zig and `cargo zigbuild`, as the
[dev boxes guide](../../../../../../scripts/docs/more/developing/setup/dev-boxes.md#before-you-begin)
sets up.

### From Another Folder

Run from a folder that isn't a Cargo workspace, such as the folder above
the source, `lnk bundle create` refuses and names the public source's
root when it's directly inside. From elsewhere, `--source` names that
root.

## Prebuilt Bundles

The module comes with the bundles Local Link's own work uses. Each is a specification
file you create by name, and `lnk bundle list` lists them.

### devbox

The `devbox` bundle holds this computer's `lnk`, the modules that make a
box and reach its cloud, and the `secret` and `sandbox` modules every box
installs beside `lnk`. It also holds what an agent moved there runs: `agent`,
its `harness`, `model`, which serves its model calls, and `mcp` with the
`manual` it needs, and the readymade agents `--from` starts from, which
its `archive` module packs. It builds for this computer and for the box, and your own
`dev` signer signs it. The programs for this computer land in the bundle's
`bin` folder, ready to [make a dev box](#make-a-dev-box).

### link

The `link` bundle is Local Link's public release. It holds `lnk`, every
module the release ships, for every target, and the readymade agents
[`lnk agent create --from`](../../../../../agents/agent/docs/agents/start/create.md#name-your-agent) reads. It is a production build
compiled to trust Local Link's signer, `link`, and signed by that signer.
CI builds it one target per runner and [seals the parts](#build-in-ci), and
the release workflow publishes it.

#### What Every Release Keeps

Every release keeps what 0.0.1, the oldest release that lasts, reads when it
upgrades. That means Link's releases on `so-local/link-releases`, tagged
`v<version>` and the latest marked. Each release holds `SHA256SUMS`, its
`SHA256SUMS.sig` in the `link-release` namespace, `VERSION` and
`ADVISORIES.toml`, and each program's archive keeps its name, for every
target 0.0.1 installs on. The bundle's tests hold the release workflow and
the seal to that record.

### prodbox

The `prodbox` bundle makes a production box of your own. It holds `lnk` and
every module and readymade agent Local Link's release ships, for this
computer and Linux boxes, and your own `prod` signer signs it. Its `lnk` trusts that signer alone, so
the box installs only what you signed and never Local Link's own releases.

```sh
lnk bundle create prodbox
lnk box create aws --name prod-1 --bundle prodbox
lnk box create gcp --name prod-1 --bundle prodbox
```

### staging

The `staging` bundle holds `lnk`, every module and the readymade agents,
for Linux on x86_64 and arm64, where boxes run them. The staging signer signs it, so you can try a
commit on boxes before it ships. Copy it to a bucket, and it installs as a
release does.

## Signers

A bundle is signed by a signer you keep by name in Link Safe, and the
bundle's stage says which signers its `lnk` trusts. [Signers](signers/README.md)
shows how to make one, where each is kept, and which signers are Local
Link's own.

## Create a Bundle

`lnk bundle create` builds the programs for each target. It builds each
workspace's programs in one Cargo build, so the crates they share compile
once. Then it packs each program in its own archive, and seals and signs
the archives. Name the workspaces to find programs in, the programs, and
the targets. Leave them out for this checkout, `lnk` and every module, and
this machine.

```sh
lnk bundle create --target x86_64-unknown-linux-musl --signer dev
```

### Choose the Programs

`--program` takes a program's file name, such as `lnk-measure`, and
repeats for more. `--source` adds another workspace to find programs
in. A program two workspaces build is refused, since a bundle holds one
of each.

### List Modules From Other Workspaces

The bundle's `lnk` comes with a list of the modules it can install and
run. `--components` names a module's folder in another workspace,
repeated for more, so its commands work after installation. Add that
workspace with `--source`. Default program selection builds the first
workspace's modules and those named components. An explicit `--program`
list selects the programs instead. A `prod` build lists only released
modules. The shell and folder contribute no other components.

### Choose the Targets

`--target` takes one of Local Link's release targets, each an operating
system on a processor architecture, and repeats for more:
`x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl` for Linux on
x86_64 and arm64, and `x86_64-apple-darwin` and `aarch64-apple-darwin` for
macOS on each. `host` stands for this computer's own. Any other target is
refused, from a specification file or a flag alike, since no installer would find
its archives. Each program is built for each target, so every target you
add makes the build take about as long again.

### Choose Its Stage

`--build` names the bundle's stage, `dev`, `staging` or `prod`. The stage
says which signers the bundled `lnk` trusts and how its version reads. A
staging or dev build is built in a worktree of your commit with its version
set, so your checkout is left as it is. The version carries the commit's
build ID. The build ID is the commit's time in UTC to the minute, which
orders builds, then `g` and the first twelve characters of the commit's
hash, which names the commit. So every machine that builds one commit gives
it one version.

#### Find the Build Worktree

The worktree is kept, one per checkout, at `bundle/source` in the first
source's Cargo target folder, such as `link-public/target/bundle/source`,
and the build's output stays in that target folder too. Each build
moves the worktree to its commit with `git checkout --detach --force`
and removes every file the commit doesn't track, so it still builds
the commit and never your uncommitted changes.

#### What a Build Reuses

A file the two commits share keeps its time, so Cargo reuses what it
built from that file when nothing else changed. Every member's version
still changes with each commit, so a build of a new commit compiles the
workspaces' own crates again, and reuses only the third-party crates. A
second build using the same worktree is refused while the first holds
`bundle/source.lock`.

#### Build the `dev` Stage

The bundled `lnk` trusts the bundle's own signer and Local Link's, at a
version such as `0.0.1-dev.202611090720.g1a2b3c4d5e6f`. A signer of
your own signs it, never Link's nor the staging signer, so no released
or staging `lnk` installs it.

#### Build the `staging` Stage

The bundled `lnk` trusts Local Link's signer and the staging signer, at
a version such as `0.0.1-staging.202611090720.g1a2b3c4d5e6f`. Only the staging
signer signs it. That signer is the one the source's
`scripts/release/staging-signers` names, which the bundled `lnk` is
compiled to trust. A source of your own may
name a signer of yours there, kept under any name, and its staging
builds then install each other's, and Link's, without Link's signers'
secrets.

#### Build the `prod` Stage

The bundled `lnk` trusts exactly the signer it's compiled with, the
bundle's own, and the bundle has the workspace's version, such as
`0.0.1`. Local Link's release is the production build signed by Local
Link's signer. A production bundle of your own, signed by a signer of
yours, makes boxes that install nothing else. The staging signer never
signs a production bundle.

### Sign the Bundle

`--signer` names who signs the bundle: `link`, `staging`, or a signer of
your own by name or by an allowed-signers file. `--signing-secret` names the
signer's secret file, and `--ml-dsa-secret` its ML-DSA-65 secret file, a
named signer's own by default. Each is a runtime flag and never a field of
a specification. The secrets are read only once every program is built,
and both signatures are checked against the signer before the command
ends. A wrong secret fails
here, not on the machines that install the bundle.

#### Signing Secret From a Variable

`--signing-secret-variable` names a variable holding the signer's secret
in its place, for a machine that keeps secrets in variables, such as a
cloud coding session. A variable often holds an OpenSSH secret on one
line, its line breaks lost as spaces or not at all. The command puts the
secret back in OpenSSH's own form, its body wrapped at 70 characters
between its first and last lines, as `ssh-keygen` reads it.

#### Written Only While It Signs

The command writes the secret to a file only you read, in a folder of
its own, only while it signs, and removes both once it has signed,
whether or not signing worked. A signer of your own that isn't kept
here is that secret's: its one line is made from the secret's public
half, and nothing is kept in Link Safe.

```sh
lnk bundle create devbox --signer my-signer --signing-secret-variable MY_SIGNING_SECRET
```

#### Unreadable Secrets

A secret `ssh-keygen` can't read is refused before signing, by what's
wrong with it: empty, a public line, Windows line endings, spaces or a
blank line before it, or line breaks lost in copying. Its contents are never printed. A passphrase-locked
secret signs only where someone can type the passphrase, so a workflow's
secret has none.

#### Unsigned Builds

Dev and production builds require a signer because their programs embed its
trust, including unsigned parts built without Link's signing secret. A staging
part may omit a signer or use `--signer none` for later sealing with
`--from`.

### Add Outside Programs

`--outside` names a TOML file declaring programs Local Link doesn't build,
each with its download for every target and the SHA-256 sum it must
have. `take` names the file to take from an archive.

```toml
# outside.toml
[[program]]
name = "caddy"
version = "2.10.2"

[program.targets.x86_64-unknown-linux-musl]
url = "https://github.com/caddyserver/caddy/releases/download/v2.10.2/caddy_2.10.2_linux_amd64.tar.gz"
sha256 = "5c218bc34c9197369263da7e9317a83acdbd80ef45d94dca5eff76e727c67cdd"
take = "caddy"
```

### Write a Specification

Every field flag is a field of one specification file, so a bundle you make
often is one file and one command, `--spec FILE`. A field flag replaces the
field it names, and a file's relative paths start from the file's folder. `lnk bundle spec show` prints the specification a file, a built-in
bundle or flags make, without building anything.

```toml
# bundle.toml
schema = 1
source = ["."]
program = ["lnk", "lnk-box"]
target = ["aarch64-apple-darwin", "x86_64-unknown-linux-musl"]
build = "dev"
signer = "dev"
```

```sh
lnk bundle create --spec bundle.toml
lnk bundle spec show devbox --target host
```

### Seal Parts Built Elsewhere

A build for several targets can run on several machines, and each machine
makes an unsigned part. One machine that holds the signer's secret seals
the parts with `--from`.

```sh
lnk bundle create --target aarch64-apple-darwin --build prod --signer link --out part-mac
lnk bundle create --from part-mac --from part-linux --signer link --signing-secret link-secret --ml-dsa-secret link-ml-dsa-secret --out dist
```

## Make a Dev Box

A dev box runs your checkout's commit. The `devbox` bundle builds the commit
for this computer and the box. [`lnk box create --bundle devbox`](../../../../../compute/box/docs/services/boxes/README.md#create-a-box)
then makes the box from the newest `devbox` bundle, through the bundle's own
`lnk`, which trusts your `dev` signer. Run the box line for your cloud.

```sh
lnk bundle create devbox
lnk box create aws --name aws-1 --bundle devbox
lnk box create gcp --name gcp-1 --bundle devbox
```

Connect your cloud account first, as [Platforms](../../../../../cloud/cloud/docs/services/cloud/README.md)
describes. To try a later commit, build its bundle again and make a new box
from the bundle the same way.

## Build in CI

The repository's `bundle` workflow builds any bundle from the branch you
start it on. Each target builds unsigned on its own runner, then one job
seals the parts with `--from`. Only that job receives the signer's secret,
through the `bundle-<signer>` GitHub environment. Set the environment's
required reviewers and branch restrictions in GitHub's environment settings.
`gh workflow run bundle.yml --ref my-branch -f bundle=staging -f
signer=staging` starts a build, and `gh run download --name bundle --dir
bundle` brings its bundle here.

### Signer Environments

Each signer's environment supplies `SIGNING_SECRET`. Local Link's is `bundle-link`.
The workflow selects that environment, while GitHub's configured protections
determine which branches may use it and whether review is required. The release workflow calls the same workflow for
the `link` bundle, then publishes what it sealed. `file` names one more file from the
repository to seal with the bundle, as `--file` does.

## Check a Bundle

`lnk bundle show` lists each program with its target and the target's
architecture, `x86_64` or `arm64`, so you see which machines the bundle
installs on. `--json` gives the same rows to another program. When
`SHA256SUMS` is present, `show` checks the listed files and rejects extra
files. It checks an existing signature against `--signer`, or classifies it
against Local Link's signer when you omit `--signer`.

```sh
lnk bundle show devbox --signer dev
```

### Unsigned Parts

You can inspect a part without sums or a signature when you omit
`--signer`, and the result says those checks were not supplied. An explicit
`--signer` refuses a bundle with no signature. A successful unsigned
inspection does not show that the part is a signed release. Only a sealed
bundle carries the signed checksums its installer requires, so keep the
reported signature state with the inspection result.

## Install a Bundle

A bundle is a folder in the published release layout,
`download/v<version>/` and `latest/download/`, holding each program's
archive, `install.sh`, `VERSION`, `COMMIT`, `SHA256SUMS` and its
signature. [Every installer reads it](../../../../../../scripts/docs/more/developing/releases.md#where-releases-are-read-from) as it is, from a folder here or
after a plain copy to a bucket, through `LNK_RELEASES_URL`.
An installed `lnk` installs only what a signer it trusts signed. The
bundle's own programs, in its `bin/`, install from the bundle itself, so
a box they make gets the bundle's build.

### Where Bundles Are Kept

A bundle goes to `~/.lnk/data/bundles/<name>/<version>-g<commit>/`,
by the first 12 characters of the commit it's built from, unless `--out`
names another folder. A dev or staging build's version names its commit
already, so its folder is its version alone. Every commit at one version,
as every build before a release is, gets a folder of its own. The name
is the built-in bundle's or the specification file's.

### Finding a Kept Bundle

`lnk bundle show devbox` finds the newest of a name, and a version finds
the newest of its commits. A create that fails part way removes the
version's folder it was filling, wherever it goes, so the next try
starts clean, and a folder that already holds a bundle is refused.

### Targets Checked First

Before it builds anything, `lnk bundle create` asks rustup which targets
the Rust toolchain each source pins has installed, and refuses one that
lacks a target the bundle builds for, naming the `rustup target add
<target>` that installs it, rather than failing in Cargo's words after
building the rest. A toolchain rustup doesn't manage is left to Cargo.

## Fix a Failed Build

[Bundle Troubleshooting](troubleshooting.md) says what each error means and how to fix it.

<!-- docs-tree:start -->

## Docs

### Pages

- [Signers](signers/README.md): A signer is what signs a bundle, with a secret that stays on the machine that signs

### More

- [Bundle Troubleshooting](troubleshooting.md): Bundle builds run Cargo, Git, and the signer's tools, so a failure names the step that stopped

<!-- docs-tree:end -->
