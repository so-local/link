//! A service run as a detached process of the user, where the platform's
//! service manager isn't there to run it: a Linux user with no systemd
//! user manager (SSH without lingering, WSL, a container). The job runs in
//! a session of its own, its output in its log, and its process
//! identity is kept in the service's folder in Link's hidden services
//! folder, so [`running`](crate::running), [`status`](crate::status),
//! [`stop`](crate::stop) and the rest answer as they do for a manager's
//! unit. Nothing restarts it, and nothing starts it again at boot.

use std::{process::Stdio, time::Duration};

use anyhow::Context;

use super::tree;
use crate::{
    ENDS, Job, Status, Tree,
    guest::{Identity, Stands, service_dir},
    managed,
};

/// How long what's left is looked at past its time to end, once killed or
/// where it can't be told to be the service's own.
const LEFT: Duration = Duration::from_secs(10);

/// What is kept of a detached service, in its `detached.json`.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    job: Job,
    /// The job's process, once started and until it is stopped.
    main: Option<Identity>,
    /// How many times it has been started.
    runs: u32,
}

link_files::specification!(Record, include_str!("detached.schema.toml"));

fn file(unit: &str) -> anyhow::Result<std::path::PathBuf> {
    let root = link_files::try_installation_dir()?;
    Ok(service_dir(&root, unit)?.join("detached.json"))
}

/// What is kept of `unit`: none where nothing detached was started for it.
fn recorded(unit: &str) -> anyhow::Result<Option<Record>> {
    let path = file(unit)?;
    let reading = || format!("couldn't read {}", path.display());
    match std::fs::read(&path) {
        Ok(text) => link_files::saved::parse_json(&text)
            .map(Some)
            .with_context(reading),
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(why) => Err(why).with_context(reading),
    }
}

/// [`recorded`], a record that can't be read logged and none.
fn read(unit: &str) -> Option<Record> {
    recorded(unit).unwrap_or_else(|why| {
        link_format::daemon::warn!("{why:#}");
        None
    })
}

/// Keeps `record`, by whoever [`hold`]s it.
fn write(unit: &str, record: &Record) -> anyhow::Result<()> {
    let path = file(unit)?;
    link_files::write_private(&path, &link_files::saved::print_json(record)?)
        .with_context(|| format!("writing {}", path.display()))
}

/// The lock of what is kept of `unit`, held only while it's read again and
/// changed, never while a process is waited for: a service that is asked to
/// end may be stopping itself, and would wait for whoever asked.
fn hold(unit: &str) -> anyhow::Result<std::fs::File> {
    link_files::lock_of(&file(unit)?)
}

/// Each service with a folder of its own here.
fn units() -> anyhow::Result<Vec<String>> {
    super::given::names(&link_files::layout::Hidden::Services.try_path()?)
}

/// Each service this module holds whose name starts with `start`, and its
/// log, where its record can be read.
pub(super) fn kept(start: &str) -> anyhow::Result<Vec<(String, Option<std::path::PathBuf>)>> {
    let mut kept = Vec::new();
    for unit in units()?.into_iter().filter(|unit| unit.starts_with(start)) {
        match recorded(&unit) {
            Ok(Some(record)) => kept.push((unit, Some(record.job.log))),
            Ok(None) => {}
            Err(why) => {
                link_format::daemon::debug!("where {unit} logs isn't known: {why:#}");
                kept.push((unit, None));
            }
        }
    }
    Ok(kept)
}

/// What the service whose own process is one of `processes` was given as
/// `variable`; none where none of them is a service's here.
pub(super) fn given_to(processes: &[u32], variable: &str) -> anyhow::Result<Option<String>> {
    for unit in units()? {
        let Some(record) = read(&unit).filter(live) else {
            continue;
        };
        let around = |main: &Identity| processes.contains(&main.pid);
        if record.main.as_ref().is_some_and(around) {
            return Ok(record.job.env.get(variable).cloned());
        }
    }
    Ok(None)
}

fn live(record: &Record) -> bool {
    record
        .main
        .as_ref()
        .is_some_and(|main| main.live().unwrap_or(false))
}

/// Whether anything of the service runs: its process, or, once that ended,
/// any of its session. One that can't be looked at may, and that's logged.
fn runs(unit: &str, record: &Record) -> bool {
    let Some(main) = &record.main else {
        return false;
    };
    match main.stands() {
        Ok(Stands::Runs) => return true,
        Ok(Stands::Replaced) => return false,
        Ok(Stands::Ended | Stands::Gone) => {}
        Err(why) => link_format::daemon::warn!("looking at {unit}: {why:#}"),
    }
    main.session().map_or_else(
        |why| {
            link_format::daemon::warn!("looking at {unit}: {why:#}");
            true
        },
        |left| !left.is_empty(),
    )
}

/// Whether `unit` is a service this module holds, running or paused.
pub(super) fn has(unit: &str) -> bool {
    managed() && read(unit).is_some()
}

/// Starts `job` as `unit`, in place of the process it had.
pub(super) fn start(unit: &str, job: &Job) -> anyhow::Result<()> {
    loop {
        if read(unit).is_some() {
            stop(unit, true, false)?;
        }
        let _held = hold(unit)?;
        let runs = match read(unit) {
            // Another start's since, which this one takes the place of.
            Some(record) if live(&record) => continue,
            Some(record) => record.runs,
            None => 0,
        };
        return launch(unit, job.clone(), runs);
    }
}

/// Starts again a service [`stop`]ped without being forgotten.
pub(super) fn resume(unit: &str) -> anyhow::Result<()> {
    let _held = hold(unit)?;
    match read(unit) {
        Some(record) if !live(&record) => launch(unit, record.job, record.runs),
        _ => Ok(()),
    }
}

/// Starts `job` and keeps its process as `unit`'s, by whoever [`hold`]s it.
/// Never beside what the process it had left running, whose record this
/// start's would take the place of: no stop would know it after.
fn launch(unit: &str, job: Job, runs: u32) -> anyhow::Result<()> {
    if let Some(Record {
        main: Some(before), ..
    }) = recorded(unit)?
    {
        own(unit, &before)?;
    }
    let program = job.argv.first().context("a service needs a program")?;
    let log = crate::open_log(&job.log)?;
    let mut command = link_secretive::process::command(program);
    command
        .args(&job.argv[1..])
        .env_clear()
        .envs(given())
        .envs(&job.env)
        .current_dir(&job.workdir)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    let starting = format!("starting {program}; its log is {}", job.log.display());
    // Known before it runs: one no record names is one no stop finds.
    let known = |pid| {
        let record = Record {
            job,
            main: Some(Identity::of(pid)?),
            runs: runs + 1,
        };
        write(unit, &record)
    };
    crate::apart::start_known(&mut command, known).context(starting)?;
    Ok(())
}

/// What a job is given beside its own variables: what a user's service
/// manager would give it, never what else whoever starts it has, as an
/// agent restarting itself has its ended run's proxy.
fn given() -> impl Iterator<Item = (std::ffi::OsString, std::ffi::OsString)> {
    [
        "HOME",
        "USER",
        "LOGNAME",
        "SHELL",
        "LANG",
        "XDG_RUNTIME_DIR",
    ]
    .into_iter()
    .filter_map(|name| Some((name.into(), std::env::var_os(name)?)))
    .chain([("PATH".into(), PATH.into())])
}

/// The programs a job finds by name, where it says none of its own.
const PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// Ends the service's process and all of its session: asked to end, then
/// killed after [`ENDS`] when `wait`, or only asked when not. With
/// `forget` nothing of it is kept, so it can't be resumed. An error, its
/// record kept, where its process can't be told or looked at, and where
/// its process is gone and others of its session aren't: they may be
/// another's by now, so they're named and never signalled. When `wait`,
/// what its process started and its own end left running is ended too, or
/// is an error, and known to the next stop.
pub(super) fn stop(unit: &str, wait: bool, forget: bool) -> anyhow::Result<()> {
    stop_within(unit, wait, forget, ENDS)
}

/// What a stop or a start says of a session whose own process ended and
/// that others are still in, or of one whose own process is only `hidden`
/// from this user, which is never called ended.
pub(super) fn left(unit: &str, session: u32, hidden: bool) -> String {
    if hidden {
        return format!(
            "{unit}'s own process may still run, and /proc doesn't show it to you (it's \
             mounted with hidepid): see its session with pgrep -a -s {session}, end it with \
             pkill -KILL -s {session} and kill -KILL {session}, then try again"
        );
    }
    format!(
        "{unit}'s own process ended, but process session {session} still has others, \
         which may not be its: see them with pgrep -a -s {session}, end them with \
         pkill -KILL -s {session}, then try again"
    )
}

/// Whether `process`, `unit`'s, is there to be signalled: running, or ended
/// and not reaped, so its number is its own. False when nothing of it is
/// left, and an error once it's gone and others of its session aren't.
fn own(unit: &str, process: &Identity) -> anyhow::Result<bool> {
    Ok(match process.stands()? {
        Stands::Runs | Stands::Ended => true,
        Stands::Replaced => false,
        Stands::Gone => {
            anyhow::ensure!(
                process.session()?.is_empty(),
                left(unit, process.pid, process.hidden())
            );
            false
        }
    })
}

/// [`stop`], the process given `grace` to end.
pub(super) fn stop_within(
    unit: &str,
    wait: bool,
    forget: bool,
    grace: Duration,
) -> anyhow::Result<()> {
    let Some(Record { main, .. }) = recorded(unit)? else {
        return Ok(());
    };
    // One whose process ended just now may be another stop's, which ends
    // the others by then.
    let asked = std::time::Instant::now();
    let process = loop {
        let Some(process) = &main else { break None };
        match own(unit, process) {
            Ok(own) => break own.then_some(process),
            Err(why) if !wait || asked.elapsed() > grace.min(LEFT) => return Err(why),
            Err(_still) => poll(),
        }
    };
    let kept = tree::Left::of(unit)?;
    let mut ran = kept.known();
    if wait
        && let Some(process) = process
        && let Some(mut now) = Tree::of(process.pid)
            .with_context(|| format!("couldn't look at what {unit} runs: it isn't stopped"))?
    {
        if let Some(before) = ran.take() {
            now.join(before);
        }
        kept.begin(&now);
        ran = Some(now);
    }
    // First where nothing waits, since the process may be the one asking,
    // which ends here. Else last, so a stop cut off leaves it known.
    if !wait {
        settle(unit, main.as_ref(), forget)?;
    }
    if let Some(process) = process {
        // SAFETY: a signal to the group this process leads, as its recorded
        // identity (start time included) named it.
        unsafe { libc::kill(-i32::try_from(process.pid)?, libc::SIGTERM) };
        if wait {
            ended(unit, process, grace)?;
        }
    }
    if wait {
        if let Some(mut ran) = ran {
            kept.settle(ran.end(unit, grace), &ran)?;
        }
        settle(unit, main.as_ref(), forget)?;
    }
    Ok(())
}

/// Waits until all of the session `process` leads, `unit`'s and asked to
/// end, has: killed after `grace`, and an error when any of it is left.
fn ended(unit: &str, process: &Identity, grace: Duration) -> anyhow::Result<()> {
    let asked = std::time::Instant::now();
    let mut told = false;
    loop {
        // Its session stays its own while any of it is left.
        let others = process.session()?;
        if others.is_empty() {
            return Ok(());
        }
        let past = asked.elapsed();
        anyhow::ensure!(
            past < grace + LEFT,
            "{unit} still runs, in process session {0}: end it with \
             pkill -KILL -s {0}, then try again",
            process.pid
        );
        // What its process left in another group wasn't asked with it.
        let alone = !told && !others.contains(&process.pid);
        if past > grace || alone {
            told |= alone;
            let signal = if past > grace {
                libc::SIGKILL
            } else {
                libc::SIGTERM
            };
            for pid in others {
                // SAFETY: a signal to a process just seen in its session.
                unsafe { libc::kill(i32::try_from(pid)?, signal) };
            }
        }
        poll();
    }
}

/// Keeps that `unit` is stopped, or with `forget` nothing of it, once
/// `stopped`, the process it had, was seen to. Nothing where another stop
/// forgot it since, or a start gave it another process.
fn settle(unit: &str, stopped: Option<&Identity>, forget: bool) -> anyhow::Result<()> {
    let _held = hold(unit)?;
    let Some(record) = recorded(unit)? else {
        return Ok(());
    };
    if record.main.is_some() && record.main.as_ref() != stopped {
        return Ok(());
    }
    if !forget {
        return write(
            unit,
            &Record {
                main: None,
                ..record
            },
        );
    }
    let path = file(unit)?;
    std::fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))
}

#[expect(
    clippy::disallowed_methods,
    reason = "a process group ending is polled: the kernel has no wait for another process's"
)]
fn poll() {
    std::thread::sleep(Duration::from_millis(20));
}

/// How the service stands.
pub(super) fn status(unit: &str) -> Status {
    let Some(record) = read(unit).filter(|_| managed()) else {
        return Status::default();
    };
    let live = live(&record);
    Status {
        running: runs(unit, &record),
        pid: record.main.filter(|_| live).map(|main| main.pid),
        runs: Some(record.runs),
    }
}
