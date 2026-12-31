# Troubleshooting

What to do when [your agent's browser](README.md) doesn't start, reach a page or
keep a sign-in. Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk agent show
```

## The browser's program

When the browser finds no Chromium, or can't start the one it found or
was named.

### "no Chromium here"

Local Link found no browser it drives on this computer. Without one, `lnk
agent tool add browser` is refused, and an agent that had a browser starts
without it until you install one and add the browser again. On Linux the
refusal names Google Chrome's Debian package, with the two commands that
download and install it, as
[Browser on Ubuntu and Boxes](README.md#browser-on-ubuntu-and-boxes)
shows, because Ubuntu's Chromium is a snap and can't start there. On a
Mac, install Google Chrome or Chromium. Or
[name its program](README.md#name-the-program) in the agent's specification.

### "the browser starts Chromium 120 or newer"

The Chromium found is older than the browser starts. Update it from
your distribution or Google, or [name a newer one](README.md#name-the-program) as `[tool.browser]
program`.

### "The browser's own sandbox refused a program"

The browser runs in a sandbox of its own, which allows only its program
and that program's folder, so an agent's `[commands] allow` never
reaches it. The program it started is a launcher script, refused each
program it calls, such as `/usr/bin/id`, or Chromium started another.
Find the program the script starts and [name it as
`[tool.browser] program`](README.md#name-the-program).

### "only launcher scripts here"

Each browser found on the `PATH` is a script whose last `exec` line
names no program by its absolute path, so none can start in the
browser's sandbox. Find the program one starts and [name it as
`[tool.browser] program`](README.md#name-the-program).

### "[tool.browser] program … is a script"

The program your agent's specification names starts with `#!`, so it would run
inside the browser's sandbox and be refused the programs it calls.
Name the program the script starts instead. A refusal that the setting
isn't an absolute path, isn't a file here, or isn't executable names
what to fix the same way. Your agent runs without its browser until a
start finds the setting sound.

### "in a folder the agent writes"

A browser on the `PATH`, or the one your specification names, is in a
folder you let the agent write, or a link in one leads to it. The agent
could change that program, so [the browser takes none from
there](README.md#folders-the-agent-writes). Install a browser in a folder
the agent doesn't write, name its program as `[tool.browser] program`, or
stop granting the agent that folder.

## "the browser didn't start"

The answer ends with the browser's last words. Chromium from a snap
can't run in the sandbox: install it from your distribution or Google.
Known distribution launchers resolve to their browser engine, so startup
does not depend on host configuration scripts outside the sandbox.

### Find the denied resource

After a failed attempt, [read the log](../../../../../../agent/docs/agents/start/log/README.md#read-the-log). Tool failures include the
tool name, chat and error. If Chrome's dialog remains, its report's
`Termination Reason` and framework path help identify the denial. Share
those diagnostics without tokens or passwords. The browser's resource
permissions belong to its module, so granting the agent your whole home
is unnecessary.

```sh
lnk agent log show
```

## "can't be kept to a route"

On a Mac the browser refuses to start for an agent whose traffic leaves
through a route. Only Link's sandbox keeps a program to a route, and on
a Mac Chromium runs in its own sandbox, so a page would leave another
way. Remove the agent's route, or give the agent a Linux computer for
browsing. [Security](security.md#no-route-on-a-mac) says why.

## "wasn't opened: refused"

The host is outside [the agent's internet hosts](README.md#internet-hosts), which the browser
inherits. See them, then add
the host, or `*` for any:

```sh
lnk agent permission add --internet.hosts example.com
```

## "refused past this machine"

The agent's grants allow the host, so the refusal came from past this
machine. When it names a proxy, that proxy (yours, or the agent's route)
refused the host or found no such host: ask its owner whether it lets the
host through. When it names this machine's network, a firewall in front
of it refused the host, or the host isn't there.

## "the browser's way out is paused"

The sandbox's proxy paused the browser after a page reached for what no
normal page does. See why, then open it again by the name the answer gives:

```sh
lnk sandbox list --paused
lnk sandbox start run-4242-1a2b3c4d
```

## Click Refused

A click is made only where it lands on its part, and the answer says what
is there instead.

### "is under another part of the page"

Something else, such as a cookie banner, covers the part, and the
answer names it. The agent closes or scrolls past it, then clicks again.

### "takes no click while a dialog of the page is open"

The page put up a dialog that takes every click until it's answered, and
the answer says which. The agent answers or closes it first.

### "changed as the pointer came"

The page renamed the part as it scrolled or the pointer reached it, as
"Following" turns into "Unfollow". The answer gives the new name, and the
agent clicks again if that's the one it wants.

### "had put another part there"

The press was on the part, and the page changed before it ended, so its
end was kept from what came. The agent reads the page to see what the
press did.

### "The page heard nothing of the click"

A script of the page or another site's frame took the click first. The
agent reads the page before it clicks again.

### "is hidden in a component of the page"

The page keeps from every tool which button is there. The agent reaches
it by the keyboard, or finds another part that does the same.

### "would land on another part"

The part is filled by another part, such as a row by its button. The
answer gives that one's number, and the agent clicks the one it wants.

### "would land in a frame of another site"

The tool can't tell what such a frame shows. The agent opens the frame's
address by itself to use it.

### "takes no click where it stands"

The part has no room on the page, or lets clicks through. The agent
reaches it with `key`, by `Tab` and `Enter`, or finds another part that
does the same.

### "A dialog of the browser's own is open"

Chrome opened a dialog of its own over the page, such as one asking
whether to open another program, and it takes every click and key. No
screenshot shows it. The agent's clicks, typing and Enter still work, made
from inside the page, and any other key or a hover is refused. The agent
opens a page to close the dialog.

## "on this machine or its network"

The page is local, on this computer or your network, which the browser
reaches only where the agent's grants name its port or host, as
[Open a page on your network](README.md#open-a-page-on-your-network) shows.
The refusal names the command that grants the page's own port or host.
`--browser.hosts` opens nothing here, since it names pages of the
internet that open in your own browser:

```sh
lnk agent permission add --localhost.ports 3000
```

A grant opens only a server of this computer's, such as one you run
yourself. A server the agent started with Run is that command's own,
so the refusal says to start it with a browser on it in one background
command and look at it on the agent's desktop. A grant of the agent's
own server's port makes the port this computer's inside every sandbox
of the agent, where its server then can't listen.

## "there's no [3] on the page now"

A part's number is that of the last read, and the page changed since:
read it again for its numbers.

## A site doesn't remember the sign-in

Each agent has its own profile, which keeps its cookies; give the same
`--profile`. Only a conversation answering you uses it: a member's or a
stranger's turn opens in [a context of its own](README.md#each-conversations-page) that keeps nothing.
