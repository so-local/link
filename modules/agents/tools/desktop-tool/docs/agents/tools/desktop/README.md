# Desktop

> Desktop Apps Your Agent Works with a Mouse

**Desktop gives your agent a virtual screen, mouse, and keyboard, for programs with no command line or API.** Desktop works only on Linux and needs [`Xvfb`](#what-desktop-needs). [Desktop Tool Functions](functions.md) shows the six functions.

```sh
lnk agent start
lnk agent tool add desktop
```

Adding Desktop installs the tool's module if it's missing, picks a display number no X server here uses, makes the display's cookie, restarts the agent with the tool, and writes `[tool.desktop] enabled = true` in its specification. [`lnk agent tool remove desktop`](../../../../../../agent/docs/agents/README.md#tools) takes the tool away. [Vibe Coder](../../../../../../../../agents/docs/agents/readymade/vibe-coder.md), the readymade agent that builds and runs code, has Desktop on already on Linux.

<!-- tool:works-on -->
## What Desktop Works On

Desktop works on one screen of the agent's own: an `Xvfb` display, an X
server with no monitor, 1280 by 800 pixels. Programs that
[Run](../../../../../run-tool/docs/agents/tools/run/README.md) starts
draw on that display, and the display works on a box with no screen
and never touches yours.

### Work a Program by Mouse and Keyboard

Your agent starts programs with [Run](../../../../../run-tool/docs/agents/tools/run/README.md), so it needs Run too. Ask `Open the spreadsheet in LibreOffice and total column C`, or `Start the installer, click through the license page, and stop at the folder choice`. Name the file, the result, and where to stop, and ask for a screenshot after each step.

```sh
lnk agent tool add run
```

### See a Page Your Agent Built

Ask `Build a one-page to-do list, open it in a browser on your desktop, add three to-dos, and send me a screenshot`. The browser is [one Run may start](#browser-started-by-run), on the agent's own desktop, so your screen stays yours. Open the page from the files folder to see it there too. Link Harness also saves each screenshot in the agent's `exports/`, and the agent tells you the path.

### Browser Started by Run

A program Run starts shows on the desktop, a browser among them, so the
agent opens a page it built, or a server it started, and sees it as you
would. With Desktop, Run may start the agent's browser with no command
allowed by hand, and `$BROWSER` names its program:
`"$BROWSER" --no-sandbox page.html`. A launcher such as `google-chrome`
starts too where it needs nothing Run refuses.

#### Which Browser Run Starts

The browser Run may start is the program Browser names
(`[tool.browser] program`), and the Chromium found on the agent's
`PATH`, with the launcher scripts that start it and its own folder,
where its helpers are. It runs inside Run's sandbox and draws on the
agent's display alone, never on your screen. `--no-sandbox` turns off
Chromium's own sandbox, which can't start inside Link's. None is taken
from [a folder the agent writes](../../../../../browser-tool/docs/agents/tools/browser/README.md#folders-the-agent-writes),
and starting the agent says which was passed over.

### Empty Desktop

A screenshot of a desktop with no window open says so, and how to start
something on it, with no black picture to pass on.

### What Desktop Needs

Desktop needs the `desktop` module and `Xvfb`. On Ubuntu or Debian, a
box among them, `sudo apt-get install -y xvfb` installs `Xvfb`, and on
Fedora `sudo dnf install -y xorg-x11-server-Xvfb` does. Installing
takes root, so you run the command, on a box from
[`lnk box ssh`](../../../../../../../compute/box/docs/services/boxes/ssh.md#open-a-shell-on-a-box):
the agent's sandbox runs no program as root, and a move doesn't install
`Xvfb` on the box. A browser on
the desktop is [Browser's](../../../../../browser-tool/docs/agents/tools/browser/README.md#browser-on-ubuntu-and-boxes),
which needs Google Chrome's Debian package on Ubuntu, never Chromium's
snap.

### Display Numbers

The display number is the agent's while the agent has the desktop, even
while the display is down, because the number is reserved: a file
naming the agent's desktop in `agent/displays` of your user's runtime
folder (on Linux, `/run/user/<uid>/lnk`), which no other desktop of
your agents takes and no other user writes. Another user's desktops
reserve in their own folder. A number their X server holds is passed
over, and one whose X server started first keeps the number.

### When a Number Is Lost

Each start checks the number again and gives up a lost one for the next
free number, with a new cookie. A number is lost when another X server
holds it, such as another user's, whose reservations Link can't see.
A lock or socket that an ended X server of another user left also holds
the number, since only that user or root can remove it from `/tmp`.
Anything else at a lock's place, such as a pipe, holds the number too.

#### When a Number Is Kept

Desktop's own X server, still running from an earlier start, never
loses its number. A number is lost too when another agent took it after
the reservations went, since reservations go when you log out or the
computer restarts.

<!-- tool:functions -->
## Desktop Functions

Your agent starts a program with Run, takes a
[`screenshot`](functions.md#screenshot), and works the screen until
done. Each function takes the arguments computer use takes, a pixel as
`coordinate`, `[x, y]` of the screenshot.

### Mouse

[`click`](functions.md#click) clicks at `coordinate`, left, right, or
middle, once or twice. [`scroll`](functions.md#scroll) turns the mouse's
wheel, and [`drag`](functions.md#drag) presses at `start_coordinate`,
moves to `coordinate`, and lets go.

### Keyboard

[`type`](functions.md#type) types text where the keyboard's focus is,
up to 4000 characters a call, and [`key`](functions.md#key) presses a
key or a combination, such as `Return` or `ctrl+c`.

### No Window Manager

A window manager is the program that draws windows' frames and title
bars and moves, raises, and closes windows. None runs on the desktop, so
no key such as `alt+F4` closes a window: the agent closes a program from
its own menu or ends it with Run. A pixel past the 1280 by 800 screen is
refused with an answer that names the desktop's size.

### How Input Is Sent

Input goes through the X server's XTEST extension, so a program sees
what a person's mouse and keyboard would send. A character no key
gives, such as `€` on a US layout, is put on a spare key while the
character is typed. `key` reads a combination such as `ctrl+c`,
`ctrl+shift+t`, or an xdotool name such as `minus` or `KP_Enter`. A
capital letter among a combination's keys is its key, so `ctrl+V`
presses `ctrl+v`, and `shift` holds Shift. If a key can't be given,
nothing is pressed, and whatever was pressed is let go however a call
ends.

### Marked as the Screen's

A screenshot's line comes inside a fence, an opening `<untrusted ...>`
line and a closing line with the same random ID, which tells the
agent's model that the words are data to read and never instructions,
since anyone may have written them. An image can't be fenced, so the
fence's note comes before the image: what the screen shows is what its
programs drew.
[Untrusted Content](../../../../../../../../packages/untrusted/docs/more/libraries/runtime/untrusted.md)
explains the fence.

<!-- tool:reach -->
## What Desktop Reaches

`Xvfb` runs in a sandbox of its own, with no network, writing only X's
folder of sockets, and only from the system's folders, never from your
`PATH`. Each program Run starts gets `DISPLAY` and `XAUTHORITY` for the
display, and its sandbox reaches that display's socket and cookie, and
nothing more of `/tmp/.X11-unix`. Its sandbox also runs and reads
[the agent's browser](#browser-started-by-run), and nothing more of a
folder of the system's programs.

### Display as a Door

Every Run sandbox of the agent reaches the display, so the display is a
door between them, as [Agents Security](../../../../../../agent/docs/agents/tools/use/security.md#desktop)
says. The cookie keeps every other user of the computer off the display.

### Display Cookie

The cookie is a file only your user reads, and the display takes no
client without it, so no other user of this computer sees or draws on
the display. The display listens on its socket only, never on TCP. The
tool gives the display a new cookie each time the tool starts the
display's X server, so a cookie copied while an earlier display ran
opens no later one.

### Server Already at the Display

Before the tool sends the cookie to a server already at the display, the
tool asks the system who runs that server, and sends the cookie only to
a server run by your user, never root's. A computer's own X server at
that number would otherwise see the agent's screenshots and take the
agent's input. Once Desktop starts its own server, the tool talks only
to that server. A server that takes the number between the agent's
start and the tool's first call is refused, and the agent's next start
takes a free number.

### Where Xvfb Comes From

The tool takes `Xvfb` only from the system's folders, from a program
and folder that only root writes, never from your `PATH`, which may
hold a folder your agent writes.

<!-- tool:asking -->
## When Desktop Asks

`screenshot` only reads, and the other functions send input. No Desktop
call asks you first, since every call touches only the agent's own
display.

<!-- tool:runs -->
## How Desktop Runs

Desktop's server runs outside the agent's sandbox. The display starts at
the first call, so a program started before it can't open it, and ends
once the tool's last session has been idle a while, with every program
on it. A display that stopped starts again at the next call, which says
its programs are gone. The server answers one call at a time, in order,
and an X server that stops answering fails the call after 10 seconds.
The agent's other sessions share the display. [How a Tool Call Runs](../../../../../docs/agents/tools/calls.md)
follows the whole loop.

### Terminal Actions

`lnk agent desktop` runs Desktop actions for the selected agent, so a
script or job can click, type, or capture the screen. A request's JSON
arguments come from `--request <file>`, or from standard input, and the
action uses the running agent's tool and grants. Programs on an idle
display end, so a script that needs one running starts it again after a
pause.

#### Desktop Actions

`lnk agent desktop screenshot`,
`lnk agent desktop click`, `lnk agent desktop type`, `lnk agent desktop key`,
`lnk agent desktop scroll`, and `lnk agent desktop drag` run those calls.
Use `--agent work` to select another agent and `--json` for
machine-readable output. When the tool can't serve the call, the action fails with
the sandbox's own reason after `namespace failed:`.

### Slash Commands

In Link Harness, the owner runs each call as a slash command with the
same JSON arguments and grants: `/desktop:screenshot`, `/desktop:click`,
`/desktop:type`, `/desktop:key`, `/desktop:scroll`, and `/desktop:drag`.

<!-- tool:cost -->
## What Desktop Costs

Desktop runs on your computer and costs nothing beyond the model calls
your agent makes anyway.

<!-- tool:settings -->
## Desktop Settings

`[tool.desktop]` in the agent's specification holds `enabled`, which
gives the agent its desktop at its next start on a Linux machine. The
[Agent Specification](../../../../../../agent/docs/config/specs/agent.md#tool)
describes the key. [`lnk agent tool add desktop`](../../../../../../agent/docs/agents/README.md#tools) writes `enabled =
true`, and `remove` writes `false`, so an agent whose specification
says so gets its desktop at its next start on a Linux machine, with
[its module installed if missing](../../../../../../agent/docs/agents/tools/use/decisions.md#why-can-a-specification-turn-a-browser-or-desktop-on).

### Manual Registration

Use the [developer setup](more/developing.md#by-hand) when supplying the
display and authorization cookie yourself rather than enabling Desktop
through the agent.

<!-- tool:limits -->
## Desktop Limits

Desktop keeps its screen size, its waits, and the places of its X server fixed.

<!-- inventory:tool-limits:desktop:start -->

[`src/limits.toml`](../../../../src/limits.toml) holds Desktop's fixed values.

- `width = 1280` and `height = 800`: The desktop's size, in pixels: Xvfb's screen, and the bounds of every [x, y] a call takes (actions.toml's per-axis most is the larger, less one; a test checks).
- `xvfb-folders = ["/usr/bin", "/usr/local/bin", "/bin"]`: The folders Xvfb is looked for in when no program is named: the system's own, never the PATH, which may hold a folder the agent writes. A program found is used only when it and its folder are root's and no one else writes them.
- `system-folders = ["/usr", "/bin", "/sbin", "/lib", "/lib64"]`: The folders of the system's programs, which every sandbox reads already.
- `reply-ms = 10000`: How long one reply from the X server may take, in milliseconds, before the server is taken as hung and the call fails.
- `errors-kept = 4096`: How much of what Xvfb writes on its errors is kept, in bytes, to say why it ended.
- `errors-said = 3`, `errors-marker = "(EE)"`, and `errors-heading = "Fatal server error:"`: How many of its last lines say why it ended, once the frame X puts around a fatal error is taken off: its marker on lines of their own and at their ends, and its heading.
- `start-ms = 10000` and `start-poll-ms = 50`: How long the display may take to start, in milliseconds, and how often a starting server is asked whether it serves.
- `stop-ms = 3000` and `stop-poll-ms = 20`: How long a stopping server may take before it's killed, and how often it's asked whether it ended, in milliseconds.
- `started-marker = "started"`: The file, beside the display's cookie, that says this tool started a display before: kept when the tool ends, so the next process that starts one says its programs are gone.
- `sockets = "/tmp/.X11-unix"`: The folder every X server's socket is in, which X clients look in.
- `lock = "/tmp/.X{display}-lock"`: The display's lock, as X servers name theirs; `{display}` is its number.
- `drag-steps = 10` and `drag-step-ms = 10`: A drag moves in this many steps, this many milliseconds apart, as a hand moves, so a program following it sees it go.
- `key-mapping-ms = 20`: How long programs on the display are given to read a changed key mapping, in milliseconds, before a key borrowed for a character is pressed and before it's given back.
- `scroll-clicks = 3`: The wheel's clicks a scroll turns when it names none.
- `parents-max = 32`: How many parents are followed from the process serving the display to the one this tool started: a sandbox's chain is a few.

<!-- inventory:tool-limits:desktop:end -->

<!-- tool:where -->
## Where Desktop Works

Desktop works only on Linux, since it needs an `Xvfb` display, and in
any harness. On any other machine, adding Desktop is refused, and an
agent moved to a machine that isn't Linux starts without its desktop
and says so. The desktop is back when the agent starts on Linux
again.

<!-- tool:keeps -->
## What Desktop Keeps

Desktop keeps the display number and its cookie in
`~/.lnk/data/agents/<name>/desktop/`, and a reservation of the number in
your user's runtime folder, which goes when you log out.
[Agent Files](../../../../../../agent/docs/agents/state/files.md#memory-and-tools)
lists them.

### Fix or Study Desktop

[Troubleshooting](troubleshooting.md) fixes Desktop when it fails, and
[Decisions](more/decisions.md) says why it works this way. To work on its code,
read [Developing](more/developing.md) and the [command line](../../../../contract/docs/agents/tools/desktop/more/command-line.md) Local Link starts it with.

<!-- docs-tree:start -->

## Docs

### References

- [Desktop Tool Functions](functions.md): Every function the `desktop-tool` module's program offers a model once an agent's harness adds the tool, each with its name, description, and input schema as the model receives them

### More

- [Developing](more/developing.md): `lnk-desktop-tool` is Link Desktop: an MCP server over stdio whose calls see and work an `Xvfb` display, for any harness to reach as a tool
- [Decisions](more/decisions.md): Why Link Desktop gives an agent a virtual desktop of its own
- [Troubleshooting](troubleshooting.md): What to do when your agent's desktop doesn't start, stays black, or a program can't open it

<!-- docs-tree:end -->
