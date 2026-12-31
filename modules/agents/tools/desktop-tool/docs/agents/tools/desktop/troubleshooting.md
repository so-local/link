# Troubleshooting

What to do when [your agent's desktop](README.md) doesn't start, stays black, or a
program can't open it. Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk agent show
```

## "no Xvfb in the system's folders"

The tool found no `Xvfb` to start the display with in `/usr/bin`,
`/usr/local/bin`, or `/bin`, owned and written only by root. It never
looks on your `PATH`. Install it from your system's packages, or name
its program with `--xvfb <program>` when you register the tool by hand.

```sh
sudo apt-get install -y xvfb
```

## "display :120 is taken"

Another X server took the display number your agent's desktop keeps,
in `~/.lnk/data/agents/<agent>/desktop/display`, after the agent
started. The error says what holds the number: another X server's
socket, and whether another user runs that server, which the tool never
sends its cookie to; a process holding the number's lock in `/tmp`; or
a lock or socket that an ended X server of another user left, which only
that user or root can remove. Start your agent again, and the start
takes the first number no X server holds, no such leftover file holds,
and no other agent keeps.

```sh
lnk agent start
```

## The screenshot is black

Nothing is on the desktop yet, since it starts empty: start a program
with `run`.

## A program says it can't open the display

It was started before the desktop, which starts at the tool's first
call: take a screenshot first, then start it.

## Run Refuses the Browser

Start it as `"$BROWSER"`, which names the browser's own program: a
launcher may call programs Run refuses. If `$BROWSER` is empty and
Run answered `lnk sandbox: refused /usr/bin/google-chrome: add it to
[commands] allow`, no Chromium was found on the agent's `PATH` when it started, or
the browser was installed since. Install Google Chrome's Debian package,
or name the browser's program as `[tool.browser] program` in the
agent's specification, then start your agent again.

```sh
lnk agent start
```
