# Troubleshooting

What to do when [your agent](../README.md) doesn't install, start, stay running or
answer. Start by inspecting the current state, then use the symptom below to choose the next check.

```sh
lnk agent show
```

## "the … installer Link downloaded isn't the one it pins"

A bad download, often a rate limit. Nothing it downloaded ran, and
nothing changed: try again later.

## `start` offers no local models

No model runs on this computer yet: its fix is on [the model's
troubleshooting](../models/agent/troubleshooting.md#start-offers-no-local-models).

## Linux: "the sandbox needs bubblewrap"

Run the install command the refusal names for your system, then start
your agent again in its sandbox.

## Ubuntu: bubblewrap can't make the sandbox

Let `lnk agent start` add the AppArmor profile, which lets bubblewrap
make the sandbox.

## Linux: the agent stops when you log out

Enable lingering, so your services keep running once you log out.

```sh
sudo loginctl enable-linger $USER
```

## `start` says a socket is past the bytes a socket's path may be

Link's sockets are under your home, and a home's path over about 48
characters makes them too long: run it as a user with a shorter home.

## `chat` Says the Agent Isn't Running

Nothing answered at the agent's endpoint, so its harness isn't running.
Run the command it names, and read the log if it stops again.

```sh
lnk agent start --agent agent:<id>
lnk agent log show
```

### `chat` Says Another Program Answered

What listens on the agent's port couldn't prove that it holds the agent's
key, so Link sent nothing to it. Another program may have taken the port,
or the harness kept the key of an earlier start. `lnk agent start` gives
the harness a new key, and moves the agent to free ports where another
program holds its own.

## Linux: The Agent Doesn't Start Again After a Reboot

Over SSH without lingering, in a container or in WSL with systemd off,
there's no systemd for your user, so `lnk agent start` runs the agent as a background
process of yours. It keeps running after you close the terminal, except
in WSL, which Windows shuts down soon after the last one closes, with
systemd or without. It
isn't restarted if it dies or started at boot: start it again, or enable
lingering on a machine with systemd and log in again.

```sh
lnk agent start
sudo loginctl enable-linger $USER
```

## `status` says it isn't answering

Read `lnk agent log show --follow`, then the [Link
Harness](../../../../harnesses/link/docs/agents/harnesses/link/troubleshooting.md)
page, or its harness's own page.

## Getting hallucinations, or it forgets what was said earlier

Its window may be full, and what left it summarized. A larger `[window]
max` in its [specification](../../config/specs/agent.md)
helps, at a higher price per message.
