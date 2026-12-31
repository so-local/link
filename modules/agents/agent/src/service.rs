//! Running an agent's harness in the background (`link_service`:
//! a launchd LaunchAgent on macOS, a systemd user service on Linux). An
//! agent runs one harness at a time, so it has one service, whatever the
//! harness, named by the agent's ID (`settings::key_of`), which no other
//! owner's agent shares. Each function takes the agent's name.

use link_format::WithinExt;
use std::path::Path;

use link_service as service;

pub mod held;

pub use link_service::{Job, open_log, start_path, unload_other, uptime};

/// How many of [`spawn_logged`]'s streams are still being copied.
static COPYING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// An agent's log, open for a start in a terminal: its file, and the
/// agent's ID, which a line its harness wrote names when it names none.
pub struct Log {
    pub file: std::fs::File,
    pub agent: Option<String>,
}

/// `command`, a harness started in a terminal, spawned with its output
/// shown there and logged to `log` as it comes, a record a line
/// ([`link_format::log::relay`]): `lnk agent log show` reads it as a
/// service's. Each stream is copied until it ends ([`copied`]).
pub fn spawn_logged(
    command: &mut std::process::Command,
    log: &Log,
) -> std::io::Result<std::process::Child> {
    use link_format::streams::{Stream, passed};
    use std::process::Stdio;
    fn copy(
        from: impl std::io::Read,
        stream: Stream,
        mut log: std::fs::File,
        agent: Option<String>,
    ) {
        link_format::log::relay(
            from,
            &mut passed(stream),
            &link_format::log::styled(stream),
            &mut log,
            agent.as_deref(),
        );
        COPYING.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
    let (out_log, err_log) = (log.file.try_clone()?, log.file.try_clone()?);
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(out) = child.stdout.take() {
        COPYING.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let agent = log.agent.clone();
        std::thread::spawn(move || copy(out, Stream::Out, out_log, agent));
    }
    if let Some(err) = child.stderr.take() {
        COPYING.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let agent = log.agent.clone();
        std::thread::spawn(move || copy(err, Stream::Err, err_log, agent));
    }
    Ok(child)
}

/// Waits, at most `within`, for what [`spawn_logged`]'s harnesses wrote
/// to be shown and logged: a harness's last lines, once it ended. A
/// program it left running that holds its output isn't waited for.
#[expect(
    clippy::disallowed_methods,
    reason = "polls copies in flight until done"
)]
pub fn copied(within: std::time::Duration) {
    let until = std::time::Instant::now() + within;
    while COPYING.load(std::sync::atomic::Ordering::SeqCst) > 0 && std::time::Instant::now() < until
    {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Agent `agent`'s launchd label, by its ID.
pub fn label(agent: &str) -> String {
    format!("link.agent.{}", crate::settings::key_of(agent))
}

/// Agent `agent`'s systemd unit, by its ID.
pub fn unit_name(agent: &str) -> String {
    format!("lnk-agent-{}.service", crate::settings::key_of(agent))
}

/// The launchd label of the service carrying agent `agent`'s connections
/// for a harness that speaks none (`lnk agent bridge`), by its ID.
pub fn bridge_label(agent: &str) -> String {
    format!("link.bridge.{}", crate::settings::key_of(agent))
}

/// Its systemd unit.
pub fn bridge_unit(agent: &str) -> String {
    format!("lnk-bridge-{}.service", crate::settings::key_of(agent))
}

/// Its systemd unit starting it again each time its user's systemd
/// starts ([`link_service::start_at_boot`]).
pub fn boot_unit(agent: &str) -> String {
    format!("lnk-boot-{}.service", crate::settings::key_of(agent))
}

/// What [`boot_unit`] runs: `lnk agent start` of agent `agent`, by its
/// ID, its output in its log, `job`'s. A need nobody
/// answered refuses the start, which `lnk agent show` says. A boot
/// clears the runtime folder, and with it the sockets and files its
/// start made beside its service (its sandbox's network, its `/etc`
/// files), which its service alone doesn't make again.
fn boot_job(agent: &str, job: &Job) -> anyhow::Result<Job> {
    Ok(Job {
        argv: start_argv(agent),
        env: link_service::handed_env(),
        workdir: link_files::home_dir(),
        log: job.log.clone(),
    })
}

/// `lnk agent start` of agent `agent`, by its ID, where nobody is there
/// to answer: it answers nothing (no `--yes`), so what its harness asks for
/// that nobody answered refuses it.
fn start_argv(agent: &str) -> Vec<String> {
    let target = match crate::settings::Settings::load_without_keys(agent)
        .ok()
        .and_then(|settings| settings.agent_id().map(str::to_string))
    {
        Some(id) => format!("{}:{id}", crate::settings::ids::KIND),
        None => agent.to_string(),
    };
    let lnk = link_core::lnk()
        .get_program()
        .to_string_lossy()
        .into_owned();
    vec![
        lnk,
        "agent".into(),
        "start".into(),
        "--agent".into(),
        target,
    ]
}

/// Starts agent `agent` anew from its own bridge, which that start stops:
/// by the unit a boot starts it with, where systemd runs it, else in a
/// session of its own.
pub fn start_anew(agent: &str) -> anyhow::Result<()> {
    let unit = boot_unit(agent);
    if service::unit_path_of(&unit).exists()
        && service::systemctl(&["restart", "--no-block", &unit]).is_ok()
    {
        return Ok(());
    }
    let log = link_files::layout::AgentData::Logs
        .at(&link_files::installation_dir(), agent)
        .join("bridge.log");
    crate::bridges::spawn_detached(&start_argv(agent), &crate::settings::config_of(agent), &log)
}

/// Whether `service` (a launchd label or systemd unit) could be one of
/// Link's own: they all start `link.` or `lnk-`.
pub fn is_links(service: &str) -> bool {
    link_harness_contract::harness::is_links_service(service)
}

/// Installs agent `agent`'s service for `job` and (re)starts it, with
/// the service carrying its connections for `bridge`, if it has one.
pub fn start(agent: &str, job: &Job, bridge: Option<&Job>) -> anyhow::Result<()> {
    let (label, unit) = (label(agent), unit_name(agent));
    let (bridge_label, bridge_unit) = (bridge_label(agent), bridge_unit(agent));
    let mut services = vec![(label.as_str(), unit.as_str(), job)];
    if let Some(bridge) = bridge {
        services.push((bridge_label.as_str(), bridge_unit.as_str(), bridge));
    }
    // Enabled before the start, whose reload of systemd reads it too.
    service::start_at_boot(&boot_unit(agent), &boot_job(agent, job)?)?;
    service::start_all(&services)?;
    crate::unstarted::forget(agent);
    service::keep_after_logout("Your agent");
    Ok(())
}

/// Stops agent `agent`'s service and removes it, so it doesn't start at
/// login; and the service carrying its connections, if it has one. Every
/// step is done whatever another's error, each of which it returns. One
/// whose services can't be told is an error too ([`held::known`]).
pub fn stop(agent: &str) -> anyhow::Result<()> {
    held::known(agent)?;
    // Both, then systemd reloaded once for them.
    let stopped = stop_before_start(agent);
    let forgotten = service::forget_at_boot(&boot_unit(agent));
    service::reload();
    remove_calendar(agent);
    all([stopped, forgotten])
}

/// What several steps, each done whatever became of the others, came to:
/// one error saying each that failed.
fn all(steps: impl IntoIterator<Item = anyhow::Result<()>>) -> anyhow::Result<()> {
    let failed = steps.into_iter().filter_map(Result::err);
    let one = failed.reduce(|first, next| anyhow::anyhow!("{first:#}; {next:#}"));
    one.map_or(Ok(()), Err)
}

/// Has the service manager forget agent `agent`'s services, once
/// [`stop`]ped for good by its delete or move: none stays on its list of
/// failed services ([`service::forget`]).
pub fn forget(agent: &str) {
    service::forget(&[&unit_name(agent), &bridge_unit(agent), &boot_unit(agent)]);
}

/// Where a start that had the machine's calendar wake agent `agent`'s
/// scheduler (`[tool.scheduler] driver = "cron"`) keeps how to take it
/// away ([`Calendar`]).
pub fn calendar_record(agent: &str) -> std::path::PathBuf {
    crate::settings::config_of(agent).join("scheduler-cron.json")
}

/// How to take away the calendar entry waking an agent's scheduler:
/// `{"remove": ["<program>", "cron", "uninstall", "--label", "<label>"]}`,
/// naming its schema.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Calendar {
    pub remove: Vec<String>,
}

link_files::specification!(Calendar, include_str!("service/calendar.schema.toml"));

/// Each agent's scheduler calendar, which an upgrade converts.
pub(crate) fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Calendar>()
}

/// Keeps how to take away the calendar entry waking agent `agent`'s
/// scheduler: `remove`, its command line.
pub fn keep_calendar(agent: &str, remove: Vec<String>) -> anyhow::Result<()> {
    let record = calendar_record(agent);
    link_files::write_private(
        &record,
        &link_files::saved::print_json(&Calendar { remove })?,
    )
    .within(format!("writing {}", record.display()))
}

/// Takes away the calendar entry waking agent `agent`'s scheduler, if a
/// start made one ([`calendar_record`]); what fails is said, and the
/// record kept for the next stop.
pub fn remove_calendar(agent: &str) {
    if let Err(err) = take_calendar(agent) {
        scheduler_still_woken(&format!("{err:#}"));
    }
}

/// [`remove_calendar`], its failure an error and the record kept: a
/// delete stops on it before anything of the agent goes, never leaving
/// the calendar starting a runner for an agent that's gone.
pub fn take_calendar(agent: &str) -> anyhow::Result<()> {
    let record = calendar_record(agent);
    let reading = || format!("reading {}", record.display());
    let bytes = match std::fs::read(&record) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        read => read.within(reading())?,
    };
    let argv = match link_files::saved::parse_json::<Calendar>(&bytes) {
        Ok(calendar) => calendar.remove,
        // Damaged: the entry goes by its label, as the scheduler removes it.
        Err(err) => {
            let program = link_core::find_module("scheduler-tool")
                .ok_or(err)
                .within(reading())?;
            let label = crate::settings::key_of(agent);
            let remove = link_scheduler_tool_contract::cli::CronUninstallArgs { label };
            [vec![program.display().to_string()], remove.argv()].concat()
        }
    };
    anyhow::ensure!(
        !argv.is_empty(),
        "{} names no command to take its calendar entry away",
        record.display()
    );
    let output = link_secretive::process::command(&argv[0])
        .args(&argv[1..])
        .output()
        .within(format!("running {}", argv[0]))?;
    anyhow::ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    link_format::aside_unless_missing(&record, std::fs::remove_file(&record));
    Ok(())
}

/// Said when the calendar still wakes the scheduler.
fn scheduler_still_woken(why: &str) {
    link_format::aside(
        link_format::Report::warning(link_format::sentence!(
            "Your agent's scheduler is still woken by the calendar."
        ))
        .why(link_format::Sentence::adopt(why)),
    );
}

/// Said when a service of a harness's own is turned off for Link's.
fn turned_off(service: &str) {
    link_format::aside(link_format::Note(link_format::sentence!(
        "Turned off its own background service ({}); Link runs it now.",
        link_format::Foreign::new(service)
    )));
}

/// Agent `agent`'s service's file: its plist or unit.
pub fn file(agent: &str) -> std::path::PathBuf {
    match cfg!(target_os = "macos") {
        true => service::plist_path_of(&label(agent)),
        false => service::unit_path_of(&unit_name(agent)),
    }
}

/// Removes the record that keeps the agent keyed `key` in the shared
/// harness of folder `dir`, through that folder's handle and never a link
/// left in it; only one at least `aged` old, where that's given. Whether
/// it's gone.
pub fn leave_shared(dir: &std::path::Path, key: &str, aged: Option<std::time::Duration>) -> bool {
    let name = std::ffi::OsString::from(format!("{key}.json"));
    let removed = link_files::nofollow::Dir::open_unlinked(dir)
        .and_then(|dir| dir.folder(crate::settings::SHARED_RECORDS.as_ref()))
        .and_then(|records| {
            if let Some(aged) = aged {
                let at = records.open_entry(&name)?.metadata()?.modified()?;
                // One written since the clock was put back is new.
                if at.elapsed().unwrap_or_default() < aged {
                    return Ok(false);
                }
            }
            records.remove_file(&name).map(|()| true)
        });
    match removed {
        Ok(gone) => gone,
        Err(err) => {
            let gone = err.kind() == std::io::ErrorKind::NotFound;
            link_format::aside_unless_missing(&dir.join(name), Err(err));
            gone
        }
    }
}

/// [`stop`], before a [`start`], which reloads systemd once for both.
/// A stop of one that ran is timed ([`crate::times`]). An agent its
/// owner's shared harness serves leaves it: it serves the rest without
/// it; and this machine's one bridge stops carrying it. A bridge that
/// can't be stopped never keeps the agent itself running.
pub fn stop_before_start(agent: &str) -> anyhow::Result<()> {
    let stopping = crate::times::Stopping::begin(main_pids(agent));
    if let Ok(owner) = crate::settings::owner_of(agent) {
        let key = crate::settings::key_of(agent);
        leave_shared(&crate::settings::shared_harness_of(&owner), &key, None);
    }
    // This machine's one bridge, where it carries it, lets it go.
    crate::bridges::leave(agent);
    let bridge = match bridge_installed(agent) {
        true => service::stop_before_start(&bridge_label(agent), &bridge_unit(agent)),
        false => Ok(()),
    };
    let own = service::stop_before_start(&label(agent), &unit_name(agent));
    all([own, bridge])?;
    // Its own bridge may have marked it asleep until it was stopped.
    crate::idle::forget(&crate::settings::key_of(agent));
    stopping.stopped(agent);
    Ok(())
}

fn bridge_installed(agent: &str) -> bool {
    match cfg!(target_os = "macos") {
        true => service::plist_path_of(&bridge_label(agent)).exists(),
        false => service::unit_path_of(&bridge_unit(agent)).exists(),
    }
}

/// Whether the service carrying agent `agent`'s connections alone runs:
/// awake or asleep, the agent's port may be held by it.
pub fn bridge_running(agent: &str) -> bool {
    service::running(&bridge_label(agent), &bridge_unit(agent))
}

/// Stops the service carrying agent `agent`'s connections, if it has one.
pub fn stop_bridge(agent: &str) -> anyhow::Result<()> {
    if bridge_installed(agent) {
        service::stop(&bridge_label(agent), &bridge_unit(agent))?;
    }
    Ok(())
}

/// Held while agent `agent` runs in the foreground (`lnk agent start
/// --foreground`), so other commands can tell it's running.
pub fn foreground_lock(agent: &str) -> anyhow::Result<std::fs::File> {
    link_files::try_installation_dir()?;
    let path = foreground(agent)?;
    if let Some(dir) = path.parent() {
        link_files::create_private_dir(dir)?;
    }
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    lock.try_lock()
        .map_err(|_| anyhow::anyhow!("your agent is already running in another terminal"))?;
    foreground_child(&lock, None);
    Ok(lock)
}

/// Says in `lock`, the [`foreground_lock`] this process holds, that it
/// runs `child`, if any: this process's number, for `lnk agent list
/// --json` (`processes`), then the child's and when it started, for a stop
/// to find once this process was killed and holds the lock no more.
pub fn foreground_child(lock: &std::fs::File, child: Option<u32>) {
    let started = child.and_then(|child| Some((child, service::started(child)?)));
    let said = match started {
        Some((child, start)) => format!("{}\n{child} {start}\n", std::process::id()),
        None => format!("{}\n", std::process::id()),
    };
    let wrote = lock
        .set_len(0)
        .and_then(|()| std::os::unix::fs::FileExt::write_all_at(lock, said.as_bytes(), 0));
    link_format::Reported::reported(wrote, "write the processes into the foreground lock");
}

/// The process the foreground lock at `lock` names as its holder's.
fn foreground_owner(lock: &Path) -> Option<u32> {
    let said = std::fs::read_to_string(lock).ok()?;
    said.lines().next()?.trim().parse().ok()
}

/// What a start of agent `agent` in a terminal still runs though the start
/// itself was killed, so its lock is free: its child and when it started.
fn foreground_left(agent: &str) -> Option<(u32, u64)> {
    let lock = foreground(agent).ok().filter(|lock| !locked(lock))?;
    let said = std::fs::read_to_string(lock).ok()?;
    let (child, start) = said.lines().nth(1)?.split_once(' ')?;
    let (child, start) = (child.parse().ok()?, start.parse().ok()?);
    // One that can't be looked at may run, so it's never passed over.
    let live = service::live(child, start).unwrap_or_else(|why| {
        link_format::daemon::warn!("looking at what {agent}'s terminal left: {why:#}");
        true
    });
    live.then_some((child, start))
}

/// Whether agent `agent` runs in the foreground somewhere
/// ([`foreground_lock`]), or what it ran there outlived a killed start.
pub fn foreground_running(agent: &str) -> bool {
    link_files::try_installation_dir().is_ok()
        && (foreground(agent).is_ok_and(|lock| locked(&lock)) || foreground_left(agent).is_some())
}

/// Where [`foreground_lock`] is: the lock of agent `agent`'s run in a
/// terminal, in the runtime folder ([`link_files::lock_path`]), holding
/// its process's ID.
fn foreground(agent: &str) -> anyhow::Result<std::path::PathBuf> {
    link_files::lock_path(&crate::settings::config_of(agent).join("foreground"))
}

/// Its service's and its connections' service's main processes, those
/// running.
fn main_pids(agent: &str) -> Vec<u32> {
    [
        status(agent).pid,
        service::status(&bridge_label(agent), &bridge_unit(agent)).pid,
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The lock every `lnk agent harness run` of agent `agent` shares while it
/// runs in the sandbox, which its start with none holds alone while it sets
/// aside what the sandbox left.
pub fn inside_lock(agent: &str) -> anyhow::Result<std::fs::File> {
    let path = link_files::lock_path(&crate::settings::config_of(agent).join("inside"))?;
    if let Some(dir) = path.parent() {
        link_files::create_private_dir(dir)?;
    }
    Ok(std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?)
}

/// The processes agent `agent` runs as: its service's and its connections'
/// service's main processes, or its start in a terminal; and, on Linux,
/// its service's own control group, which holds every process it
/// starts. As `lnk agent list --json` prints it: `{"pids", "group",
/// "groups"}`, its service's control group and each of its services'.
pub fn processes(agent: &str) -> serde_json::Value {
    processes_each(&[agent.to_string()]).remove(0)
}

/// [`processes`] of each of `agents`, their services and their connections'
/// asked at once ([`service::status_each`]).
pub fn processes_each(agents: &[String]) -> Vec<serde_json::Value> {
    let services: Vec<(String, String)> = agents
        .iter()
        .flat_map(|agent| {
            [
                (label(agent), unit_name(agent)),
                (bridge_label(agent), bridge_unit(agent)),
            ]
        })
        .collect();
    let statuses = service::status_each(&services);
    agents
        .iter()
        .zip(statuses.chunks(2))
        .map(|(agent, of)| processes_of(agent, of[0].pid, of.get(1).and_then(|s| s.pid)))
        .collect()
}

/// [`processes`] of `agent`, its service's main process `main` and its
/// connections' service's `bridge`: `groups` holds each one's own control
/// group, so what the bridge runs is measured with the agent.
fn processes_of(agent: &str, main: Option<u32>, bridge: Option<u32>) -> serde_json::Value {
    let mut pids: Vec<u32> = main.into_iter().chain(bridge).collect();
    if let Ok(lock) = foreground(agent)
        && link_files::try_installation_dir().is_ok()
        && locked(&lock)
    {
        pids.extend(foreground_owner(&lock));
    }
    let group = main.and_then(|pid| own_group(pid, &unit_name(agent)));
    let groups: Vec<String> = group
        .iter()
        .cloned()
        .chain(bridge.and_then(|pid| own_group(pid, &bridge_unit(agent))))
        .collect();
    serde_json::json!({"pids": pids, "group": group, "groups": groups})
}

/// The control group process `pid` is in, when it's `unit`'s own
/// (cgroup v2, Linux): `/sys/fs/cgroup/.../<unit>`.
fn own_group(pid: u32, unit: &str) -> Option<String> {
    let cgroup = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
    let path = cgroup.lines().find_map(|l| l.strip_prefix("0::"))?;
    let group = format!("/sys/fs/cgroup{path}");
    (path.ends_with(&format!("/{unit}")) && Path::new(&group).is_dir()).then_some(group)
}

/// Stops agent `agent` running in a terminal (`lnk agent start
/// --foreground`), as a SIGTERM to the process holding its lock, which
/// passes it on to its harness: false when none runs there. Waits for it
/// to let go of the lock and for that same owner to exit, as long as a
/// harness has to stop ([`crate::waits::HarnessWaits::stop`]). Where that
/// process was killed, what it left running is ended itself.
pub fn stop_foreground(agent: &str) -> anyhow::Result<bool> {
    if !foreground_running(agent) {
        return Ok(false);
    }
    let wait = crate::waits::HarnessWaits::get().stop();
    if let Some((child, start)) = foreground_left(agent) {
        service::Tree::from(child, start)?.end(&format!("{agent}'s killed start"), wait)?;
        return Ok(true);
    }
    let lock = foreground(agent)?;
    let pid = foreground_owner(&lock)
        .and_then(|pid| i32::try_from(pid).ok())
        .filter(|&pid| pid > 1)
        .within("its terminal's process isn't said: Ctrl-C there stops it")?;
    let start = service::started(pid as u32)
        .within("its terminal's process identity can't be read: Ctrl-C there stops it")?;
    // Timed as a service's stop is, until this owner has finished.
    let stopping = crate::times::Stopping::begin(Vec::new());
    #[cfg(unix)]
    // SAFETY: a signal to the one process, never a group.
    unsafe {
        libc::kill(pid, libc::SIGTERM)
    };
    wait_foreground(agent, &lock, || service::live(pid as u32, start), wait)?;
    stopping.ended(agent);
    Ok(true)
}

/// The run lock and the captured owner's exit are separate boundaries.
/// `wait` bounds both together; an observation failure never acknowledges
/// that the owner stopped.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a stopping agent until its lock and owner have ended"
)]
fn wait_foreground(
    agent: &str,
    lock: &Path,
    mut owner_live: impl FnMut() -> anyhow::Result<bool>,
    wait: std::time::Duration,
) -> anyhow::Result<()> {
    let start = std::time::Instant::now();
    loop {
        let running = locked(lock);
        let owner = owner_live()?;
        if !running && !owner {
            return Ok(());
        }
        anyhow::ensure!(
            start.elapsed() < wait,
            "{agent} in its terminal didn't stop: Ctrl-C there stops it"
        );
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

fn locked(path: &Path) -> bool {
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .is_ok_and(|lock| lock.try_lock().is_err())
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod foreground_tests;

/// Whether agent `agent` is asleep for being idle, its service stopped,
/// with the bridge there that starts it at its next message.
fn asleep(agent: &str) -> bool {
    let key = crate::settings::key_of(agent);
    crate::idle::asleep(&key) && (bridge_running(agent) || crate::bridges::carries(&key))
}

/// Whether agent `agent` runs, as its background service or in a
/// terminal, awake or asleep.
pub fn running_anywhere(agent: &str) -> bool {
    running(agent) || foreground_running(agent)
}

/// Whether agent `agent` runs anywhere or will by itself: its service
/// is installed, though its process crashed and waits to start again.
pub fn on_duty(agent: &str) -> bool {
    installed(agent) || running_anywhere(agent)
}

/// Whether each of `agents` runs, as [`running_anywhere`] says: their
/// services asked at once.
pub fn running_anywhere_each(agents: &[String]) -> Vec<bool> {
    let services: Vec<(String, String)> = agents
        .iter()
        .map(|agent| (label(agent), unit_name(agent)))
        .collect();
    service::running_each(&services)
        .into_iter()
        .zip(agents)
        .map(|(running, agent)| running || asleep(agent) || foreground_running(agent))
        .collect()
}

/// Whether each of `agents`' services runs, as [`running`] says: asked
/// at once.
pub fn running_each(agents: &[String]) -> Vec<bool> {
    let services: Vec<(String, String)> = agents
        .iter()
        .map(|agent| (label(agent), unit_name(agent)))
        .collect();
    service::running_each(&services)
        .into_iter()
        .zip(agents)
        .map(|(running, agent)| running || asleep(agent))
        .collect()
}

/// Agent `agent`'s service: whether it runs now, its process, its
/// restarts.
pub fn status(agent: &str) -> service::Status {
    service::status(&label(agent), &unit_name(agent))
}

/// Whether agent `agent` runs as its background service: its process
/// running, or asleep for being idle. One asleep is on duty as much as
/// one awake: a change restarts it, and a stop or a pause ends it.
pub fn running(agent: &str) -> bool {
    service::running(&label(agent), &unit_name(agent)) || asleep(agent)
}

/// Whether agent `agent`'s service is installed, whether or not its
/// process runs now: one that crashed and waits to start again runs none,
/// and comes back as it was last made.
pub fn installed(agent: &str) -> bool {
    service::managed() && file(agent).exists()
}

/// Stops and disables services a harness installed for itself (launchd
/// labels or systemd units), a launchd one's file kept in
/// `~/.lnk/safe/agents/stopped-services` at its path in the home folder
/// ([`crate::migrating::stopped_service`]), so it can be put back.
pub fn disable_foreign(services: &[String]) {
    for service in services {
        if cfg!(target_os = "macos") {
            let path = link_files::home_dir()
                .join("Library/LaunchAgents")
                .join(format!("{service}.plist"));
            if path.exists() {
                let _ =
                    service::launchctl(&["bootout", &format!("{}/{service}", service::domain())]);
                let home = link_files::home_dir();
                if let Some(kept) = link_files::Relative::within(&home, &path)
                    .and_then(|at| crate::migrating::stopped_service(&at).ok())
                {
                    if let Some(folder) = kept.parent() {
                        link_format::Reported::reported(
                            std::fs::create_dir_all(folder),
                            "make a folder",
                        );
                    }
                    link_format::Reported::reported(std::fs::rename(&path, kept), "move a file");
                }
                turned_off(service);
            }
        } else if service::managed()
            && link_secretive::process::command("systemctl")
                .args(["--user", "cat", service])
                .output()
                .is_ok_and(|o| o.status.success())
        {
            link_format::Reported::reported(
                service::systemctl(&["disable", "--now", service]),
                "disable the other service that runs the agent",
            );
            turned_off(service);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record that can't be read may be of an entry still there: only a
    /// missing one means none.
    #[test]
    fn an_unreadable_calendar_record_is_never_none() {
        let _config = crate::settings::tests::own_config();
        let agent = "torn-agent";
        take_calendar(agent).unwrap();
        let record = calendar_record(agent);
        std::fs::create_dir_all(record.parent().unwrap()).unwrap();
        std::fs::write(&record, "{broken").unwrap();
        let err = take_calendar(agent).unwrap_err();
        assert!(
            format!("{err:#}").contains("scheduler-cron.json"),
            "{err:#}"
        );
        assert!(record.exists());
    }

    /// A stop takes away the calendar entry a start made, by the command
    /// the start kept, and forgets it; one that fails is kept for the
    /// next stop; with none kept, nothing runs.
    #[test]
    fn a_stop_takes_the_calendar_away() {
        let _config = crate::settings::tests::own_config();
        let agent = "cron-agent";
        let record = calendar_record(agent);
        remove_calendar(agent);
        std::fs::create_dir_all(record.parent().unwrap()).unwrap();
        let removed = record.with_file_name("removed");
        let keep = |argv: &[&str]| {
            let remove = argv.iter().map(|a| a.to_string()).collect();
            keep_calendar(agent, remove).unwrap();
        };
        keep(&["/bin/sh", "-c", "exit 1"]);
        remove_calendar(agent);
        assert!(record.exists());
        let script = format!("echo cron uninstall >> {}", removed.display());
        keep(&["/bin/sh", "-c", &script]);
        remove_calendar(agent);
        assert!(!record.exists());
        remove_calendar(agent);
        assert_eq!(
            std::fs::read_to_string(&removed).unwrap(),
            "cron uninstall\n"
        );
    }

    /// A delete takes the calendar entry away or fails: a removal that
    /// fails is an error naming why, its record kept, so no runner keeps
    /// starting for an agent that's gone; one that works forgets it.
    #[test]
    fn a_failed_calendar_removal_is_an_error() {
        if !crate::settings::tests::own_config() {
            return;
        }
        let agent = "cron-deleted";
        let record = calendar_record(agent);
        std::fs::create_dir_all(record.parent().unwrap()).unwrap();
        take_calendar(agent).unwrap();
        let keep = |argv: &[&str]| {
            let remove = argv.iter().map(|a| a.to_string()).collect();
            keep_calendar(agent, remove).unwrap();
        };
        keep(&["/bin/sh", "-c", "echo crontab refused >&2; exit 1"]);
        let err = take_calendar(agent).unwrap_err().to_string();
        assert!(err.contains("crontab refused"), "{err}");
        assert!(record.exists());
        keep(&["/bin/sh", "-c", "exit 0"]);
        take_calendar(agent).unwrap();
        assert!(!record.exists());
    }

    /// A harness in a terminal writes its log as a service's does: what
    /// it printed, from this start, where `lnk agent log show` reads it.
    #[test]
    #[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
    fn a_terminals_harness_writes_its_log() {
        let root = link_test_kit::TempDir::new("logged");
        let path = root.path().join("logs/link.log");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "an earlier start\n").unwrap();
        let log = Log {
            file: open_log(&path).unwrap(),
            agent: Some("a1".into()),
        };
        let mut child = spawn_logged(
            std::process::Command::new("/bin/sh").args(["-c", "echo test-out; echo test-err >&2"]),
            &log,
        )
        .unwrap();
        assert!(child.wait().unwrap().success());
        copied(std::time::Duration::from_secs(10));
        let text = std::fs::read_to_string(&path).unwrap();
        let start: usize = std::fs::read_to_string(start_path(&path))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let this = &text[start..];
        assert!(
            this.contains("test-out") && this.contains("test-err"),
            "{text:?}"
        );
        assert!(!this.contains("an earlier start"), "{text:?}");
        // A record a line, each with its time and the agent's ID.
        for line in this.lines() {
            let line = link_format::log::Line::parse(line).unwrap();
            assert_eq!(line.agent.as_deref(), Some("a1"));
        }
    }

    #[test]
    fn links_services_are_known_by_their_prefix() {
        assert_eq!(unit_name("moltbot-2"), "lnk-agent-moltbot-2.service");
        // Never another agent's: no agent's unit starts `lnk-bridge-`.
        assert_eq!(bridge_unit("moltbot-2"), "lnk-bridge-moltbot-2.service");
        assert!(is_links(&bridge_label("main")));
        for links in [label("main"), unit_name("main"), "link.exit.gcp-1".into()] {
            assert!(is_links(&links), "{links}");
        }
        assert!(!is_links("ai.otter.gateway"));
        assert!(!is_links("heron-gateway.service"));
    }

    #[test]
    fn an_agents_plist_is_labelled_after_it() {
        let job = Job {
            argv: vec!["/bin/true".into()],
            env: Default::default(),
            workdir: "/".into(),
            log: "/tmp/h.log".into(),
        };
        let plist = link_service::plist(&label("main"), &job);
        assert!(plist.contains("<key>Label</key>\n\t<string>link.agent.main</string>"));
    }
}
