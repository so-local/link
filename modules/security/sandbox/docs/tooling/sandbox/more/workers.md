# Worker Maintenance

The worker installer maintains an ordinary Linux box's privileged launcher
and controller identity. Run it on a made box as the controller account;
a non-root controller needs its existing non-interactive sudo authority.
Installing again keeps the recorded controller, while its account is
there, and says whose the box stays. Run with `sudo`, it records
the user who ran `sudo`, never root for them.

## Refresh the Launcher

After upgrading the sandbox module, the controller refreshes the root-owned
copy with the internal worker installer. It records the controller's UID,
primary GID, and supplementary groups in ordinary mode before later jobs run.

```sh
lnk sandbox workers --install
```

## Mark a Packed Box

A packed box runs each sandbox as its slot's own user, which a service
on the box makes, so it has no controller. Root marks it packed, and the
worker settings then send every sandbox there through its slot's user.
Root also names the folder the slots are in, one inside its own in `/run`
or `/srv`, where [no other sandbox root starts may write](../../../../confine/docs/tooling/sandbox/wall/root.md#packed-box-slots).

```sh
lnk sandbox workers --packed /run/my-box/slots
```

## Installed Records

The installer writes `/etc/lnk/workers.json` and
`/usr/local/lib/lnk/lnk-sandbox`, then installs the `lnk-workers-reap`
boot-cleanup service. Its sudo command default preserves the launcher's
explicit descriptors and PATH, and grants workers no additional sudo access.

## Uninstall and Install Again

[`lnk uninstall`](../../../../../../../docs/more/modules/guide.md#uninstall) keeping any of your data keeps the launcher, so a box's
agents start again once Link is installed again. Only an uninstall keeping
no part removes it, by `lnk sandbox workers
--uninstall`. The launcher must be the same build as the sandbox module,
since the two read each other's worker plan. Installing the module again
from another release offers to refresh the launcher with `lnk sandbox
workers --install`, as `lnk upgrade` does.
[Worker Security](../../../../../../compute/box/docs/services/boxes/lifecycle/on-a-box.md#working-users)
explains identity isolation and cleanup that remains uncertain.
