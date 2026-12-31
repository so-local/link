# Service Contract

> Manage Services Through One Process Contract

`link-service` runs background services as `lnk`'s modules
run them, through one job and lifecycle API. Native machines use launchd
or systemd, while explicitly configured Linux guests use a durable
process supervisor.

## A service

A `Job` is what a service runs: its `argv`, `env`, working folder and
log. A service is named by a launchd label and a systemd unit name, and
its file is a plist (`plist_path_of`) or a unit (`unit_path_of`).

### Native Units

Linux registers unit files by absolute path before reloading systemd.
A unit in a custom `HOME` or `XDG_CONFIG_HOME` can therefore start even when
its folder is outside the user manager's search path. Paths retain their
original filesystem bytes. Starts, stops and status queries use the current
user's bus in `/run/user/<uid>` when `XDG_RUNTIME_DIR` is absent, while an
explicit runtime directory is preserved.

### Local Service Peers

`peer::uid` obtains a connected Unix socket's peer identity from the
kernel, using Linux credentials or macOS peer IDs. `peer::owner`
accepts root or the service's own user for administrative operations.
It never trusts a user ID supplied in a request. Workload protocols
still authorize their principal and resource scope independently.

### Process Lifetime Observation

`started` captures a process's start stamp in system units. `live` checks
whether the process still has that stamp and can run, so a reused process
number or an unreaped zombie does not extend the captured owner's
lifetime. Linux reads the process state and start time from `/proc`, and
macOS reads the same information through libproc. Failed observations
remain errors for callers that must wait for an owner to exit. A Mac
refuses to signal a process group whose programs have all ended, and
`group_ended` tells that from a refusal to stop one still running.

### What a job may not say

A job whose unit or plist could say more than it means is refused: a
control character, such as a newline, in a systemd value would start a
new directive.

### `LNK_SERVICES=off`

With it, which tests set, neither launchd nor systemd is asked anything
(`managed`). Both `off` and `0` also
skip guest marker selection and supervision. Installation and removal
keep their inert service-file behavior without changing guest intent.
A service's name doesn't depend on `HOME`, so a test's agent would
otherwise stop or replace yours.

### What a unit is handed

`setenv_args` is `systemd-run`'s `--setenv` for each variable of this
process a unit of Link's is started with: `HOME`, `PATH`, `LANG`,
`XDG_CONFIG_HOME`, `XDG_RUNTIME_DIR` and Link's own (`LNK_*`), but one
naming a secret (a token, key, password). By name only, so `systemd-run` takes each value
from its own environment and none is on its command line for `ps` to
show.

### Guest Process Entry

A guest supervisor and worker enter through the program's hidden `guest-service` command. The service package owns the typed request: the process role, unit, and launch epoch. Callers build its arguments from that type, and the program parses it before choosing a runtime. The driver verifies the epoch before it touches the service's state.

### What Outlives a Run

A detached service, a bridge or a tool's server that agents share, the
memory engine and a page opened for a person can all be started from
inside an agent's run, and none belongs to that run. `apart::start` and
`apart::spawn` start each in a session of its own.

#### Record of Each One

The program that starts one writes the new process's number, start stamp
and boot to `~/.lnk/safe/link/apart/<pid>.json`, which no sandbox opens. A
login with another runtime folder, or a cleaned one, finds the same records,
and a sandbox's proxy, whose `HOME` is its program's, is told the folder
(`--apart`).

#### Written Down Before It Runs

A process started apart is held until every record of it is written, its
service's too, and only then runs its program. A stop finds a running
program only by those records. When one can't be written, as on a full
disk, or whoever starts the process dies first, the process ends without
running anything.

#### What an Ending Run Leaves

A run that ends leaves exactly the sessions recorded there and ends
everything else it started, so a program that only detaches itself ends
with its run. No process is asked what it is. A run is never spared by its
own record, and a record of a reused number or another boot counts for
nothing.

#### Record That Can't Be Read

A record that can't be read counts against the one process its file is named
for. A stop leaves that process running, ends the rest, and fails with how
to end it by hand. The next start after that process has ended removes the
record.

#### Programs in a systemd Service

systemd ends every process of a service it stops, recorded or not. So a
program started apart from inside a user's service is moved to a scope of its
own, `lnk-apart-<pid>.scope`, which ends once the program does.

#### Command That Stops Its Own Run

`apart::again` runs a command again apart when Link's sandbox program is
around it, as for an agent's tool that restarts its agent. The first process
waits and passes on what the second says. A command that systemd couldn't
move out of the service is refused before it stops anything.

#### Variables of a Command Run Again

A command run again keeps the variables a person's terminal gives it and
Link's own, and loses the rest of its run's. Its run's proxy ends with the
run, so the command goes out by the owner's network instead, from
`LNK_OWNER_NETWORK` or, in a harness with no sandbox, `LNK_NETWORK_AROUND`.
Where a run has neither, the command reads it from the job its service was
started with.

#### Variables of a Detached Service

A service with no manager to run it gets what systemd would give it, `HOME`,
`USER`, `LOGNAME`, `SHELL`, `LANG`, `XDG_RUNTIME_DIR` and the system's `PATH`,
and its job's own variables. Nothing else of whoever starts it reaches it.

## Starting and stopping

`start` installs the service for its job and (re)starts it, and
`start_all` starts several, with one reload of systemd for all of them
on Linux. `stop` stops the service and removes it, so it doesn't start
at login. It fails, saying why, while systemd or launchd still has the
service running or can't say, and then the service's file stays, so
stopping it again works.

### `start_at_boot` and `forget_at_boot`

`start_at_boot` writes and enables a one-shot user unit that runs its job
each time the user's systemd starts (a boot with lingering on, or a
login), never at once: what a program does beside its service that a
boot clears, such as the runtime folder's sockets and files, is done
again. systemd reads it at the next reload. `forget_at_boot` disables
it and removes its file without stopping it, since what it runs may be
what calls it. On macOS, for a guest's driver, and for a user with no
systemd of their own, neither does anything.

### `stop_before_start` and `reload`

`stop_before_start` stops one, leaving systemd's reload to the `start`
or `start_all` that follows, since each reload reloads every unit;
`reload` has systemd read the units again after ones with no start to
follow. There's nothing to reload with launchd.

### A Service That Won't Stop

A `stop` whose manager can't end the service has the manager kill it,
then stops it once more. If it still runs, `stop` is an error that names
the command to stop it, and its file stays, so a later `stop` finds it.
On Linux the service is looked for where this user's systemd listens:
`$XDG_RUNTIME_DIR`, or `/run/user/<uid>` when only that has one.

### `stop_from_within`

Stops a service from its own process, by its file: the file removed, so
neither a restart nor the next login runs it, and its stop not waited
for, since it ends this process. Best effort.

### `pause` and `resume`

`pause` stops a service for now, its file kept, so `resume` starts it
again as it was: an agent stopped for being idle.

### Another program's service

`unload_other` stops a service of another program's by its label or
unit, before its file is removed, and `load_other` starts it again
once its file is back. Both are best effort.

### On macOS

Unloading waits, up to 50 seconds, until launchd has let the job go,
since `bootout` returns before the job is gone. Each plist gives a job
45 seconds to end (`ExitTimeOut`), so none is killed sooner than that.
It waits as long again once the job is killed. When launchd then refuses
the new one, a restart unloads once more, waits 2 seconds and tries
again.

#### What launchd Lets Go

launchd forgets a job once the job's own process and its group end, and a
program the job ran in a session of its own can run on. An unload lists
what the job started before it asks, then looks for each once launchd has
let the job go: what still runs is asked to end, and killed after 45
seconds. The unload fails and names any that is left.

#### What a Failed Unload Remembers

An unload keeps what the job ran in `<runtime>/lnk/left/<label>.json` until
all of it is seen gone. The next stop or start of a service whose unload
failed or was cut off therefore still ends what the job left, though
launchd has forgotten the job. A full disk, or a file there that can't be
read, keeps no stop from ending the service.

#### Programs an Unload Never Sees

A program whose parents had all ended before the unload looked (a double
fork), or which leaves between two looks 200 ms apart, isn't in that list.
Such a program runs on, and the unload still says stopped. Linux has the
same limit for a program run with no sandbox when no systemd manages the
service, and for one whose sandbox proxy was killed outright. `ps` shows
what still runs.

## How Long a Service Has to End

A service asked to stop has 45 seconds, one value (`ENDS`) for launchd's
`ExitTimeOut`, systemd's `TimeoutStopSec` and a detached service's stop.
A sandbox's proxy gives the program it runs 35 seconds and then kills it
(`RUN_ENDS`), so a program that ignores a stop is ended by its own proxy
on every system, never left behind by the kill of that proxy. A test
holds the order of the two.

## System Services

`system::Service` adds a host-owned name and user to the same `Job`.
Its plan renders a systemd system unit or a launchd system daemon with
the shared argument and XML escaping. `system::Control` owns install,
stop and removal commands, with an injectable native runner for tests.
System services start without a login session and use private files.
Credentials belong in separate private files named by arguments, not
inside a service definition. Native manager authority remains required.

## After logout

systemd stops a user's services when their last session ends, unless
lingering is on for the user: on a server reached over SSH, a service
would stop at logout. `keep_after_logout` turns it on, which systemd
lets users do for themselves on most systems, or else says how.

### Where Lingering Keeps Nothing

With no systemd running it says that the service outlives a logout and
won't start by itself after a restart. In WSL, with systemd or without,
Windows ends it soon after the last terminal closes, and it says that.
The check runs once a process, so a command starting several services,
such as a team's members, says it once. Nothing on macOS.

## No User Manager

A Linux user can have no systemd user manager: over SSH without
lingering, in a container or in WSL with systemd off, `systemctl --user` can't connect to
a bus, and a plain container has no `systemctl` at all. When `start` or
`start_all` meets either, the service runs detached.

### A systemctl Off the PATH

Where the user's systemd listens in their runtime folder, a `systemctl`
that isn't on the `PATH` is an error: nothing starts detached beside
systemd, and nothing is said to be stopped.

### A Detached Service

It runs as a detached process of the user instead: in a session of its
own, so it outlives the terminal and the command that started it, its
output appended to the job's log, and its process identity (number and
start time) kept in the service's folder in Link's hidden services
folder (`detached.json`). The unit file is still written, for when a manager
exists. Stops, pauses and removals leave nothing to ask of a systemd that
isn't there, and say nothing of it.

### The Same Functions

Callers use the same functions. `stop` and `stop_before_start` end the
process and all of its session, whatever process group each is in (asked
to end, killed after 45 seconds), and then forget it, `pause`
ends it and keeps its job, `resume` starts it again, and `running` and
`status` answer from the identity, `runs` counting starts. A start with
the process already there replaces it, and a start that systemd accepts
ends one it had detached.

### Two Callers at Once

A start or stop reads the identity again, under a lock, before it changes
it. A stop overtaken by another finds nothing left to do, and one
overtaken by a start leaves the new process running and known. The lock
is never held while a process ends, since that process may be stopping
its own service.

### What a Job Leaves Running

A job's process can end while others of its session still run. Once its
number is free, nothing proves the session is still the service's, so
nothing in it is signaled. `stop` then waits for the session to empty, as
another `stop` may be ending it, and after 10 seconds fails. The error
names the session, the command that ends it (`pkill -KILL -s`), and to
try again, and the service stays known until then.

### Never Two at Once

`running` answers yes while any of the session runs. `pause` fails with
the same words as `stop`, so an idle agent is never marked asleep with
its harness still running. A start or `resume` fails too, never replacing
the only record that names what's left.

### Hidden Processes

A process that `/proc` hides from this user counts when the kernel says
it's in the session. Where `/proc` leaves it out altogether
(`hidepid=2`), the kernel is asked about the service's own number and
group, and a stop that can't list what runs fails, keeps the record and
names the command that ends it.

### What It Doesn't Do

Nothing restarts a detached service if it dies, and nothing starts it
again at boot or login: [`lnk agent start`](../../../../../../modules/agents/agent/docs/agents/README.md#start-your-agent) after a reboot starts it again.
This is not the guest mode below, which a person selects, and which
supervises and restarts.

## Linux guests

A prepared Linux guest without systemd selects process supervision
with `/etc/lnk/service.toml`. Missing native service tools never select
this mode, and the caller continues using the same `Job`, start, stop,
pause, resume and status functions.

### Explicit selection

The closed configuration contains exactly `schema = 1` and
`mode = "guest"`. The file and its ancestors must belong to root and
deny writes by other users, with trusted sticky directories allowed by
the shared file reader. The reader refuses links, nonregular files,
unknown fields, unsupported versions and configurations over 4 KiB.
Only an absent file in trusted folders selects native behavior.

### Process entry

An executable declares the hidden `guest-service` command using the shared
`cli::GuestEntry` type. After its invocation boundary parses that request,
it dispatches it to `guest_service_entry` before starting a runtime or worker
threads. The function returns `Result<()>`; ordinary invocation stays with
the caller's normal command dispatch. Non-Linux builds refuse guest entry.

### Lifecycle and readiness

Start waits for the worker to report the actual job process identity.
This confirms execution, while application readiness remains the
caller's check. The controller survives the initiating terminal,
restarts an exited job after ten seconds and stays active while pause
stops the worker. Resume explicitly restarts a paused job, including
after controller loss. A guest reboot requires a new explicit start
or resume, and makes old process identities stale.

### Ownership and recovery

The controller owns an unreaped worker process-group leader through
[`OwnedChild`](../../../../../secretive/docs/more/libraries/files/secretive.md#ownedchild).
Its main thread remains active during pause. Kernel parent-death
notification makes the worker stop its own group when the controller
dies. Persisted boot identity, process start ticks and generation fence
status and late completions. Recovery never signals a stored numeric
PID, and refuses replacement when an old group may still be live.

### Durable intent

Private state under `.lnk/safe/link/services/<unit>/` records the job, desired
state, revision, controller generation, process identities and start
count. Short metadata transactions precede external work. Stop records
its intent before waiting for confirmed cleanup, while stop from within
the service records that intent without waiting on itself. A unit file
remains at `unit_path_of` for the existing installed-service checks.

### Bounds and scope

Control waits and lock acquisition each have a ten-second deadline.
Jobs have at most 256 arguments and a serialized size below 128 KiB,
with absolute work and log paths. Each output pump uses an 8 KiB buffer
and truncates its private log before a write would exceed 8 MiB,
resetting the recorded start offset. Descendants must stay in the
owned process group. This guest lifecycle adds no host confinement or
resource guarantee, which belongs to the VM's host authority.

### Debug configuration path

Debug builds accept `LNK_TEST_SERVICE_SETTINGS` as a different marker
path, retaining all production root and ancestor checks. Release
builds always use `/etc/lnk/service.toml`. Unit fixtures inject owners
only in test code, and a path override never authorizes an untrusted
marker or substitutes for guest bootstrap verification.

### Debug runtime folder

Debug builds take `LNK_TEST_USER_RUNTIME` as the folder systemd makes
for this user, so a test's program never finds the systemd its machine
runs. Release builds always use `/run/user/<uid>`.

## Its log

`open_log` opens the log for a new start: a regular file, only the
user's, in a folder only the user's, which launchd or systemd (outside
the sandbox) then appends the service's output to, or a start in a
terminal does itself. It records where this start's lines begin, kept
next to the log (`start_path`), for [`lnk agent log show`](../../../../../../modules/agents/agent/docs/agents/start/log/README.md#read-the-log).

## Its state

`running` says whether a service is installed and its process running,
and `status` gives its `Status`, from one `launchctl print` or
`systemctl show`. `running_each` and `status_each` ask for several at
once, in one `systemctl` or `launchctl`, rather than one per service.

### Without a systemd

`systemctl` runs as the user, reaching the user's bus in
`/run/user/<uid>` from a service's environment, which may lack it.
systemd's error when this user has no systemd of their own (over SSH,
in WSL or a container) is turned into what to do about it.

## Replace a Running Program

[Program Exchange](services/exchange.md) explains the handoff protocol
used to replace a running executable while preserving its service role.
