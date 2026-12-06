//! A service run as a detached process of the user, where the platform's
//! service manager isn't there to run it: a Linux user with no systemd
//! user manager (SSH without lingering, WSL, a container). The job runs in
//! a session of its own, its output in its log, and its process
//! identity is kept in the service's folder in Link's hidden services
//! folder, so [`running`](crate::running), [`status`](crate::status),
//! [`stop`](crate::stop) and the rest answer as they do for a manager's
//! unit. Nothing restarts it, and nothing starts it again at boot.

use std::{os::unix::process::CommandExt, process::Stdio, time::Duration};

use anyhow::Context;

use crate::{
    Job, Status,
    guest::{Identity, service_dir},
    managed,
};

/// How long a job is given to end after a termination signal, before it
/// is killed.
const GRACE: Duration = Duration::from_secs(10);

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

fn read(unit: &str) -> Option<Record> {
    let text = std::fs::read_to_string(file(unit).ok()?).ok()?;
    link_files::saved::parse_json(text.as_bytes()).ok()
}

fn write(unit: &str, record: &Record) -> anyhow::Result<()> {
    let path = file(unit)?;
    link_files::write_private(&path, &link_files::saved::print_json(record)?)
        .with_context(|| format!("writing {}", path.display()))
}

fn live(record: &Record) -> bool {
    record
        .main
        .as_ref()
        .is_some_and(|main| main.live().unwrap_or(false))
}

/// Whether `unit` is a service this module holds, running or paused.
pub(super) fn has(unit: &str) -> bool {
    managed() && read(unit).is_some()
}

/// Starts `job` as `unit`, in place of the process it had.
pub(super) fn start(unit: &str, job: &Job) -> anyhow::Result<()> {
    let runs = read(unit).map_or(0, |record| record.runs);
    stop(unit, true, false)?;
    launch(unit, job.clone(), runs)
}

/// Starts again a service [`stop`]ped without being forgotten.
pub(super) fn resume(unit: &str) -> anyhow::Result<()> {
    let Some(record) = read(unit) else {
        return Ok(());
    };
    if live(&record) {
        return Ok(());
    }
    launch(unit, record.job, record.runs)
}

fn launch(unit: &str, job: Job, runs: u32) -> anyhow::Result<()> {
    let program = job.argv.first().context("a service needs a program")?;
    let log = crate::open_log(&job.log)?;
    let mut command = link_secretive::process::command(program);
    command
        .args(&job.argv[1..])
        .envs(&job.env)
        .current_dir(&job.workdir)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    // SAFETY: setsid is async-signal-safe and touches only the child.
    unsafe {
        command.pre_exec(|| match libc::setsid() {
            -1 => Err(std::io::Error::last_os_error()),
            _ => Ok(()),
        });
    }
    let mut child = command
        .spawn()
        .with_context(|| format!("starting {program}"))?;
    let main = Identity::of(child.id());
    // Reaped when it ends, if this process is still there to.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    let main = main.with_context(|| {
        format!(
            "{program} ended as it started; its log is {}",
            job.log.display()
        )
    })?;
    write(
        unit,
        &Record {
            job,
            main: Some(main),
            runs: runs + 1,
        },
    )
}

/// Ends the service's process, its whole session: asked to end, then
/// killed after [`GRACE`] when `wait`, or only asked when not. With
/// `forget` nothing of it is kept, so it can't be resumed.
pub(super) fn stop(unit: &str, wait: bool, forget: bool) -> anyhow::Result<()> {
    let Some(mut record) = read(unit) else {
        return Ok(());
    };
    let main = record
        .main
        .take()
        .filter(|main| main.live().unwrap_or(false));
    // Kept first: the process may be the one asking, which ends here.
    if forget {
        let path = file(unit)?;
        std::fs::remove_file(&path).with_context(|| format!("removing {}", path.display()))?;
    } else {
        write(unit, &record)?;
    }
    if let Some(main) = main {
        let group = -i32::try_from(main.pid).context("a process number")?;
        // SAFETY: a signal to the group this process leads, as its
        // recorded identity (start time included) still names it.
        unsafe { libc::kill(group, libc::SIGTERM) };
        if wait {
            let deadline = std::time::Instant::now() + GRACE;
            while !main.group_empty().unwrap_or(true) {
                if std::time::Instant::now() > deadline {
                    // SAFETY: as above.
                    unsafe { libc::kill(group, libc::SIGKILL) };
                    break;
                }
                poll();
            }
        }
    }
    Ok(())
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
        running: live,
        pid: record.main.filter(|_| live).map(|main| main.pid),
        runs: Some(record.runs),
    }
}
