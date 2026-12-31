//! Background services, as `lnk`'s modules run them: a launchd
//! LaunchAgent on macOS, a systemd user service on native Linux. Either way it
//! survives closing the terminal, restarts if it dies, and starts at
//! login. A module names its own (`link.<...>` labels, `lnk-<...>.service`
//! units) and keeps what it runs; this is the part every one shares.
//! An explicitly configured Linux guest uses the same API with a durable
//! process guardian, without native login startup or a systemd dependency.

use std::{
    collections::BTreeMap,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use anyhow::{Context, bail};

use link_format::{Reported, aside};

mod absent;
mod folders;
use absent::{named, no_systemctl, no_user_systemd, unless_no_systemd};
pub use folders::forget_folders;
mod launchd;
use launchd::unload;
use logout::Lingering;
mod tree;
pub use tree::Tree;
pub(crate) use tree::processes;
mod given;
pub(crate) use given::{given_around, handed_on};
pub use given::{kept, places, setenv_args};
mod render;
pub use render::{handed_env, plist, unit, unit_once};
pub(crate) use render::{plist_for, unit_for};
mod states;
pub use states::{Status, running, running_each, status, status_each, uptime};
#[cfg(target_os = "linux")]
mod detached;
#[cfg(all(test, target_os = "linux"))]
mod detached_tests;
mod logout;
#[cfg(all(test, target_os = "linux"))]
mod native_tests;
#[cfg(all(test, target_os = "linux"))]
mod query_tests;
#[cfg(all(test, target_os = "linux"))]
mod stopping_tests;

/// What a service runs.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub argv: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub workdir: PathBuf,
    pub log: PathBuf,
}

/// Whether launchd or systemd is asked anything, and a model runtime
/// started: not with `LNK_SERVICES=off`, which tests set. A service's
/// name doesn't depend on `HOME`, so a test's agent would stop or
/// replace yours.
pub fn managed() -> bool {
    std::env::var("LNK_SERVICES").map_or(true, |v| v != "off" && v != "0")
}

/// Installs the service `label` (launchd) or `unit_name` (systemd) for
/// `job` and (re)starts it.
pub fn start(label: &str, unit_name: &str, job: &Job) -> anyhow::Result<()> {
    start_all(&[(label, unit_name, job)])
}

/// [`start`] for several services at once: on Linux, one reload of
/// systemd for all of them.
pub fn start_all(services: &[(&str, &str, &Job)]) -> anyhow::Result<()> {
    for (_, _, job) in services {
        check(job)?;
        open_log(&job.log)?;
    }
    #[cfg(target_os = "linux")]
    if let Some(driver) = crate::guest::selected()? {
        for (_, unit_name, job) in services {
            driver.validate(unit_name, job)?;
            write_file(&unit_path_of(unit_name), &unit(job))?;
            driver.start(unit_name, job, managed())?;
        }
        return Ok(());
    }
    if cfg!(target_os = "macos") {
        for (label, _, job) in services {
            start_launchd(label, job)?;
        }
        return Ok(());
    }
    start_systemd(services)
}

fn start_systemd(services: &[(&str, &str, &Job)]) -> anyhow::Result<()> {
    let units: Vec<&str> = services.iter().map(|(_, unit, _)| *unit).collect();
    let files: Vec<_> = units.iter().map(|name| unit_path_of(name)).collect();
    for ((_, _, job), file) in services.iter().zip(&files) {
        write_file(file, &unit(job))?;
    }
    if units.is_empty() || !managed() {
        return Ok(());
    }
    match register(&files, &units) {
        Ok(()) => {
            for unit in &units {
                forget_detached(unit, true).reported("stop the detached service");
            }
            Ok(())
        }
        Err(err) if no_user_systemd(&err) => start_detached(services),
        Err(err) => Err(err),
    }
}

/// Has `unit_name` run `job` once each time this user's systemd starts
/// (a boot, with lingering on, or a login), never now: what a start does
/// beside its service, which a boot clears (the runtime folder's sockets
/// and files), done again. Its file written and enabled, and read at
/// systemd's next reload, which [`start_all`] does. Nothing but its file
/// with [`managed`] off, and nothing on macOS, for a guest's driver, or
/// for a user with no systemd of their own.
pub fn start_at_boot(unit_name: &str, job: &Job) -> anyhow::Result<()> {
    if cfg!(target_os = "macos") {
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    if !matches!(crate::guest::selected(), Ok(None)) {
        return Ok(());
    }
    check(job)?;
    let file = unit_path_of(unit_name);
    write_file(&file, &unit_once(job))?;
    if !managed() {
        return Ok(());
    }
    match systemctl_args([
        OsStr::new("enable"),
        OsStr::new("--no-reload"),
        file.as_os_str(),
    ]) {
        Err(err) if no_user_systemd(&err) => Ok(()),
        enabled => enabled,
    }
}

/// Takes away what [`start_at_boot`] installed: disabled and its file
/// removed, never stopped, since what it runs may be what calls this.
/// systemd's reload is the caller's ([`reload`]).
pub fn forget_at_boot(unit_name: &str) -> anyhow::Result<()> {
    let file = unit_path_of(unit_name);
    if !file.exists() {
        return Ok(());
    }
    unless_no_systemd(systemctl(&["disable", "--no-reload", unit_name]))
        .reported("disable the service");
    remove(&file)
}

/// What systemd is asked to start `units` (their `files` written).
fn register(files: &[PathBuf], units: &[&str]) -> anyhow::Result<()> {
    systemctl_args(
        [OsStr::new("enable"), OsStr::new("--no-reload")]
            .into_iter()
            .chain(files.iter().map(|file| file.as_os_str())),
    )?;
    systemctl(&["daemon-reload"])?;
    systemctl(&[&["restart"], units].concat()).context("starting the service with systemd")
}

/// Runs each of `services` as a detached process of the user, as there's
/// no systemd user manager to ask (a unit file stays written for when
/// there is).
fn start_detached(services: &[(&str, &str, &Job)]) -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    for (_, unit, job) in services {
        detached::start(unit, job)?;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = services;
    Ok(())
}

/// Ends the detached process `unit_name` had, `wait`ing for it to end or
/// not, and keeps nothing of it. Nothing where it had none; an error
/// where it may still run.
fn forget_detached(unit_name: &str, wait: bool) -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    if managed() {
        detached::stop(unit_name, wait, true)?;
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (unit_name, wait);
    Ok(())
}

/// Whether `unit_name` is a detached process ([`start_detached`]).
fn detached_is(unit_name: &str) -> bool {
    #[cfg(target_os = "linux")]
    return detached::has(unit_name);
    #[cfg(not(target_os = "linux"))]
    return {
        let _ = unit_name;
        false
    };
}

/// Loads `label` for `job` into launchd, in place of what it had.
#[expect(
    clippy::disallowed_methods,
    reason = "launchd refuses a bootstrap for a moment after an unload: a pause, then once more"
)]
fn start_launchd(label: &str, job: &Job) -> anyhow::Result<()> {
    let path = plist_path_of(label);
    unload(label)?;
    write_file(&path, &plist(label, job))?;
    if !managed() {
        return Ok(());
    }
    let path = path.display().to_string();
    run(link_secretive::process::command("plutil").args(["-lint", &path]))
        .context("the service file lnk wrote is invalid")?;
    // A job that was just unloaded can still refuse a bootstrap for a
    // moment ("5: Input/output error"): once more after a pause.
    launchctl(&["bootstrap", &domain(), &path])
        .or_else(|_| {
            unload(label)?;
            std::thread::sleep(Duration::from_secs(2));
            launchctl(&["bootstrap", &domain(), &path])
        })
        .context("starting the service with launchd")
}

/// systemd stops a user's services when their last session ends, unless
/// lingering is on for the user: on a server reached over SSH, `what`
/// would stop at logout. Turns it on (systemd lets users do that for
/// themselves on most systems), and says what a logout does to `what`
/// here ([`logout::of`]). Nothing on macOS. Asked and said once a process
/// ([`first_time`]): a command starting a team's members says it once,
/// not once a member.
pub fn keep_after_logout(what: &str) {
    #[cfg(target_os = "linux")]
    if !matches!(crate::guest::selected(), Ok(None)) {
        return;
    }
    if cfg!(target_os = "macos") || !managed() || !first_time(&LINGER_ASKED) {
        return;
    }
    let lingering = match Path::new(logout::SYSTEMD_RUNS).exists() {
        true => linger(),
        false => Lingering::NoSystemd,
    };
    if let Some(logout) = logout::of(&logout::kernel(), lingering) {
        aside(logout::said(what, logout));
    }
}

/// Turns lingering on for this user, where it isn't.
fn linger() -> Lingering {
    let uid = uid();
    let on = || {
        link_secretive::process::command("loginctl")
            .args(["show-user", &uid, "--property=Linger", "--value"])
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "yes")
    };
    match on() {
        Err(why) => {
            // No logind to ask.
            link_format::daemon::debug!("couldn't ask loginctl about lingering: {why}");
            return Lingering::Unknown;
        }
        Ok(true) => return Lingering::AlreadyOn,
        Ok(false) => {}
    }
    let enabled = link_secretive::process::command("loginctl")
        .arg("enable-linger")
        .output();
    let refused = match &enabled {
        Ok(output) if output.status.success() => None,
        Ok(output) => Some(String::from_utf8_lossy(&output.stderr).trim().to_owned()),
        Err(why) => Some(why.to_string()),
    };
    if let Some(said) = refused.as_deref().filter(|said| !said.is_empty()) {
        // Said to the person as what it means, once.
        link_format::daemon::debug!("loginctl enable-linger: {}", bounded(said));
    }
    match refused.is_none() && on().unwrap_or(false) {
        true => Lingering::TurnedOn,
        false => Lingering::Refused {
            user: std::env::var("USER").unwrap_or(uid),
        },
    }
}

/// The last bytes of what a program said, for an error that carries it.
fn bounded(said: &str) -> String {
    String::from_utf8_lossy(link_format::said_tail(said.as_bytes())).into_owned()
}

/// Whether [`keep_after_logout`] has asked about lingering in this process.
static LINGER_ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether this is `asked`'s first time in this process, marking it asked.
fn first_time(asked: &std::sync::atomic::AtomicBool) -> bool {
    !asked.swap(true, std::sync::atomic::Ordering::Relaxed)
}

/// Refuses a job whose unit or plist could say more than it means: a
/// control character (a newline) in a systemd value starts a new
/// directive.
pub(crate) fn check(job: &Job) -> anyhow::Result<()> {
    let log = job.log.display().to_string();
    let workdir = job.workdir.display().to_string();
    let values = job
        .argv
        .iter()
        .chain(job.env.keys())
        .chain(job.env.values())
        .chain([&log, &workdir]);
    for value in values {
        if value.chars().any(char::is_control) {
            bail!("refusing to run {value:?}: it has a control character");
        }
    }
    Ok(())
}

/// Opens the log for a new start: a regular file, only the user's, in a
/// folder only the user's, which launchd or systemd (outside the sandbox)
/// then append the harness's output to, or a start in a terminal does
/// itself. Records where this start's lines begin (`lnk agent log show`).
pub fn open_log(path: &Path) -> anyhow::Result<std::fs::File> {
    if let Some(dir) = path.parent() {
        link_files::create_private_dir(dir)
            .with_context(|| format!("creating {}", dir.display()))?;
    }
    match path.symlink_metadata() {
        Ok(meta) if !meta.file_type().is_file() => {
            bail!("{} is not a regular file; remove it", path.display())
        }
        _ => {}
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    // Never through a link, even one made since the check above: the file
    // itself, whose permissions are then set through the handle.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let log = options
        .open(path)
        .with_context(|| format!("opening {}", path.display()))?;
    #[cfg(unix)]
    log.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
    let start = log.metadata()?.len();
    link_files::write_private(&start_path(path), start.to_string().as_bytes())?;
    Ok(log)
}

/// Where the byte offset of the last start's first line is kept, next to
/// the log (the harness can't write either).
pub fn start_path(log: &Path) -> PathBuf {
    log.with_extension("start")
}

/// Stops the service and removes it, so it doesn't start at login.
pub fn stop(label: &str, unit_name: &str) -> anyhow::Result<()> {
    stop_before_start(label, unit_name)?;
    reload();
    Ok(())
}

/// [`stop`], from the service's own process, by its file (a plist or a
/// unit, named for it): the file removed, so neither a restart nor the
/// next login runs it, and its stop not waited for, since it ends this
/// process. Best effort.
pub fn stop_from_within(file: &Path) {
    let Some(name) = file.file_name().and_then(|name| name.to_str()) else {
        return;
    };
    #[cfg(target_os = "linux")]
    match crate::guest::selected() {
        Ok(Some(driver)) => {
            if managed() {
                crate::guest::stop(&driver, name, false).reported("stop the service");
            }
            remove(file).reported("remove the service file");
            return;
        }
        Err(_) => return,
        Ok(None) => {}
    }
    if cfg!(target_os = "macos") {
        remove(file).reported("remove the service file");
        launchctl(&["bootout", &target_of(name.trim_end_matches(".plist"))])
            .reported("stop the service with launchd");
    } else {
        unless_no_systemd(systemctl(&["disable", "--no-reload", name]))
            .reported("disable the service with systemd");
        remove(file).reported("remove the service file");
        if detached_is(name) {
            forget_detached(name, false).reported("stop the detached service");
            return;
        }
        unless_no_systemd(systemctl(&["stop", "--no-block", name]))
            .reported("stop the service with systemd");
    }
}

/// Has systemd read the units again, after [`stop_before_start`]s with no
/// start to follow; nothing to do with launchd.
pub fn reload() {
    #[cfg(target_os = "linux")]
    if !matches!(crate::guest::selected(), Ok(None)) {
        return;
    }
    if !cfg!(target_os = "macos") {
        unless_no_systemd(systemctl(&["daemon-reload"]))
            .reported("have systemd read its units again");
    }
}

/// Has systemd forget the units `unit_names`, once [`stop`]ped for good
/// (their owner deleted or moved away): a unit that failed before stays
/// on systemd's list as "not-found failed" after its file goes, until
/// it's reset. Nothing to forget with launchd, or for a guest's driver,
/// which keeps no such list. Best effort: a unit systemd never failed
/// isn't on it.
pub fn forget(unit_names: &[&str]) {
    #[cfg(target_os = "linux")]
    if !matches!(crate::guest::selected(), Ok(None)) {
        return;
    }
    if !cfg!(target_os = "macos") {
        // One at a time: a unit systemd doesn't know refuses the call.
        for unit in unit_names {
            // A unit systemd never failed refuses the call.
            if let Err(why) = systemctl(&["reset-failed", unit]) {
                link_format::daemon::debug!("systemd had no failed {unit} to forget: {why:#}");
            }
        }
    }
}

/// [`stop`], leaving systemd's reload to the [`start`] or [`start_all`]
/// that follows (each reload reloads every unit).
pub fn stop_before_start(label: &str, unit_name: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    if let Some(driver) = crate::guest::selected()? {
        if managed() {
            crate::guest::stop(&driver, unit_name, true)?;
        }
        return remove(&unit_path_of(unit_name));
    }
    if cfg!(target_os = "macos") {
        unload(label)?;
        remove(&plist_path_of(label))
    } else {
        forget_detached(unit_name, true)?;
        disable(unit_name)?;
        remove(&unit_path_of(unit_name))
    }
}

/// Has systemd stop `unit_name` and start it no more. A refusal says only
/// that systemd doesn't have it as a start leaves it (never enabled, its
/// file gone), so what counts is whether it still runs.
fn disable(unit_name: &str) -> anyhow::Result<()> {
    let Err(refused) = systemctl(&["disable", "--no-reload", "--now", unit_name]) else {
        return Ok(());
    };
    link_format::daemon::debug!("systemd didn't disable {unit_name}: {refused:#}");
    // With no systemctl there's no systemd to run it.
    if no_systemctl(&refused) {
        return Ok(());
    }
    // Disabling one whose file is gone is refused before it's stopped. One
    // that won't end when asked is killed, as systemd does itself to one
    // past its time to stop, then stopped so nothing starts it again.
    let stopped = |state: &Option<String>| {
        matches!(state.as_deref(), Some("inactive" | "failed" | "unknown"))
    };
    let mut state = None;
    for tries in [
        &[&["stop", unit_name][..]][..],
        &[
            &["kill", "--signal=SIGKILL", unit_name],
            &["stop", unit_name],
        ],
    ] {
        for args in tries {
            if let Err(why) = systemctl(args) {
                link_format::daemon::debug!("systemd didn't {} {unit_name}: {why:#}", args[0]);
            }
        }
        state = states::stands(unit_name);
        if state.is_none() || stopped(&state) {
            break;
        }
    }
    match state.as_deref() {
        Some(_) if stopped(&state) => Ok(()),
        Some(_) => Err(refused.context(format!(
            "{unit_name} still runs: stop it with systemctl --user stop {unit_name}"
        ))),
        None if listens(&runtime_dir()) => {
            Err(refused.context(format!("systemd didn't say whether {unit_name} still runs")))
        }
        // No systemd of this user's runs, so nothing of it does.
        None => Ok(()),
    }
}

/// Stops a background service by its launchd label or systemd unit
/// (another program's, before its file is removed). Best effort.
pub fn unload_other(service: &str) {
    #[cfg(target_os = "linux")]
    match crate::guest::selected() {
        Ok(Some(driver)) => {
            if managed() {
                crate::guest::pause(&driver, service).reported("pause the service");
            }
            return;
        }
        Err(_) => return,
        Ok(None) => {}
    }
    if cfg!(target_os = "macos") {
        launchctl(&["bootout", &format!("{}/{service}", domain())])
            .reported("stop the service with launchd");
    } else if detached_is(service) {
        #[cfg(target_os = "linux")]
        detached::stop(service, true, false).reported("stop the detached service");
    } else {
        unless_no_systemd(systemctl(&["disable", "--now", service]))
            .reported("stop the service with systemd");
    }
}

/// Starts again a service of another program's whose file is back at
/// `path`, as [`unload_other`] stopped it. Best effort.
pub fn load_other(path: &Path) {
    #[cfg(target_os = "linux")]
    match crate::guest::selected() {
        Ok(Some(driver)) => {
            if managed()
                && let Some(unit) = path.file_name().and_then(|n| n.to_str())
            {
                crate::guest::resume(&driver, unit).reported("resume the service");
            }
            return;
        }
        Err(_) => return,
        Ok(None) => {}
    }
    if cfg!(target_os = "macos") {
        launchctl(&["bootstrap", &domain(), &path.display().to_string()])
            .reported("start the service with launchd");
    } else if let Some(unit) = path.file_name().and_then(|n| n.to_str()) {
        if detached_is(unit) {
            #[cfg(target_os = "linux")]
            detached::resume(unit).reported("resume the detached service");
        } else {
            unless_no_systemd(systemctl(&["enable", "--now", unit]))
                .reported("start the service with systemd");
        }
    }
}

/// Stops the service `label` (launchd) or `unit_name` (systemd) for now,
/// its file kept, so [`resume`] starts it again as it was: an agent
/// stopped for being idle.
pub fn pause(label: &str, unit_name: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    if let Some(driver) = crate::guest::selected()? {
        return if managed() {
            crate::guest::pause(&driver, unit_name)
        } else {
            Ok(())
        };
    }
    match cfg!(target_os = "macos") {
        true => {
            unload(label)?;
            Ok(())
        }
        false if detached_is(unit_name) => {
            #[cfg(target_os = "linux")]
            return detached::stop(unit_name, true, false);
            #[cfg(not(target_os = "linux"))]
            Ok(())
        }
        // Where there's no systemd, none of its units run.
        false => match systemctl(&["stop", unit_name]) {
            // Never ran detached, and no systemd here to have run it.
            Err(err) if no_systemctl(&err) => Ok(()),
            stopped => stopped,
        },
    }
}

/// Starts again a service [`pause`] stopped, from its file.
pub fn resume(label: &str, unit_name: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    if let Some(driver) = crate::guest::selected()? {
        return if managed() {
            crate::guest::resume(&driver, unit_name)
        } else {
            Ok(())
        };
    }
    match cfg!(target_os = "macos") {
        true => {
            let path = plist_path_of(label).display().to_string();
            launchctl(&["bootstrap", &domain(), &path])
                .or_else(|_| launchctl(&["kickstart", &target_of(label)]))
                .context("starting the service with launchd")
        }
        false if detached_is(unit_name) => {
            #[cfg(target_os = "linux")]
            return detached::resume(unit_name);
            #[cfg(not(target_os = "linux"))]
            Ok(())
        }
        false => systemctl(&["start", unit_name]),
    }
}

/// How long a service has to end once asked, before it's killed: by
/// launchd (each plist's `ExitTimeOut`), by systemd (each unit's
/// `TimeoutStopSec`), and by a detached one's stop. Longer than a sandbox's
/// proxy gives the program it runs, which it kills itself
/// (`link_sandbox_contract::constants::RUN_ENDS`), so no program is left
/// running by the kill of its proxy.
pub const ENDS: Duration = Duration::from_secs(45);

pub fn domain() -> String {
    format!("gui/{}", uid())
}

fn target_of(label: &str) -> String {
    format!("{}/{label}", domain())
}

fn uid() -> String {
    user_id().unwrap_or_else(|| "501".into())
}

/// This user's id (`id -u`), asked once per process.
pub fn user_id() -> Option<String> {
    static UID: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    UID.get_or_init(|| {
        link_secretive::process::command("id")
            .arg("-u")
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|uid| !uid.is_empty())
    })
    .clone()
}

pub fn plist_path_of(label: &str) -> PathBuf {
    link_files::home_dir().join(format!("Library/LaunchAgents/{label}.plist"))
}

pub fn unit_path_of(unit_name: &str) -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| link_files::home_dir().join(".config"))
        .join("systemd/user")
        .join(unit_name)
}

/// `launchctl args`; nothing with [`managed`] off.
pub fn launchctl(args: &[&str]) -> anyhow::Result<()> {
    if !managed() {
        return Ok(());
    }
    run(link_secretive::process::command("launchctl").args(args))
}

/// `systemctl --user args`; nothing with [`managed`] off. From a
/// service's environment, which may lack it, the user's bus is in
/// `/run/user/<uid>`.
pub fn systemctl(args: &[&str]) -> anyhow::Result<()> {
    systemctl_args(args)
}

fn systemctl_args(args: impl IntoIterator<Item = impl AsRef<OsStr>>) -> anyhow::Result<()> {
    if !managed() {
        return Ok(());
    }
    named(run(systemctl_command().args(args)))
}

/// Every manager operation, including status queries, uses the same user bus.
fn systemctl_command() -> Command {
    let mut command = link_secretive::process::command("systemctl");
    command.env("XDG_RUNTIME_DIR", runtime_dir()).arg("--user");
    command
}

/// Moves processes `pids`, those of session `of` in a service of this
/// user's systemd, to a scope of their own, which ends once they do.
pub(crate) fn scoped(of: u32, pids: &[u32]) -> anyhow::Result<()> {
    let unit = format!("lnk-apart-{of}.scope");
    run(link_secretive::process::command("busctl")
        .env("XDG_RUNTIME_DIR", runtime_dir())
        .args(["--user", "--quiet", "call"])
        .args(["org.freedesktop.systemd1", "/org/freedesktop/systemd1"])
        .args(["org.freedesktop.systemd1.Manager", "StartTransientUnit"])
        .args(["ssa(sv)a(sa(sv))", &unit, "fail"])
        .args(["2", "PIDs", "au", &pids.len().to_string()])
        .args(pids.iter().map(u32::to_string))
        .args(["CollectMode", "s", "inactive-or-failed", "0"]))
}

/// This user's runtime folder, where their systemd listens: the one named,
/// unless it's another user's, as `su` leaves it, or holds no systemd
/// while the one systemd makes for each user does.
fn runtime_dir() -> PathBuf {
    use std::os::unix::fs::MetadataExt;
    let own = own_runtime_dir();
    let theirs = |dir: &PathBuf| {
        dir.metadata()
            .is_ok_and(|found| found.uid().to_string() != uid())
    };
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|named| !theirs(named) && (listens(named) || !listens(&own)))
        .unwrap_or(own)
}

/// The runtime folder systemd makes for this user. In a debug build,
/// `LNK_TEST_USER_RUNTIME` names another, so that a test's program never
/// finds the systemd this machine runs for its user.
fn own_runtime_dir() -> PathBuf {
    if let Some(dir) = link_secretive::test_var("LNK_TEST_USER_RUNTIME") {
        return dir.into();
    }
    format!("/run/user/{}", uid()).into()
}

/// Whether a user's systemd listens in the runtime folder `dir`, by the
/// socket `systemctl --user` calls: it may still not answer.
fn listens(dir: &Path) -> bool {
    dir.join("systemd/private").exists()
}

/// Whether this user has a service manager of their own, which a
/// program's service is registered with: on Linux, systemd's user manager
/// answering, which no user has over SSH without lingering, in WSL or in
/// a container; on a Mac, launchd.
pub fn user_manager() -> bool {
    if cfg!(target_os = "macos") {
        return true;
    }
    systemctl_command()
        .arg("show-environment")
        .stdin(std::process::Stdio::null())
        .output()
        .is_ok_and(|output| output.status.success())
}

/// `command` as it's typed, for an error or the log: its program and
/// arguments, never the variables it's given, which may be private.
fn line(command: &Command) -> String {
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|word| word.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ")
}

fn run(command: &mut Command) -> anyhow::Result<()> {
    let output = command
        .output()
        .with_context(|| format!("running {}", line(command)))?;
    if !output.status.success() {
        bail!(
            "{} failed: {}",
            line(command),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

/// A unit or plist, only yours (600): its environment may carry what
/// its program's URLs are proved by, for no other user to read.
fn write_file(path: &Path, text: &str) -> anyhow::Result<()> {
    link_files::write_private(path, text.as_bytes())
        .with_context(|| format!("writing {}", path.display()))
}

fn remove(path: &Path) -> anyhow::Result<()> {
    match std::fs::remove_file(path) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
            Err(err).with_context(|| format!("removing {}", path.display()))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    /// A unit's file is only yours: its environment is no other user's
    /// to read.
    #[cfg(unix)]
    #[test]
    fn a_unit_file_is_only_yours() {
        use std::os::unix::fs::PermissionsExt;
        let dir = link_test_kit::TempDir::new("unit");
        let path = dir.path().join("user/lnk-agent-main.service");
        super::write_file(&path, "[Service]\nEnvironment=LNK_URL=x\n").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    /// Lingering is asked about, and said, once a process: a team's start
    /// says it once, not once a member.
    #[test]
    fn lingering_is_asked_once_a_process() {
        let asked = std::sync::atomic::AtomicBool::new(false);
        assert!(super::first_time(&asked));
        assert!(!super::first_time(&asked));
        assert!(!super::first_time(&asked));
    }

    /// A unit is handed Link's variables but none naming a secret.
    #[test]
    fn a_unit_is_handed_no_secret() {
        for key in ["HOME", "PATH", "LNK_SERVICES", "LNK_CONFIG_DIR"] {
            assert!(super::handed_on(key), "{key}");
        }
        for key in [
            "LNK_TOKEN",
            "LNK_TELEGRAM_TOKEN",
            "LNK_SECRET",
            "LNK_API_KEY",
            "LNK_PASSWORD",
            "AWS_SECRET_ACCESS_KEY",
            "SSH_AUTH_SOCK",
        ] {
            assert!(!super::handed_on(key), "{key}");
        }
        assert!(
            super::setenv_args()
                .iter()
                .all(|a| !a.contains('=') || a.matches('=').count() == 1)
        );
    }

    /// Only systemd's error for no user bus of one's own makes a service
    /// run detached; any other error is passed on.
    #[test]
    fn only_a_missing_bus_is_no_user_systemd() {
        let bus =
            anyhow::anyhow!("systemctl --user daemon-reload failed: Failed to connect to bus");
        assert!(super::no_user_systemd(&bus));
        assert!(!super::no_user_systemd(&anyhow::anyhow!("Unit not found")));
    }

    use super::*;

    fn job() -> Job {
        Job {
            argv: vec!["/usr/bin/sandbox-exec".into(), "a&b".into()],
            env: BTreeMap::from([("HOME".into(), "/h".into())]),
            workdir: "/Users/me/Link".into(),
            log: "/tmp/h.log".into(),
        }
    }

    #[test]
    fn the_plist_runs_the_job_and_keeps_it_alive() {
        let plist = plist("link.agent.main", &job());
        assert!(plist.contains("<key>Label</key>\n\t<string>link.agent.main</string>"));
        assert!(plist.contains("<string>a&amp;b</string>"));
        assert!(plist.contains("<key>HOME</key>\n\t\t<string>/h</string>"));
        assert!(plist.contains("<key>KeepAlive</key>\n\t<true/>"));
        // launchd's own time for it to end, which a stop waits past.
        let ends = ENDS.as_secs();
        assert!(plist.contains(&format!(
            "<key>ExitTimeOut</key>\n\t<integer>{ends}</integer>"
        )));
        assert!(launchd::UNLOADS > ENDS);
        // As systemd's, for the unit.
        let unit = unit(&job());
        assert!(unit.contains(&format!("\nTimeoutStopSec={ends}\n")));
        assert!(plist.contains("<key>RunAtLoad</key>\n\t<true/>"));
    }

    #[test]
    fn control_characters_are_refused() {
        let mut bad = job();
        bad.argv.push("x\nExecStartPre=/bin/evil".into());
        assert!(check(&bad).is_err());
        let mut bad = job();
        bad.env.insert("A".into(), "1\r".into());
        assert!(check(&bad).is_err());
        assert!(check(&job()).is_ok());
    }

    #[test]
    fn the_log_is_a_private_regular_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = link_test_kit::TempDir::new("log");
        let log = dir.join("logs/h.log");
        open_log(&log).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&log), 0o600);
        assert_eq!(mode(&dir.join("logs")), 0o700);
        assert_eq!(std::fs::read_to_string(start_path(&log)).unwrap(), "0");
        std::fs::write(&log, "old\n").unwrap();
        open_log(&log).unwrap();
        assert_eq!(std::fs::read_to_string(start_path(&log)).unwrap(), "4");
        // A symlink in its place is refused, not followed.
        std::fs::remove_file(&log).unwrap();
        std::os::unix::fs::symlink(dir.join("target"), &log).unwrap();
        assert!(open_log(&log).is_err());
        assert!(!dir.join("target").exists());
        // So is one where the start is kept: replaced, never written through.
        std::fs::remove_file(&log).unwrap();
        std::fs::write(dir.join("victim"), "mine").unwrap();
        std::fs::remove_file(start_path(&log)).unwrap();
        std::os::unix::fs::symlink(dir.join("victim"), start_path(&log)).unwrap();
        open_log(&log).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("victim")).unwrap(), "mine");
        assert!(!start_path(&log).symlink_metadata().unwrap().is_symlink());
    }

    #[test]
    fn the_unit_quotes_what_systemd_would_expand() {
        let mut job = job();
        job.argv.push("100%$x".into());
        let unit = unit(&job);
        assert!(unit.contains(r#"ExecStart="/usr/bin/sandbox-exec" "a&b" "100%%$$x""#));
        assert!(unit.contains(r#"Environment="HOME=/h""#));
        assert!(unit.contains("Restart=always"));
    }

    #[test]
    fn the_unit_writes_paths_and_variables_as_systemd_reads_them() {
        // As systemd 255 read them: a quoted working folder is refused
        // ("not absolute"), and `$$` stays doubled in a variable.
        let mut job = job();
        job.workdir = "/home/me/My Link 100%".into();
        job.log = "/home/me/logs/50%.log".into();
        job.env.insert("KEY".into(), "a$b%c \"q\"".into());
        let unit = unit(&job);
        assert!(
            unit.contains("\nWorkingDirectory=/home/me/My Link 100%%\n"),
            "{unit}"
        );
        assert!(
            unit.contains("StandardOutput=append:/home/me/logs/50%%.log\n"),
            "{unit}"
        );
        assert!(unit.contains(r#"Environment="KEY=a$b%%c \"q\"""#), "{unit}");
    }
}
