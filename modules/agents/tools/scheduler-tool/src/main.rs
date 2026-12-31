//! `lnk-scheduler-tool`: Link scheduler, subagents and schedules for any
//! harness that reads who a message is from (`link_scheduler_tool`):
//!
//! ```sh
//! lnk-scheduler-tool serve --state <dir> [caps] [teams] [--driver address --socket <socket> --as <agent id>] [--store-bridge <socket>]  # the tool, MCP over stdio
//! lnk-scheduler-tool run --state <dir> --way-in <socket> --as <agent id> [--keyring <dir>] [caps] [teams] [--way-in-of <id>=<socket>]... [--driver service|cron|address] [--socket <socket>] [--store-bridge <socket>]
//! lnk-scheduler-tool run --agents <file> --time-zone <zone>      # one runner for many agents
//! lnk-scheduler-tool cron install --label <name> <run's flags>   # the calendar wakes `run --driver cron`
//! lnk-scheduler-tool cron uninstall --label <name>
//! ```
//!
//! The runner's driver is `service` (it runs for good, from the agent's
//! bridge, and ends once asked by a SIGTERM or once the process that
//! started it is gone, as `run --agents` does) unless `--driver cron` says the machine's calendar wakes it
//! once a minute (`cron install`): it fires what's due and stops. On a
//! machine that runs the agent only while it answers, `--driver address`
//! with the machine's `--socket`: `serve`, after each
//! call that changes the jobs, and `run`, after it fired what's due and
//! stopped, tell the machine when they're next due, proved as the agent
//! (`--as`), and the machine runs `run` again then. There the jobs are
//! kept off the machine, through its store bridge (`--store-bridge`, a
//! Unix socket), each call proved as the agent, so a sleeping agent's
//! jobs outlive it, and whichever machine it's bound to next reads them;
//! `--state` keeps only what's the machine's (the runners' and the
//! posts' locks). With
//! `--agents`, one runner fires for every agent its file lists, each by
//! the flags it would be run with alone, all in one time zone (Link's
//! bridge for all of a machine's agents runs one a zone).
//!
//! The runner fires as its agent alone (`--as <agent id>`): each firing
//! is a bridge's call, proved with the agent's key from the machine's
//! keyring (`--keyring`, else Link's), read at each firing.
//!
//! An agent on a team is given its ID (`--agent-id`), its teams
//! (`--team-id <name>=<id>`) and their other members
//! (`--teammate <team>/<name>=<agent id>`), and the runner each
//! teammate's way in (`--way-in-of`): whom it may send to is Link's to
//! say, never this program's. A teammate with no way in here isn't
//! reached.
//!
//! The caps are the agent's spec's (`[tool.scheduler]`): `--per-day`,
//! `--subagents`, `--hops`, `--late run|skip` and `--time-zone local|<zone>`
//! (its times' time zone), each required, and the runner's `--timeout`
//! (how long it waits on a firing), so the numbers are never this
//! program's.

mod owing;

use link_scheduler_tool_contract::health::{self, AgentHealth, Health, Spell};
use owing::{Owing, Retry};
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::Context;
use link_format::{Done, Out, Product, Prose, Report, Sentence, Usage, cmd, phrase, sentence};
use link_interactions::{STORE_VAR, WORK_URL_VAR, reached::Approvals};
use link_scheduler_tool::cli::{self, Command, Flags, FlagsDriver, FlagsLate};
use link_scheduler_tool::{
    Address, Addressed, Caller, Caps, Cron, Driver, Store, Teams, WayIn, Ways, calendar::Calendar,
    mcp, run, run_while, set_zone, store::Bridge,
};

fn main() -> std::process::ExitCode {
    // Safe to hold a secret before anything else: no core dump, no other
    // process of this user reading it.
    link_secretive::process::guard();
    link_core::describe_component!();
    link_settings::output::run(|out| try_main(out).map_err(failed))
}

/// What wakes the runner (`--driver`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wakes {
    /// It runs for good (`service`).
    Service,
    /// The machine's calendar, once a minute (`cron`).
    Cron,
    /// The machine, told at its address when the jobs are next due
    /// (`address`).
    Address,
}

/// What `serve` and `run` take.
struct Args {
    state: PathBuf,
    definitions: Option<PathBuf>,
    way_in: Option<PathBuf>,
    caps: Caps,
    teams: Teams,
    /// Each teammate's way in, by its agent's ID.
    ways: std::collections::BTreeMap<String, PathBuf>,
    /// The `--driver`.
    driver: Wakes,
    /// The machine's socket (`--socket`), on the address driver.
    address: Option<PathBuf>,
    /// Its times' time zone (`--time-zone`), set for the process by the
    /// command ([`set_zone`]).
    zone: String,
    /// The agent it fires as (`--as`), and the keyring its key is in
    /// (`--keyring`).
    caller: Option<String>,
    keyring: Option<PathBuf>,
    /// The store bridge its jobs are kept through (`--store-bridge`), in
    /// place of the folder.
    store_bridge: Option<PathBuf>,
    /// Where what the agent's owner stopped is read (`--work`).
    work: Work,
}

/// Where what the agent's owner stopped is read (`--work`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Work {
    /// In this machine's approvals (`store`).
    Store,
    /// Through the agent's proxy (`bridge`): `serve`'s, confined, never
    /// the runner's.
    Bridge,
}

fn args(given: &Flags) -> anyhow::Result<Args> {
    let driver = given.driver();
    let work = match given.work() {
        cli::FlagsWork::Store => Work::Store,
        cli::FlagsWork::Bridge => Work::Bridge,
    };
    let given = given.clone();
    let mut teams = Teams {
        agent: given.agent_id,
        ..Teams::default()
    };
    for team in &given.team_id {
        teams.add_team(team)?;
    }
    for teammate in &given.teammate {
        teams.add_teammate(teammate)?;
    }
    let mut ways = std::collections::BTreeMap::new();
    for arg in &given.way_in_of {
        let (agent, socket) = arg
            .split_once('=')
            .context("--way-in-of is <agent id>=<socket>")?;
        link_machine::machine::check_id(agent)?;
        ways.insert(agent.to_string(), PathBuf::from(socket));
    }
    let driver = match driver {
        FlagsDriver::Service => Wakes::Service,
        FlagsDriver::Cron => Wakes::Cron,
        FlagsDriver::Address => Wakes::Address,
    };
    let timeout = match &given.timeout {
        Some(given) => Some(Some(given.get()).filter(|t| !t.is_zero()).context(Usage)?),
        None => None,
    };
    let late = given.late.map(|late| matches!(late, FlagsLate::Run));
    let (state, definitions, way_in) = (given.state, given.definitions, given.way_in);
    let (per_day, subagents, hops, zone) =
        (given.per_day, given.subagents, given.hops, given.time_zone);
    let (address, store_bridge) = (given.socket, given.store_bridge);
    let (caller, keyring) = (given.r#as, given.keyring);
    let zone = zone.context(Usage)?;
    teams.check()?;
    anyhow::ensure!(
        (driver == Wakes::Address) == address.is_some(),
        "--driver address and --socket <socket>, the machine's, go together"
    );
    anyhow::ensure!(
        store_bridge.is_none() || caller.is_some(),
        "--store-bridge is called as the agent --as names"
    );
    let caps = Caps {
        per_day: per_day.context(Usage)?,
        subagents: subagents.context(Usage)?,
        hops: hops.context(Usage)?,
        late_runs: late.context(Usage)?,
        interval: given.interval.map(|interval| interval.get()),
        timeout,
    };
    Ok(Args {
        definitions,
        state: state.context(Usage)?,
        way_in,
        caps,
        teams,
        ways,
        driver,
        address,
        zone,
        caller,
        keyring,
        store_bridge,
        work,
    })
}

/// Projects the agent's schedule definitions (`--definitions`) into its
/// jobs, at a runner's start, under the runner's mark
/// ([`Store::runner`]): what a runner killed before it was firing waits
/// again first, since a job being fired can't be changed. While it runs, too,
/// as they change: false when one being fired is left for later.
fn project(args: &Args, store: &Store) -> anyhow::Result<bool> {
    if let Some(path) = &args.definitions {
        let definitions: link_scheduler_tool_contract::definitions::Definitions =
            link_files::saved::parse_json(&std::fs::read(path)?)?;
        return link_scheduler_tool::portable::install(
            store,
            &definitions.schedules,
            link_scheduler_tool::now(),
        );
    }
    Ok(true)
}

/// The store: its jobs through the store bridge with `--store-bridge`,
/// proved as agent `--as` with its key from `--keyring`'s; else in
/// `--state`, which holds the rest either way.
///
/// Its agent's stops are read as [`approvals`] says.
fn store(args: &Args) -> anyhow::Result<Store> {
    let store = match &args.store_bridge {
        Some(socket) => Store::with(&args.state, Arc::new(Bridge::new(socket, caller(args)?))),
        None => Store::new(&args.state),
    }?;
    let store = match (&args.store_bridge, &args.definitions) {
        (Some(_), None) => store.taken_up_elsewhere(),
        _ => store,
    };
    Ok(store.with_approvals(approvals(args)?))
}

/// The agent's approvals, which say what its owner stopped: this
/// machine's, or, confined where those aren't (`--work bridge`), what its
/// proxy's route answers. None without that route, or for a `serve` told
/// no agent: the runner, which always is, looks at each job as it starts.
fn approvals(args: &Args) -> anyhow::Result<Option<Approvals>> {
    let Some(agent) = args.teams.agent.as_ref().or(args.caller.as_ref()) else {
        return Ok(None);
    };
    let read = |name: &str| match std::env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(err) => Err(err).with_context(|| format!("reading {name}")),
    };
    let (folder, route) = match (read(STORE_VAR)?, args.work) {
        (None, Work::Store) => (Some(machines()?), None),
        (folder, Work::Store) => (folder, None),
        (folder, Work::Bridge) => (folder, read(WORK_URL_VAR)?),
    };
    let approvals = Approvals::of(
        |name| match name {
            STORE_VAR => folder.clone(),
            _ => route.clone(),
        },
        agent,
    )?;
    anyhow::ensure!(
        approvals.is_some() || args.work == Work::Bridge,
        "{STORE_VAR} isn't an absolute folder"
    );
    Ok(approvals)
}

/// This machine's approvals folder.
fn machines() -> anyhow::Result<String> {
    let folder = link_files::layout::Hidden::Approvals.try_path()?;
    folder
        .into_os_string()
        .into_string()
        .map_err(|path| anyhow::anyhow!("the approvals folder {path:?} isn't text"))
}

/// The runner reads this machine's own approvals: `--work bridge` is
/// `serve`'s alone.
fn runs_with_store(args: &Args) -> anyhow::Result<()> {
    anyhow::ensure!(
        args.work == Work::Store,
        "--work bridge is serve's: the runner reads this machine's own approvals"
    );
    Ok(())
}

/// Who it acts as: the agent `--as` names, its key in `--keyring`'s.
fn caller(args: &Args) -> anyhow::Result<Caller> {
    Ok(Caller {
        agent: args.caller.clone().context(Usage)?,
        keyring: match &args.keyring {
            Some(dir) => link_sandbox_binding::Keyring::at(dir),
            None => link_sandbox_binding::Keyring::here(),
        },
    })
}

/// The machine's address, on the address driver, posted to as the agent.
fn address(args: &Args) -> anyhow::Result<Option<Address>> {
    match &args.address {
        Some(socket) => Ok(Some(Address {
            socket: socket.clone(),
            caller: caller(args)?,
        })),
        None => Ok(None),
    }
}

/// The runner's driver: the agent's bridge's way in, and each
/// teammate's; woken by the calendar with `--driver cron`, by the
/// machine with `--driver address`.
fn driver(args: &Args) -> anyhow::Result<Arc<dyn Driver>> {
    let way_in = args.way_in.clone().context(Usage)?;
    args.caps.timeout.context(Usage)?;
    let caller = caller(args)?;
    let way = |socket: &PathBuf| WayIn {
        socket: socket.clone(),
        caller: caller.clone(),
    };
    let ways: Arc<dyn Driver> = Arc::new(Ways {
        own: way(&way_in),
        teammates: args
            .ways
            .iter()
            .map(|(agent, socket)| (agent.clone(), way(socket)))
            .collect(),
    });
    Ok(match (args.driver, address(args)?) {
        (Wakes::Cron, _) => Arc::new(Cron(ways)),
        (Wakes::Address, Some(address)) => Arc::new(Addressed(ways, address)),
        _ => ways,
    })
}

/// `cron install`: the machine's calendar starts `run --driver cron`
/// with `flags` once a minute, as `label`, its output in `cron.log` of
/// the state; `cron uninstall --label <name>` stops it.
fn cron_install(label: String, flags: Flags) -> anyhow::Result<()> {
    let calendar = Calendar::of_machine();
    let args = args(&flags)?;
    set_zone(&args.zone)?;
    runs_with_store(&args)?;
    driver(&args)?;
    anyhow::ensure!(
        args.driver == Wakes::Service,
        "cron install starts 'run --driver cron' itself"
    );
    // Cron starts it from the user's home.
    let paths = [
        &args.state,
        args.way_in.as_ref().unwrap_or(&args.state),
        args.keyring.as_ref().unwrap_or(&args.state),
    ];
    for path in paths.into_iter().chain(args.ways.values()) {
        anyhow::ensure!(
            path.is_absolute(),
            "{} isn't an absolute path: the calendar starts the runner from your home",
            path.display()
        );
    }
    store(&args)?;
    let program = link_secretive::process::program().context("finding lnk-scheduler-tool")?;
    let mut argv = vec![program.display().to_string()];
    argv.extend(
        cli::SchedulerToolRunArgs {
            agents: None,
            flags: Flags {
                driver: Some(FlagsDriver::Cron),
                ..flags
            },
        }
        .argv(),
    );
    calendar.install(&label, &argv, &args.state.join("cron.log"))
}

/// Set once a SIGTERM asks this runner to end.
static ASKED_TO_END: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

extern "C" fn asked_to_end(_: libc::c_int) {
    ASKED_TO_END.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Whether a runner for good is still wanted, as asked now: it ends once
/// a SIGTERM asks it to (its agent's bridge stopping it), or once the
/// process that started it is gone (that bridge killed, and this left
/// behind), so none outlives its agent and the next bridge's is the only
/// one. Either way in order: its firings ended, its mark on the store let
/// go ([`run_while`]).
fn wanted() -> impl Fn() -> bool {
    // SAFETY: the handler only stores to an atomic.
    unsafe {
        libc::signal(
            libc::SIGTERM,
            asked_to_end as extern "C" fn(libc::c_int) as libc::sighandler_t,
        )
    };
    let parent = std::os::unix::process::parent_id();
    move || {
        std::os::unix::process::parent_id() == parent
            && !ASKED_TO_END.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// An agent's runner in [`run_many`]: told to stop, and its thread.
struct Running {
    keep: Arc<std::sync::atomic::AtomicBool>,
    thread: std::thread::JoinHandle<()>,
    args: Arc<Args>,
    store: Store,
    /// Its schedules as it took them up ([`definitions_mark`]).
    definitions: Option<String>,
    /// Why some aren't taken up yet, where they aren't.
    owing: Option<Owing>,
}

impl Running {
    /// Takes up its schedules as `flags` name them, where they changed: the
    /// ones that changed alone, while the rest, and any firing, go on. Those
    /// that can't be taken up are owed, and tried again as a runner that
    /// didn't start is, `spell` saying it's down until they are.
    fn take_up(&mut self, flags: &Flags, spell: &mut Spell) {
        let definitions = definitions_mark(flags);
        // Before they're taken up, so a firing that ends meanwhile counts.
        let ended = self.store.firings_ended();
        let now = std::time::Instant::now();
        let due = match &self.owing {
            // Another runner's firing may be the one that ended.
            Some(Owing::Firing { .. }) => true,
            Some(owing) => owing.due(ended, now),
            None => false,
        };
        if definitions == self.definitions && !due {
            return;
        }
        self.definitions = definitions;
        let failed = match self.owing.take() {
            Some(Owing::Failed(retry)) => Some(retry),
            _ => None,
        };
        self.owing = match project(&self.args, &self.store) {
            Ok(whole) => {
                if failed.is_some() {
                    spell.started(link_scheduler_tool::now());
                }
                (!whole).then_some(Owing::Firing { ended })
            }
            Err(err) => {
                link_scheduler_tool::warn_why(
                    sentence!(
                        "The changed schedules in {} aren't taken up, so those before them run.",
                        link_format::Path::new(&self.args.state)
                    ),
                    &err,
                );
                spell.failed(link_scheduler_tool::now());
                Some(Owing::Failed(Retry::after(failed.as_ref(), now)))
            }
        };
    }

    /// Whether what it's still owed may be taken up now.
    fn owed(&self) -> bool {
        let ended = self.store.firings_ended();
        let now = std::time::Instant::now();
        self.owing
            .as_ref()
            .is_some_and(|owing| owing.due(ended, now))
    }
}

/// What tells whether the schedules `flags` names (`--definitions`)
/// changed: the file's digest, or why it can't be read; none without one.
fn definitions_mark(flags: &Flags) -> Option<String> {
    let path = flags.definitions.as_ref()?;
    Some(match std::fs::read(path) {
        Ok(bytes) => link_digest::sha256(&bytes),
        Err(err) => err.to_string(),
    })
}

/// Starts the runner of the agent `flags` say, in time zone `zone`.
fn start(flags: &Flags, zone: &str) -> anyhow::Result<Running> {
    use std::sync::atomic::{AtomicBool, Ordering};
    // Read before they're taken up, so a change meanwhile is seen after.
    let definitions = definitions_mark(flags);
    let args = args(flags)?;
    anyhow::ensure!(
        args.zone == zone,
        "its zone, {}, isn't this runner's, {}",
        link_format::clean(&args.zone),
        link_format::clean(zone)
    );
    anyhow::ensure!(
        args.driver == Wakes::Service,
        "a runner with --driver {} is woken, never run for good",
        match args.driver {
            Wakes::Cron => "cron",
            _ => "address",
        }
    );
    runs_with_store(&args)?;
    let driver = driver(&args)?;
    let store = store(&args)?;
    let mark = store.runner()?;
    let ended = store.firings_ended();
    let owing = (!project(&args, &store)?).then_some(Owing::Firing { ended });
    let keep = Arc::new(AtomicBool::new(true));
    let args = Arc::new(args);
    let (kept, its, jobs) = (keep.clone(), args.clone(), store.clone());
    let thread = std::thread::spawn(move || {
        let _mark = mark;
        let keep = || kept.load(Ordering::Relaxed);
        if let Err(err) = run_while(&jobs, driver, &its.caps, &keep) {
            link_scheduler_tool::warn_why(
                sentence!(
                    "The scheduler of {} stopped.",
                    link_format::Path::new(&its.state)
                ),
                &err,
            );
        }
    });
    Ok(Running {
        keep,
        thread,
        args,
        store,
        definitions,
        owing,
    })
}

/// `run --agents <file> --time-zone <zone>`: one runner for many agents, all
/// in time zone `zone`, each listed in `file` ([`link_scheduler_tool_contract::listed::Listed`]) by the flags
/// `run` takes for it alone. The file, and each agent's schedules, are read
/// again whenever they change ([`Changes`]), and once in a while in case a
/// change went unseen:
/// an agent added starts, and one gone, or listed with other flags,
/// stops once its firings have ended ([`run_while`]), so none is fired
/// twice. One whose schedules changed takes them up as it runs, and one that didn't start, or stopped by itself, is tried again, a second
/// later and then ever less often. It ends once the file lists none and
/// every agent's ended, or, the same way, once the process that started
/// it is gone.
#[expect(clippy::disallowed_methods, reason = "the scheduler's own period")]
fn run_many(file: &std::path::Path, zone: &str) -> anyhow::Result<()> {
    use std::collections::{BTreeMap, BTreeSet};

    use link_scheduler_tool::changes::Changes;
    use std::sync::atomic::Ordering;
    // Each agent by its flags as the line spells them: a key, never read
    // back.
    let mut running: BTreeMap<Vec<String>, Running> = Default::default();
    let mut retries: BTreeMap<Vec<String>, Retry> = Default::default();
    let mut stopping: Vec<std::thread::JoinHandle<()>> = Vec::new();
    let mut spells: BTreeMap<Vec<String>, Spell> = Default::default();
    let mut said = None;
    let mut read: Option<BTreeMap<Vec<String>, Flags>> = None;
    let mut last: Option<Vec<Flags>> = None;
    // Asked to end, or its bridge gone (killed, and this left behind):
    // none listed, so the runner the next bridge starts is the only one.
    let wanted = wanted();
    // The folders the list and the agents' schedules are in, and what
    // changed in them since they were last read.
    let mut watched: BTreeSet<PathBuf> = Default::default();
    let mut changes = Changes::of([]);
    let mut looked: Option<std::time::Instant> = None;
    loop {
        let folders: BTreeSet<PathBuf> = std::iter::once(file)
            .chain(
                read.iter()
                    .flat_map(BTreeMap::values)
                    .filter_map(|flags| flags.definitions.as_deref()),
            )
            .filter_map(|path| path.parent().map(PathBuf::from))
            .collect();
        // Watched before they're read, so no change falls between.
        if folders != watched {
            changes = Changes::of(folders.iter().map(PathBuf::as_path));
            watched = folders;
            looked = None;
        }
        let at_most =
            std::time::Duration::from_secs(link_scheduler_tool::limits().look_at_most_secs);
        let look = changes.seen()
            || !changes.watched()
            || looked.is_none_or(|looked| looked.elapsed() >= at_most);
        if look {
            looked = Some(std::time::Instant::now());
        }
        let listed: Option<Vec<Flags>> = match look.then(|| std::fs::read(file)) {
            _ if !wanted() => Some(Vec::new()),
            None => None,
            // One being written is read at the next look.
            Some(Ok(bytes)) => link_files::saved::parse_json::<
                link_scheduler_tool_contract::listed::Listed,
            >(&bytes)
            .ok()
            .map(|listed| listed.agents),
            Some(Err(err)) if err.kind() == std::io::ErrorKind::NotFound => Some(Vec::new()),
            Some(Err(err)) => {
                return Err(err).with_context(|| format!("reading {}", file.display()));
            }
        };
        if let Some(listed) = listed.filter(|listed| last.as_ref() != Some(listed)) {
            // Each runner by its run line, as the contract writes it.
            let agents: BTreeMap<Vec<String>, Flags> = listed
                .iter()
                .map(|flags| {
                    let run = cli::SchedulerToolRunArgs {
                        agents: None,
                        flags: flags.clone(),
                    };
                    (run.argv(), flags.clone())
                })
                .collect();
            retries.retain(|key, _| agents.contains_key(key));
            spells.retain(|key, _| agents.contains_key(key));
            read = Some(agents);
            last = Some(listed);
        }
        let agents = read.iter().flatten();
        let gone: Vec<Vec<String>> = running
            .iter()
            .filter(|(key, _)| {
                read.as_ref()
                    .is_none_or(|agents| !agents.contains_key(*key))
            })
            .map(|(key, _)| key.clone())
            .collect();
        for key in gone {
            if let Some(agent) = running.remove(&key) {
                agent.keep.store(false, Ordering::Relaxed);
                stopping.push(agent.thread);
            }
        }
        let now = std::time::Instant::now();
        for (key, flags) in agents {
            let spell = spells.entry(key.clone()).or_default();
            if let Some(agent) = running.get_mut(key) {
                if !agent.thread.is_finished() {
                    if look || agent.owed() {
                        agent.take_up(flags, spell);
                    }
                    continue;
                }
                running.remove(key);
                spell.failed(link_scheduler_tool::now());
            }
            if retries.get(key).is_some_and(|retry| now < retry.at) {
                continue;
            }
            // Counted from its start, so one that stops at once
            // waits as one that didn't start does.
            let retry = Retry::after(retries.get(key), now);
            // One that can't run is said, and the rest run.
            match start(flags, zone) {
                Ok(agent) => {
                    spell.started(link_scheduler_tool::now());
                    running.insert(key.clone(), agent);
                }
                Err(err) => {
                    spell.failed(link_scheduler_tool::now());
                    link_scheduler_tool::warn_why(
                        sentence!("An agent's scheduler isn't run."),
                        &err,
                    );
                }
            }
            retries.insert(key.clone(), retry);
        }
        stopping.retain(|thread| !thread.is_finished());
        say(file, read.iter().flatten(), &spells, &mut said);
        let none = read.as_ref().is_some_and(BTreeMap::is_empty);
        if none && running.is_empty() && stopping.is_empty() {
            return Ok(());
        }
        std::thread::sleep(link_scheduler_tool::limits().look_every());
    }
}

/// Says beside the list `file` how each of `agents` runs, as `spells` has
/// it, where that isn't what was `said` last: whoever listed them tells
/// their owners. One it can't say is tried at the next look.
fn say<'a>(
    file: &std::path::Path,
    agents: impl Iterator<Item = (&'a Vec<String>, &'a Flags)>,
    spells: &std::collections::BTreeMap<Vec<String>, Spell>,
    said: &mut Option<Health>,
) {
    let now = link_scheduler_tool::now();
    let health = Health {
        agents: agents
            .filter_map(|(key, flags)| {
                Some(AgentHealth {
                    state: flags.state.clone()?,
                    runs: spells.get(key)?.runs(now)?,
                })
            })
            .collect(),
    };
    // The list's folder gone (its home deleted): nothing made again.
    if said.as_ref() == Some(&health) || !file.parent().is_some_and(std::path::Path::is_dir) {
        return;
    }
    let wrote = link_files::saved::print_json(&health)
        .and_then(|bytes| Ok(link_files::write_private(&health::beside(file), &bytes)?));
    match wrote {
        Ok(()) => *said = Some(health),
        Err(err) => link_scheduler_tool::warn_why(
            sentence!("How its agents' schedules run isn't said."),
            &err,
        ),
    }
}

/// A failure as a report: a usage error says where to read the usage,
/// anything else keeps its words.
fn failed(err: anyhow::Error) -> Report {
    if err.is::<Usage>() {
        return Report::usage("lnk-scheduler-tool");
    }
    let program = Product::new("lnk-scheduler-tool");
    Report::error(sentence!("{} stopped.", program))
        .why(Prose::from(Sentence::adopt(&format!("{err:#}"))))
        .next(cmd!("lnk agent list"), phrase!("see which agents run"))
        .cause(err)
}

fn try_main(_out: &mut Out) -> anyhow::Result<Done> {
    // Its warnings are log lines: it runs with no one to read them.
    link_format::daemon::logs();
    let ended: anyhow::Result<()> = match cli::parse().command.command {
        Command::SchedulerToolServe(cli::SchedulerToolServeArgs { flags }) => {
            // Link says the agent's floor, from its spec and its teams.
            let floor = match flags.floor.context("serve takes the agent's --floor")? {
                cli::FlagsFloor::Owner => link_connection_contract::access::Standing::Owner,
                cli::FlagsFloor::Member => link_connection_contract::access::Standing::Member,
            };
            let args = args(&flags)?;
            set_zone(&args.zone)?;
            anyhow::ensure!(args.driver != Wakes::Cron, "--driver cron is the runner's");
            let tool = mcp::Tool {
                store: store(&args)?,
                caps: args.caps,
                address: address(&args)?,
                teams: args.teams,
                floor,
                connections: flags.connection.clone(),
                wait: flags.wait.map_or_else(
                    || link_scheduler_tool::limits().send_wait(),
                    |wait| wait.get(),
                ),
            };
            mcp::serve(
                &tool,
                std::io::stdin().lock(),
                link_format::streams::protocol(),
            )
        }
        Command::SchedulerToolRun(cli::SchedulerToolRunArgs {
            agents: Some(file),
            flags,
        }) => {
            // Its check hook holds `--agents` to `--time-zone`; nothing
            // else is taken with it.
            anyhow::ensure!(
                flags
                    == Flags {
                        time_zone: flags.time_zone.clone(),
                        ..Flags::default()
                    },
                Usage
            );
            let zone = flags.time_zone.context(Usage)?;
            set_zone(&zone)?;
            run_many(&file, &zone)
        }
        Command::SchedulerToolRun(cli::SchedulerToolRunArgs {
            agents: None,
            flags,
        }) => {
            let args = args(&flags)?;
            set_zone(&args.zone)?;
            runs_with_store(&args)?;
            let driver = driver(&args)?;
            let store = store(&args)?;
            let _runner = store.runner()?;
            project(&args, &store)?;
            match driver.resident() {
                // For good, while what started it is there.
                true => run_while(&store, driver, &args.caps, &wanted()),
                false => run(&store, driver, &args.caps),
            }
        }
        Command::CronInstall(cli::CronInstallArgs { label, flags }) => cron_install(label, flags),
        Command::CronUninstall(cli::CronUninstallArgs { label }) => {
            Calendar::of_machine().remove(&label)
        }
        Command::SchedulerToolDelete(cli::SchedulerToolDeleteArgs { r#as, chat, state }) => {
            let folder = machines()?;
            let approvals =
                Approvals::of(|name| (name == STORE_VAR).then(|| folder.clone()), &r#as)?;
            let store = Store::new(&state)?.with_approvals(approvals);
            use std::io::Write;
            let mut out = link_format::streams::protocol();
            for id in link_scheduler_tool::chats::unshare(&store, &chat)? {
                writeln!(out, "{id}")?;
            }
            Ok(())
        }
        // Nothing to install: this program is the scheduler.
        Command::SchedulerToolInstall(_) => Ok(()),
        // A model's calls, made over MCP through serve: no command line
        // reads them.
        Command::SchedulerToolMessage(_)
        | Command::SchedulerToolTask(_)
        | Command::SchedulerToolSchedule(_)
        | Command::SchedulerToolSend(_)
        | Command::SchedulerToolCompact(_)
        | Command::JobList(_)
        | Command::JobShow(_)
        | Command::JobStop(_)
        | Command::ScheduledJobList(_)
        | Command::ScheduledJobDelete(_) => Err(anyhow::anyhow!(
            "the scheduler's calls are a model's, made through serve"
        )),
    };
    ended?;
    Ok(Done::shown())
}

#[cfg(test)]
link_test_kit::program!(unit);
