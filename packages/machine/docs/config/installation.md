# Installations

> Installations Keep a Stable Identity

**An installation is Local Link under one OS user.** A machine is the hardware the installation runs on. Local Link writes the installation's stable ID and name
in `~/.lnk/safe/link/installation.toml` the first time it needs them, readable
only by you (600).

```toml
# ~/.lnk/safe/link/installation.toml
id = "a1b2c3d4e5f6"
name = "mac"
```

## Stable Identity

`id` never changes when the installation is renamed. Output writes it
as `installation:<id>`. When two programs start at once on a new
installation, a lock makes them agree on one ID. Local Link refuses an
installation file that lacks either field or holds any other.

## From Install to Uninstall

**An installation lasts from your first `lnk` command until you delete
its `rest` part.** [Install](../../../../docs/more/modules/install.md)
puts `lnk` on this computer, and the first command writes
`installation.toml`. [`lnk upgrade`](../../../../docs/more/modules/guide.md#upgrade)
keeps the file and its ID. [`lnk uninstall`](../../../../docs/more/modules/guide.md#uninstall)
keeps the file only when you keep `rest`, so installing again is then
the same installation.

## Settings Owned by Modules

[Machine-wide agent policy](../../../../modules/agents/agent/docs/agents/more/settings/README.md) lives in `~/.lnk/safe/agents/policy.toml`.
[Keeper settings](../../../../modules/security/secret/docs/config/secrets/README.md) live in `~/.lnk/safe/secrets/settings.toml`.
Each module reads only its own typed settings document. Installation identity
contains no module settings.

## Machine Kind

Machine kind describes the machine, not the installation. Root's
`/etc/lnk/kind.toml` says whether the machine is a box (`kind = "box"`),
with its `os` and `arch`, or your computer (`kind = "computer"`), the
kind a machine with no such file has. The OS
labels are `ubuntu-24.04`, `ubuntu-22.04`, `debian-13` and `macos`.
These labels describe the guest. Each provider separately refuses an
OS it cannot supply, and the cloud contract accepts only its
Ubuntu image set.

<!-- spec-reference:start -->

## Checked Reference

These fields are checked against the released type. An unset optional
value waits for its feature to resolve it.

```text
root: id, name
/etc/lnk/kind.toml: arch, kind, os
```

<!-- spec-reference:end -->

## Machine Decisions

[Decisions](installation/decisions.md) explains how the installation identity is chosen
and retained, so callers can distinguish stable identity from display names.
