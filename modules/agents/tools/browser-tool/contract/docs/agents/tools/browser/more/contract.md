# Finding Chromium

`link-browser-tool-contract` finds the Chromium program on this machine,
so the browser and the agent module start the same program. Chromium is
the open-source browser Google Chrome, Microsoft Edge, and Brave are
built on.

## Search Order

`find::find_launch` looks on the `PATH` for each name Chromium goes by,
the commonest first (`chromium`, `chromium-browser`, `google-chrome`,
`google-chrome-stable`, `microsoft-edge`, `brave-browser`), then where a
Mac keeps it, in `/Applications`. `find::find_launch_on` searches a
`PATH` it's given instead, such as the one an agent's programs run with.

## Launchers and Engines

The program a search finds is never a script. A distribution launcher,
such as Debian's `/usr/bin/chromium` or Google's `/usr/bin/google-chrome`,
is swapped for the engine it starts, its real program. Any other script
is followed to the program its last `exec` line names by an absolute
path, through at most four scripts, and a script that names none that
way is passed over.

## Folders an Agent Writes

A search is given the folders the agent writes (`written::Written`) and
takes nothing from them. Each step of a program's path is looked at, each
link followed, and compared with those folders by the folder itself, so
another name or case for one is the same folder. A launcher script, the
program it starts and the program on the `PATH` are each held to it.

## Launch Contents

A search answers a `Launch`: the engine, and each launcher script that
starts it, in the order they run, from the one on the `PATH`. None is
there when the name on the `PATH` is the engine itself. A script passed
over on the way is never among them. What was passed over for being in a
folder the agent writes is in `passed`, which the caller says.

## Browser and Agent Callers

The browser starts the engine inside its sandbox, where a script would
be refused the programs it calls. The agent module allows a desktop's
`run` sandbox each script of the launch and the engine, with the
engine's folder, so a program a model types, such as
`google-chrome page.html`, starts there as it does in your shell.

## Finding Constants

`constants.rs` keeps the names, the Mac's places, the distribution
launchers with their engines, the folders of the system's programs that
are never allowed whole, and how deep and how far a launcher is read.
