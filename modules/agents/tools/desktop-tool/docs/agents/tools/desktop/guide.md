# Desktop Guide

Use Desktop on Linux to work programs that have no command line or API, by screenshot, mouse, and keyboard. Each use case below starts from [Desktop](README.md), which explains how the tool works and installs `Xvfb`.

## Total a Column in a Spreadsheet

You have a spreadsheet and want an answer from it, with no script to write. Vibe Coder, the readymade agent that builds and runs code, starts programs with Run, so give it Desktop for this job. Ask:

> "Open the spreadsheet in LibreOffice and total column C."

The agent starts the program with [Run](../../../../../run-tool/docs/agents/tools/run/README.md), takes a [`screenshot`](functions.md#screenshot), and clicks and types until the total shows. Start the program before the first call only if you want it ready, since the display [starts at the first call](README.md#how-desktop-runs) and a program started earlier can't open it. To get the most out of the job, name the file and the result you want. Ask the agent to take a screenshot after each step, since a program's window is the only proof of what happened.

## See a Page You Asked For

You asked Vibe Coder for a web page and want to see it working, not
only read its code. Ask:

> "Build a one-page to-do list, open it in a browser on your desktop, add three to-dos, and send me a screenshot."

The agent writes the page in its files folder, starts a browser on it
with [Run](../../../../../run-tool/docs/agents/tools/run/README.md),
or a server it starts and the browser beside it, then
[types](functions.md#type) the to-dos and takes a
[`screenshot`](functions.md#screenshot). The browser is
[the one Run may start](README.md#browser-started-by-run), on the agent's
own desktop, so your screen stays yours: open the page from the files
folder to see it there too. Each screenshot is saved in `exports/` of
the agent's own folder, and the agent tells you its path.

## Drive a Program with a Graphical Interface

You use a program that only offers menus and dialogs, such as an installer or a design tool. Ask:

> "Start the installer, click through the license page, and stop at the folder choice."

The agent works the [mouse](README.md#mouse) with [`click`](functions.md#click), [`scroll`](functions.md#scroll), and [`drag`](functions.md#drag), and the [keyboard](README.md#keyboard) with [`type`](functions.md#type) and [`key`](functions.md#key). Windows have [no frames](README.md#no-window-manager), so the agent closes a program from its own menu or ends the program with Run. A pixel past the 1280 by 800 screen is refused.

## Watch a Program Run on a Box

You want a program to run on a machine with no screen, such as the box `gcp-1`, and to see what it shows. The display is virtual, so [a box needs only `Xvfb`](README.md#what-desktop-needs), and your own screen stays untouched. Ask the agent to start the program and to send a screenshot at each stage. Combine Desktop with [Browser](../../../../../browser-tool/docs/agents/tools/browser/README.md) for a page that needs the whole screen, and install Google Chrome's package on Ubuntu first.

## Script Desktop Actions

You want a job or a script to click, type, or capture the screen of a running agent. The [terminal actions](README.md#terminal-actions) of `lnk agent desktop` run the same calls, each from a JSON request. A script sends a request file with `--request`, reads the answer, and uses `--json` for a program. Programs on the display end [when the tool's last session has been idle a while](README.md#how-desktop-runs), so a script that needs one running starts it again after a pause.
