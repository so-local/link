//! What carries an agent's connections while it runs: started, paused,
//! quieted and stopped, with its storage bridge and scheduler's runner.

use super::*;
use link_connection_contract::{Ending, constants::STOP_TELLING};
use link_format::WithinExt;

impl Carrying {
    /// Carrying nothing: an agent whose plan couldn't be read.
    pub fn none() -> Self {
        Self {
            stop: Arc::new(AtomicBool::new(true)),
            quiet: Arc::new(AtomicBool::new(true)),
            connections: Vec::new(),
            runner: None,
            way_in: None,
            store: Vec::new(),
            recovery: None,
            threads: Mutex::default(),
        }
    }

    /// Asks the harness now for the answers of turns nobody took (a
    /// crash's, or a caller's that went), and sends each where it goes:
    /// for an agent whose harness stops when idle, asked as it wakes and
    /// before it stops, never by a connection held to it.
    pub fn recover_now(&self) -> anyhow::Result<()> {
        let Some(way_in) = &self.recovery else {
            return Ok(());
        };
        link_runtime::block_on(way_in.recover())
    }

    /// Waits for every thread, which is for good unless [`Self::stop`]s.
    pub fn wait(&self) {
        let threads = std::mem::take(&mut *self.threads.lock().unwrap_or_else(|e| e.into_inner()));
        for thread in threads {
            if thread.join().is_err() {
                link_format::aside_failed("wait for what carries an agent", &"it panicked");
            }
        }
    }

    /// Waits until `ending` says to end, or all it does has ended and what
    /// else its bridge holds is `closed`: whether it was told to.
    #[expect(
        clippy::disallowed_methods,
        reason = "polls a flag a signal's handler sets, which can wake nothing"
    )]
    pub(super) fn until(&self, ending: &AtomicBool, closed: impl Fn() -> bool) -> bool {
        while !ending.load(Ordering::Relaxed) {
            let threads = self.threads.lock().unwrap_or_else(|e| e.into_inner());
            let ended = threads.iter().all(std::thread::JoinHandle::is_finished);
            drop(threads);
            if ended && closed() {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        true
    }

    /// Stops carrying: each connection's bridge ends (its stdin closed),
    /// waited for while it tells whoever it leaves unanswered
    /// ([`STOP_TELLING`]), the way in takes no more messages and goes, the
    /// scheduler's runner ends ([`crate::kept::Kept::stop`]: asked, then
    /// waited for), and the threads end.
    pub fn stop(&self) {
        stop_all([self]);
    }
}

/// Stops each of `carrying` ([`Carrying::stop`]), all their bridges waited
/// for at once.
pub fn stop_all<'a>(carrying: impl IntoIterator<Item = &'a Carrying>) {
    let mut ending = Vec::new();
    let mut runners = Vec::new();
    for carrying in carrying {
        carrying.stop.store(true, Ordering::Relaxed);
        quiet(
            &carrying.quiet,
            &carrying.connections,
            carrying.way_in.iter().chain(&carrying.store),
            Ending::default(),
        );
        ending.extend(carrying.connections.iter().cloned());
        runners.extend(&carrying.runner);
    }
    ended(&ending);
    for runner in runners {
        runner.stop();
    }
}

/// Waits until each of `connections`' bridges ended, at most as long as
/// one may take to tell whoever it leaves unanswered.
#[expect(
    clippy::disallowed_methods,
    reason = "polls children another thread waits for"
)]
pub(super) fn ended(connections: &[Arc<Mutex<Option<Running>>>]) {
    let runs = |connection: &Arc<Mutex<Option<Running>>>| {
        let slot = connection.lock().unwrap_or_else(|e| e.into_inner());
        slot.is_some()
    };
    let until = Instant::now() + STOP_TELLING;
    while connections.iter().any(runs) {
        if Instant::now() >= until {
            link_format::daemon::warn!("a connection's bridge is still stopping: not waiting on");
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Stops taking messages: each connection's bridge ends (its stdin
/// closed), told `how` where that says something, and each socket in
/// `sockets` takes no more and goes.
pub(super) fn quiet<'a>(
    flag: &AtomicBool,
    connections: &[Arc<Mutex<Option<Running>>>],
    sockets: impl Iterator<Item = &'a PathBuf>,
    how: Ending,
) {
    flag.store(true, Ordering::Relaxed);
    for connection in connections {
        let mut slot = connection.lock().unwrap_or_else(|e| e.into_inner());
        let stdin = slot.as_mut().and_then(|running| running.stdin.take());
        if let Some(mut stdin) = stdin
            && how != Ending::default()
        {
            let told = link_connection_contract::stated(&how)
                .and_then(|line| Ok(stdin.write_all(line.as_bytes())?));
            link_format::Reported::reported(told, "tell a bridge how it stops");
        }
    }
    for path in sockets {
        // Woken to see it's stopped, then gone: a message to it from
        // now on finds nobody, and is tried again later.
        link_format::Reported::reported(
            std::os::unix::net::UnixStream::connect(path),
            "reach the bridge to check it is quiet",
        );
        link_format::aside_unless_missing(path, std::fs::remove_file(path));
    }
}

/// The mark that agent `agent` is paused (`lnk agent pause`, before a
/// move's switch): `~/.lnk/safe/agents/<agent>/paused`, with its
/// settings, where no harness reaches. While it's there, whatever
/// carries the agent's connections takes no message: its connections' bridges
/// stop reading, so their platforms keep what comes, and its way in
/// takes nothing.
pub fn pause_mark(agent: &str) -> PathBuf {
    settings::config_of(agent).join("paused")
}

/// The mark that what carries agent `agent`'s connections has stopped
/// taking messages, for its pause.
pub fn quiet_mark(agent: &str) -> PathBuf {
    settings::config_of(agent).join("paused.quiet")
}

/// Whether agent `agent` is paused.
pub fn paused(agent: &str) -> bool {
    pause_mark(agent).exists()
}

/// Pauses what carries agent `agent`'s connections and waits until it
/// takes no message, at most ten seconds: whoever waits for an answer is
/// told to send their message again, and nothing is kept for them. Until
/// [`unpause`].
#[expect(
    clippy::disallowed_methods,
    reason = "polls for quiet, which nothing announces"
)]
pub fn quieted(agent: &str) -> anyhow::Result<()> {
    link_files::create_private_dir(&settings::config_of(agent))?;
    link_format::aside_unless_missing(
        AsRef::<std::path::Path>::as_ref(&quiet_mark(agent)),
        std::fs::remove_file(quiet_mark(agent)),
    );
    link_files::write_private(&pause_mark(agent), b"")?;
    // What carries its connections says it took the pause, when something
    // does: its connections' bridges, or its way in.
    let carried = Plan::load(agent).is_ok_and(|plan| plan.from || !plan.connections.is_empty());
    let asked = Instant::now();
    while carried && !quiet_mark(agent).exists() && asked.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

/// Agent `agent` is no longer paused: a start, or `lnk agent resume`.
pub fn unpause(agent: &str) {
    link_format::aside_unless_missing(
        AsRef::<std::path::Path>::as_ref(&pause_mark(agent)),
        std::fs::remove_file(pause_mark(agent)),
    );
    link_format::aside_unless_missing(
        AsRef::<std::path::Path>::as_ref(&quiet_mark(agent)),
        std::fs::remove_file(quiet_mark(agent)),
    );
}

/// How often what carries an agent looks whether it's paused.
pub(super) const PAUSE_LOOK: Duration = Duration::from_millis(200);

/// Starts carrying agent `agent`'s connections and its messages from others
/// as `plan` says, running the scheduler's `runner` beside them if given
/// (none when something else runs it), until [`Carrying::stop`] ends it. With `held`, it holds a connection
/// to the harness to ask for what nobody took each time it's back; without,
/// the caller asks ([`Carrying::recover_now`]), so an idle harness is never
/// woken by it.
#[expect(
    clippy::disallowed_methods,
    reason = "polls its sockets for quiet, which nothing announces"
)]
pub fn carry(
    agent: &Settings,
    plan: &Plan,
    runner: Option<link_scheduler_tool_contract::cli::Runner>,
    held: bool,
) -> Carrying {
    let stop = Arc::new(AtomicBool::new(false));
    let quiet_now = Arc::new(AtomicBool::new(false));
    // Paused already: nothing taken, until a start or `resume`.
    if paused(&agent.name) {
        link_format::Reported::reported(
            link_files::write_private(&quiet_mark(&agent.name), b""),
            "mark the bridge quiet",
        );
        return Carrying {
            stop,
            quiet: Arc::new(AtomicBool::new(true)),
            ..Carrying::none()
        };
    }
    let mut threads = Vec::new();
    let shared = WayIn::new(agent, plan);
    let mut way_in_at = None;
    let mut kept_runner = None;
    // Messages from others (a schedule, a subagent), and the runner that
    // sends them, for a harness that reads who a message is from.
    if plan.from {
        let way_in = shared.sharing();
        let path = link_connection_contract::way_in(&agent.name);
        way_in_at = Some(path.clone());
        let stopped = quiet_now.clone();
        threads.push(std::thread::spawn(move || {
            if let Err(err) = way_in.listen(&path, &stopped) {
                link_format::daemon::warn!("the way in for messages from others: {err:#}");
            }
        }));
        if let Some(runner) = runner {
            let spelled = schedules_down::Spelled::default();
            let own = schedules_down::Own(crate::kept::Said("the scheduler"), spelled.clone());
            let (way_in, name, stopped) =
                (WayIn::new(agent, plan), agent.name.clone(), stop.clone());
            threads.push(std::thread::spawn(move || {
                schedules_down::keep_telling(&way_in, &name, &spelled, &stopped)
            }));
            let argv = runner.argv();
            kept_runner = Some(crate::kept::Kept::start(
                move || {
                    let mut command = link_secretive::process::command(&argv[0]);
                    command.args(&argv[1..]);
                    command
                },
                RUNNER_RESTART,
                own,
            ));
        }
        // Its background commands lost while it was down, and the ends not
        // told yet: swept once, as it starts.
        if let Some(argv) = crate::background::sweeper(agent) {
            std::thread::spawn(move || {
                if let Err(err) = link_secretive::process::command(&argv[0])
                    .args(&argv[1..])
                    .stdin(Stdio::null())
                    .status()
                {
                    link_format::daemon::warn!("sweeping the background commands: {err:#}");
                }
            });
        }
    }
    // Its webhooks' posts, on 127.0.0.1 at its port for them, for a
    // harness that says who a message is from and keeps a conversation's
    // tools: a post is a stranger's, with none of them.
    if let (Some(port), false) = (agent.webhook_port, agent.webhooks.is_empty()) {
        match plan.from && plan.tools {
            true => {
                let pushed = crate::pushed::PushedIn::new(
                    agent,
                    shared.sharing(),
                    crate::webhooks::hooks(&agent.name),
                );
                let at = std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, port));
                match pushed.listen(at, quiet_now.clone()) {
                    Ok(thread) => threads.push(thread),
                    Err(err) => link_format::daemon::warn!("its webhooks: {err:#}"),
                }
            }
            false => {
                link_format::daemon::info!(
                    "its webhooks take no posts: its harness can't say who a message is from, or \
                     keep a conversation's tools"
                )
            }
        }
    }
    // The answers of turns its harness finished after a crash, which
    // nobody waited for: asked for as the bridge starts, and again each
    // time the harness comes back after it couldn't be reached.
    let recovers = plan.recover && (plan.from || !plan.connections.is_empty());
    if recovers && held {
        let way_in = shared.sharing();
        let stopped = stop.clone();
        threads.push(std::thread::spawn(move || {
            way_in.deliver_recovered(&stopped)
        }));
    }
    let recovery = recovers.then(|| shared.sharing());
    // The answers that couldn't go where they go yet, whichever harness
    // gave them.
    if plan.from || !plan.connections.is_empty() {
        let (way_in, stopped) = (shared.sharing(), quiet_now.clone());
        threads.push(std::thread::spawn(move || way_in.send_waiting(&stopped)));
    }
    // What changes its instructions or skills, told to its owner.
    {
        let (way_in, agent, plan, stopped) = (
            shared.sharing(),
            agent.duplicate(),
            plan.duplicate(),
            stop.clone(),
        );
        threads.push(std::thread::spawn(move || {
            own_files::keep_telling(&way_in, &agent, plan.storage.as_ref(), &stopped)
        }));
    }
    // Its questions, asked on the owner's chats while it's carried.
    {
        let (way_in, name, stopped) = (shared, agent.name.clone(), stop.clone());
        threads.push(std::thread::spawn(move || {
            way_in.ask_owner(&name, &stopped)
        }));
    }
    // Messages a cloud that hosts agents held for it while it was paused
    // there, not given yet: given as its harness answers, as any message
    // would wake it, and as its chats take them.
    if !plan.connections.is_empty() {
        let (agent, plan) = (agent.duplicate(), plan.duplicate());
        let stopped = stop.clone();
        threads.push(std::thread::spawn(move || {
            give_held_until(&agent, &plan, &stopped)
        }));
    }
    // Its store bridge: the driver run here, outside the sandbox, for
    // this agent's calls alone.
    let mut store_at = Vec::new();
    if let Some(storage) = &plan.storage {
        let me = agent.identity();
        let memory = memory_storage(&me.owner, &agent.key());
        match serve_storage(me, storage, &memory, stop.clone()) {
            Ok(serving) => {
                for (socket, thread) in serving {
                    store_at.push(socket);
                    threads.push(thread);
                }
            }
            Err(err) => link_format::daemon::warn!("the store bridge: {err:#}"),
        }
    }
    let mut connections = Vec::new();
    for connection in &plan.connections {
        let Some(request) = request(agent, plan, connection) else {
            link_format::daemon::warn!("{connection} isn't connected: not carrying it");
            continue;
        };
        let Some(program) = link_core::find_module(connection) else {
            link_format::daemon::warn!(
                "the {connection} module (lnk-{connection}) isn't installed: not carrying {connection}"
            );
            continue;
        };
        if let Err(err) = make_state(&request) {
            link_format::daemon::warn!("not carrying {connection}: {err:#}");
            continue;
        }
        let connection = connection.clone();
        let (running, stopped) = (Arc::new(Mutex::new(None)), quiet_now.clone());
        connections.push(running.clone());
        threads.push(std::thread::spawn(move || {
            keep(&connection, &program, &request, &running, &stopped)
        }));
    }
    // A pause, seen within a moment: its connections and way in stop taking
    // messages, and it says so; the store bridge serves the turn in
    // flight until the agent stops.
    let (watching, name) = (stop.clone(), agent.name.clone());
    let (quieted, quieting) = (quiet_now.clone(), connections.clone());
    let sockets: Vec<PathBuf> = way_in_at.iter().cloned().collect();
    threads.push(std::thread::spawn(move || {
        while !watching.load(Ordering::Relaxed) && !quieted.load(Ordering::Relaxed) {
            if paused(&name) {
                quiet(
                    &quieted,
                    &quieting,
                    sockets.iter(),
                    Ending { pausing: true },
                );
                ended(&quieting);
                link_format::Reported::reported(
                    link_files::write_private(&quiet_mark(&name), b""),
                    "mark the bridge quiet",
                );
                return;
            }
            std::thread::sleep(PAUSE_LOOK);
        }
    }));
    Carrying {
        stop,
        quiet: quiet_now,
        connections,
        runner: kept_runner,
        way_in: way_in_at,
        store: store_at,
        recovery,
        threads: Mutex::new(threads),
    }
}

/// An error unless `dir` and every folder from `files` (the agent's own
/// folder) down to it is a folder, not a link: the driver runs outside
/// the sandbox there, so it must never be led elsewhere.
pub(super) fn real_folders(dir: &std::path::Path, files: &std::path::Path) -> anyhow::Result<()> {
    anyhow::ensure!(
        files.is_absolute(),
        "the store bridge has no agent's folder to check its conversations' folder in"
    );
    let below = dir.strip_prefix(files).within(format!(
        "{} isn't in {}",
        dir.display(),
        files.display()
    ))?;
    let real = |at: &std::path::Path| -> anyhow::Result<bool> {
        match std::fs::symlink_metadata(at) {
            Ok(meta) => {
                anyhow::ensure!(
                    meta.file_type().is_dir(),
                    "{} isn't a folder (a link?): the store bridge won't use it",
                    at.display()
                );
                Ok(true)
            }
            // Not made yet: the driver makes it, in a folder checked here.
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(err) => Err(err).within(format!("looking at {}", at.display())),
        }
    };
    let mut at = files.to_path_buf();
    if !real(&at)? {
        return Ok(());
    }
    for part in below.components() {
        at.push(part);
        if !real(&at)? {
            return Ok(());
        }
    }
    Ok(())
}

/// Runs the storage bridge of the agent `me` as `storage` says, and its
/// memory's way in at `memory`, until `stop`: each socket, and the thread
/// serving it, which sees `stop` at its socket's next connection. Each call
/// is proved as this agent's, by its key in this machine's keyring, and
/// answered by the driver of the place its collection is kept at, run here;
/// any other agent's is refused.
pub(super) fn serve_storage(
    me: link_sandbox_binding::Identity,
    storage: &StoragePlan,
    memory: &std::path::Path,
    stop: Arc<AtomicBool>,
) -> anyhow::Result<Vec<(PathBuf, std::thread::JoinHandle<()>)>> {
    // Without the agent's data, the check before each call checks
    // nothing: such a plan isn't run.
    // Not a refusal: a plan Link made without the agent's data is Link's own fault.
    anyhow::ensure!(
        storage.data.is_absolute(),
        "the storage bridge's plan names no agent's data: lnk agent start makes it again"
    );
    // In a folder the harness's sandbox writes: what's there first (a
    // stale socket, or a link the harness put there) is replaced,
    // never followed, so it changes nothing of yours.
    let (listener, remembers) = listen_storage(&storage.socket, memory)?;
    let mut serving = Vec::new();
    let driver_for = storage.driver_for(me.clone());
    let keys: Arc<dyn link_sandbox_binding::Keys> = Arc::new(link_sandbox_binding::Keyring::here());
    if let Some(listener) = remembers {
        let memory_for = storage.for_memory().driver_for(me);
        let (keys, stop) = (keys.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            link_store_contract::store::serve_storage(listener, keys, memory_for, stop)
        });
        serving.push((memory.to_path_buf(), thread));
    }
    let thread = std::thread::spawn(move || {
        link_store_contract::store::serve_storage(listener, keys, driver_for, stop)
    });
    serving.push((storage.socket.clone(), thread));
    Ok(serving)
}

/// The store bridge's socket at `store`, and memory's own way in, as
/// this agent, at `memory`: a folder only memory reads, and what memory
/// may write ([`StoragePlan::for_memory`]). Memory's failing (its path
/// too long for a socket, say) is said and leaves memory without it,
/// never the agent without its store bridge: a socket bound and then let
/// go stays at its path, refusing every call.
pub(super) fn listen_storage(
    store: &std::path::Path,
    memory: &std::path::Path,
) -> anyhow::Result<(
    std::os::unix::net::UnixListener,
    Option<std::os::unix::net::UnixListener>,
)> {
    let listener = link_sandbox_bridge::socket::listen_private(store)?;
    let memory = (|| {
        if let Some(dir) = memory.parent() {
            link_files::create_private_dir(dir).within(format!("creating {}", dir.display()))?;
        }
        link_sandbox_bridge::socket::listen_private(memory)
    })();
    match memory {
        Ok(memory) => Ok((listener, Some(memory))),
        Err(err) => {
            link_format::daemon::warn!(
                "memory's way to the store bridge: {err:#}: memory reaches nothing kept off the \
                 agent's folder"
            );
            Ok((listener, None))
        }
    }
}

/// Sleeps `wait`, a little at a time: whether it was stopped meanwhile.
#[expect(
    clippy::disallowed_methods,
    reason = "a pause that ends early when told to stop"
)]
pub(super) fn sleep_unless(wait: Duration, stop: &AtomicBool) -> bool {
    let until = Instant::now() + wait;
    while Instant::now() < until {
        if stop.load(Ordering::Relaxed) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(100).min(until - Instant::now()));
    }
    stop.load(Ordering::Relaxed)
}

/// When the scheduler's runner is started again after it ends: soon,
/// then less often while it keeps ending.
const RUNNER_RESTART: crate::kept::Restart = crate::kept::Restart {
    after: Duration::from_secs(2),
    at_most: Duration::from_secs(60),
};
