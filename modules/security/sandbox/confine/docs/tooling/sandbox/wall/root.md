# Sandboxes Run by Root

A sandboxed program that root starts is root too. Where a link is, and what
a folder holds, decides what [root's sandboxes](README.md) follow and
write.

## Links When Root Runs Local Link

Run by root, a sandboxed program is root too, so ownership can't tell the
system's links from a planted one. The link's folder does. Root's link is
followed when its folder is one that only root writes and that no sandbox
may write: a system folder (`/usr`, `/etc`), `/opt` itself, a folder above
your home, your home itself, `~/Link`, or a folder of Link's settings. A
link of root's anywhere else is refused, naming the real path to grant,
and one that leads nowhere is refused as that.

## Folders No Sandbox of Root's Writes

A sandbox run by root is refused a write of any folder whose links are
followed, so the two rules can't disagree. Refused are the system's
folders and all in them, your home, a folder holding your home, and a
folder holding Link's own, each by any path that leads to it, such as a
bind mount of it or of a part of it. A folder with one of these mounted
inside it is refused too, naming the mount. Root's own home is refused
too where `HOME` names another folder. A folder inside your home is
granted as ever.

## Projects Beside the System's Folders

A server's projects often sit in a folder the system shares: `/opt`,
`/usr/local`, `/usr/local/src`, `/usr/src`, `/var`, `/dev/shm`, or
`/run/media`. Root's sandbox writes a folder in one, such as `/opt/app`
or `/var/www`, though never the shared folder itself, nor what the
system or a package manager keeps there, such as `/usr/local/bin`,
`/opt/homebrew`, or cron's jobs.

### Packed Box Slots

A packed box keeps its slots in a folder of its own in `/run`, which is
the system's, or in `/srv`. Root names that one folder in `/etc/lnk/workers.json` as it [marks the box
packed](../../../../../docs/tooling/sandbox/more/workers.md#mark-a-packed-box), and each slot's sandbox writes in
its own folder there. No specification can name such a folder, so an agent
can't open one in `/run`. A folder that anyone but root could swap for
another is refused, and everything else in `/run` stays closed.

### What Local Link Knows by Name

Local Link knows the usual ones by name, not every program's: give
root's sandbox a project's own folder, never one a system service keeps.
