# Keep Your Agent Running

**Your agent keeps running through crashes and reboots until you stop the agent.** This page explains what happens at each stop, restart, and boot,
and how an agent gets out through a company's proxy.

## Stops

`lnk agent stop` ends your agent and everything started for it, and keeps
the agent off until you start it again.

### How Long a Stop Waits

A harness asked to stop has 35 seconds to finish the turns it's
answering and exit, and its proxy then kills it and all it started.
`lnk agent stop` waits up to 45 seconds, so it outlasts a harness that
ignores the stop. A stop succeeds only once the agent's harness and all
it started are gone, and reports an error if any remain at the deadline.
A tool's server or a bridge still ending 15 seconds later is said in a warning.

### What a Stop Ends

A stop ends everything started for the agent, however it runs (in a
terminal, as a background service, or woken when a message comes):
its harness, its bridge and connections, its scheduler's runner and the
calendar's wake, and its background commands. Nothing of it fires a
job or answers a message until it starts again. Its browser ends within
seconds, whoever else runs. What every agent here shares (the sandbox's
and other modules' bridges) ends with the last agent stopped, and that
stop returns only once they have, waiting up to 15 seconds.

### Stop an Agent in a Terminal

One started with `--foreground` is `running in a terminal` to
`status`, and stops with Ctrl-C there, `lnk agent stop`, or a SIGTERM or
SIGHUP to `lnk`, which it passes on to the harness and waits for (one
asleep for being idle just ends). On Linux, `lnk` killed outright
(SIGKILL) sends its harness a SIGTERM all the same, so nothing it
started keeps the agent's ports. Until then another `lnk agent start`
says it runs there. Its output shows there and goes to its log too, as
a service's does, so `lnk agent log show` reads it either way.

### What a Crashed Part Leaves

A harness ends with its proxy, even when the proxy is killed outright. On
Linux without systemd for your user, any part of the agent that was
killed, its harness included, can leave a process it started. Local Link can't prove that
process is still the agent's, so the stop never ends it. The stop ends
everything else, then fails and names the process session, the command
that shows it and the command that ends it. Run that command, and the next
`lnk agent start` or `lnk agent stop` works.

### What a Killed Terminal Leaves

A start in a terminal keeps the number of the process it runs beside its
lock. When the start is killed outright, that process can take its
35 seconds to end. `lnk agent stop` finds the process, ends it with
everything it started, and only then says the agent is stopped.

### Environment Services

An agent created [with an environment](create.md#create-with-an-environment)
starts the environment's services with it and stops them with it, when a run
in a terminal ends and when a start fails too. Of two starts of one agent at
once, one that fails leaves the services to the other.

## Restarts

`lnk agent restart` stops the agent and starts it with the settings it has
now.

### Restart During a Move

`restart` first finishes or takes back a move of the agent that was cut
off, as a start does. Where the agent runs elsewhere, it says so and
starts nothing here. An agent held by a move from another computer, or
paused for one, isn't restarted, and its harness isn't changed. The
message names `lnk agent start`, which ends that hold.

### Two Starts at Once

One start sets an agent up at a time. A second one, such as the restart
that making a team asks for while the harness still installs, says
"Waiting for another start" and goes on once the first has ended. The
second then reads the agent's settings again, so the agent runs with
what changed meanwhile.

### Restart From Within an Agent

An agent, or a program of its own outside a sandbox, may restart or change
that same agent. The stop ends the program that asked, and the command goes
on without it, so the agent comes back. What the command said is kept in
`~/.lnk/data/logs/lnk-agent-apart.out` and `lnk-agent-apart.err`. A webhook
an agent adds to itself is served from its next restart, and one
that starts itself with `--foreground` starts in the background.

## Reboots

On a Mac your agent starts at your next login, and on Linux with systemd it
starts as the computer does.

### Start Again After a Reboot

On native Linux, a start in the background also enables
`lnk-boot-<id>.service`, which runs `lnk agent start` for the agent each
time your systemd starts. A boot clears the sockets and files a start
makes beside the service, so a running agent comes back whole after a
reboot, on a box too. `lnk agent stop` removes it with the service.

### Answer What a Boot Can't

A start at a boot has nobody to ask, so it grants nothing new. An agent
whose harness now asks for more than you allowed stays stopped, the
service's log says why, and `lnk agent show` names the need and the
command that answers it. Every other agent comes back with what you
already allowed. The upgrade that brought the need, `lnk agent list` and
`lnk agent show` say so before the next boot does, and say the same of a
harness whose emptied home asks to download its programs again.

## Reach the Internet Through Your Proxy

A background agent leaves through your proxy, as the terminal that started
it does. A company's network often reaches the internet only through an
HTTPS proxy, set as `HTTPS_PROXY` with its certificate authority in
`SSL_CERT_FILE`. The start reads those variables once and hands them to
the agent's service, which gets nothing else from your shell. A command
whose `SSL_CERT_FILE` can't be read, or holds no certificate, names the file.

### Every Tool Reads One Decision

Every tool the agent starts leaves through your proxy: the web tool's
fetches, the run tool's sandbox and the browser. A refusal by your proxy
names the proxy's address, never a name that doesn't resolve. A proxy
whose address holds a login isn't handed on, since the service's
definition is written where others may read it.
