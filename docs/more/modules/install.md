# Install

**Install `lnk`, then pick the parts of Local Link you want.** `lnk` is one
small command with a module for each part, so you install only what you
use.

```sh
curl -fsSL https://local.link/install.sh | sh
lnk up
```

## What You Need

You need macOS on Apple Silicon or Intel, or Linux on x86_64 or arm64,
and OpenSSH 8.1 or newer, which macOS and most Linux have already. On
Linux, an agent's sandbox needs bubblewrap, from your system's packages,
and [`lnk sandbox check`](../../../modules/security/sandbox/docs/tooling/sandbox/README.md#sandbox) says how to install it. Link is free, and
installing needs no account.

## Install `lnk`

**The installer puts `lnk` alone in `~/.lnk/exec/bin`.** It first checks
Local Link's signature on the release with `ssh-keygen`, and it installs
nothing that fails a check. It leaves your shell's settings alone and
prints the line for your shell to add if that folder isn't on your
`PATH`. Your first `lnk` command then records this
[installation](../../../packages/machine/docs/config/installation.md),
Local Link under your user, with an ID that every upgrade keeps.

### Choose a Version or a Folder

`LNK_VERSION` installs a version other than the latest, as in
`curl -fsSL https://local.link/install.sh | LNK_VERSION=0.0.1 sh`.
`LNK_INSTALL_DIR` chooses another folder, one you can write, since `lnk`
installs its modules beside itself. The installer says so before it
downloads anything if you can't. The installer runs before `lnk` exists,
so [Files and Variables](../../../core/cli/docs/more/architecture/files.md#installsh)
lists its variables, not [`lnk variable list`](../../../core/cli/docs/config/variables.md#list-a-commands-variables).

### Over an Older `lnk`

Installed over an older `lnk`, the installer says which modules are the
older release's, and [`lnk upgrade`](guide.md#upgrade) brings them and
your files up to date. [Install `lnk`](../developing/setup/install.md)
covers installing from source, or switching between a release and a
source build.

## Pick Your Modules

Run `lnk up` and choose the parts you need when prompted. It installs
their modules; you can also add an individual module with [`lnk mod add`](guide.md#add-or-remove-a-module).
Before it installs, it lists each module and what it's for: the choice you made,
a module that requires it, or one it goes with. When
everything is already installed, it says so in one line and asks
nothing.

```sh
lnk up
lnk mod add slack
```

| Choice | What it's for |
|---|---|
| [agents](../../../modules/agents/agent/docs/agents/README.md) | Your own AI, running here in a sandbox |
| [models](../../../modules/agents/agent/docs/agents/models/agent/README.md) | The models on this computer, as an API |
| [storage](../../../modules/storage/storage/docs/services/storage/README.md) | Your files, backed up to your clouds |
| [boxes](../../../modules/compute/box/docs/services/boxes/README.md) | Machines in your own AWS or Google Cloud account |

`lnk up` takes choices only; a module's name, or a module from outside
Link, is `lnk mod add`'s. Only `lnk up` asks when you name none.
Run it again any time to add more. If you run a command whose module isn't
installed, `lnk` offers to install it. [Manage Modules](guide.md#what-each-choice-installs)
goes on from here: which modules each choice installs, how to add and
remove one, how to upgrade, and how to uninstall.

## More About It

What to do when installing fails is in
[Troubleshooting](troubleshooting.md#installing), and what's checked
before anything installs is in [Security](security.md).
