//! What's started to outlive the run it's started from: a detached
//! service, a bridge or a tool's server several agents share, the memory
//! engine, a page opened for a person. Each is started here alone, in a
//! session of its own, and its process is written down by the program that
//! starts it in Link's own settings, which no sandbox opens and every
//! login of this user finds alike, as the runtime folder isn't. So a
//! run that ends leaves exactly those and ends everything else, and a
//! program that only detaches itself is ended with its run: nothing a
//! process says of itself is asked.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::OnceLock,
};

use anyhow::Context;

/// The process that leads a session kept apart, as its record says it.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Leader {
    pid: u32,
    /// Its start stamp ([`crate::started`]).
    start: u64,
    /// The boot `start` is of; empty where the stamp is a time of its own.
    boot: String,
}

impl Leader {
    fn of(pid: u32) -> anyhow::Result<Self> {
        Ok(Self {
            pid,
            start: crate::started(pid).context("it ended as it started")?,
            boot: boot()?,
        })
    }

    /// Whether session `self.pid` is still the one it led, given that a
    /// process is in it: the system gives a number again only once no
    /// session has it, so with its leader gone it's still its own.
    fn leads(&self, boot: &str) -> bool {
        self.boot == boot && crate::started(self.pid).is_none_or(|start| start == self.start)
    }
}

/// This boot, which a start stamp on Linux counts from.
fn boot() -> anyhow::Result<String> {
    match cfg!(target_os = "linux") {
        true => {
            let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
                .context("reading this boot's identity")?;
            Ok(boot.trim().to_string())
        }
        false => Ok(String::new()),
    }
}

/// The session `pid` is in; none once it's gone.
fn session(pid: u32) -> Option<u32> {
    // SAFETY: a plain getter, -1 for a process that's gone.
    let session = unsafe { libc::getsid(i32::try_from(pid).ok()?) };
    u32::try_from(session).ok()
}

/// Starts `command` in a session of its own, written down as one that
/// outlives what starts it. Its process is waited for as long as this one
/// runs, so it's never left a zombie. One that can't be written down is
/// ended, an error: a stop would end it unasked later.
pub fn start(command: &mut Command) -> anyhow::Result<u32> {
    start_known(command, |_| Ok(()))
}

/// [`start`], where `known` writes down more of the process, by its
/// number, before it runs `command`: when that fails, nothing of
/// `command` has run.
pub(crate) fn start_known(
    command: &mut Command,
    known: impl FnOnce(u32) -> anyhow::Result<()>,
) -> anyhow::Result<u32> {
    start_in(&folder()?, command, known)
}

/// [`start`], for a caller that waits for it itself.
pub fn spawn(command: &mut Command) -> anyhow::Result<Child> {
    spawn_in(&folder()?, command, |_| Ok(()))
}

/// Where the records are, for a process told where ([`keep_in`]).
static TOLD: OnceLock<PathBuf> = OnceLock::new();

/// Tells this process where the records are: one whose `HOME` is a
/// harness's own folder, as a sandbox's proxy, would look for them there
/// and find that nothing is apart. Told once, before it starts anything.
pub fn keep_in(folder: PathBuf) -> anyhow::Result<()> {
    anyhow::ensure!(
        folder.is_absolute(),
        "{} isn't an absolute path",
        folder.display()
    );
    let told = TOLD.get_or_init(|| folder.clone());
    anyhow::ensure!(*told == folder, "told of {} already", told.display());
    Ok(())
}

/// Where the records are.
pub fn folder() -> anyhow::Result<PathBuf> {
    match TOLD.get() {
        Some(told) => Ok(told.clone()),
        None => link_files::layout::Hidden::Apart.try_path(),
    }
}

fn start_in(
    folder: &Path,
    command: &mut Command,
    known: impl FnOnce(u32) -> anyhow::Result<()>,
) -> anyhow::Result<u32> {
    let mut child = spawn_in(folder, command, known)?;
    let pid = child.id();
    std::thread::spawn(move || {
        link_format::Reported::reported(child.wait(), "wait for a program started apart");
    });
    Ok(pid)
}

/// Starts `command` once its process is written down, as every record of
/// it says: a program running that no record names is one no stop finds.
fn spawn_in(
    folder: &Path,
    command: &mut Command,
    known: impl FnOnce(u32) -> anyhow::Result<()>,
) -> anyhow::Result<Child> {
    let program = command.get_program().to_string_lossy().into_owned();
    held::spawn(command, |pid| {
        keep(folder, pid).with_context(|| format!("keeping what {program} runs as"))?;
        known(pid)
    })
    .with_context(|| format!("starting {program}"))
}

/// Writes down process `pid`, just started, and lets go of each record
/// whose session has no one left.
fn keep(folder: &Path, pid: u32) -> anyhow::Result<()> {
    let leader = Leader::of(pid)?;
    link_files::create_private_dir(folder)
        .with_context(|| format!("creating {}", folder.display()))?;
    let path = file(folder, pid);
    link_files::write_private(&path, &serde_json::to_vec(&leader)?)
        .with_context(|| format!("writing {}", path.display()))?;
    forget(folder)?;
    if in_a_service(pid)? {
        // Its service's stop would end it whatever is written down, and
        // with it what it has started since.
        let pids: Vec<u32> = crate::processes()?
            .into_iter()
            .map(|(other, _)| other)
            .filter(|other| session(*other) == Some(pid))
            .collect();
        link_format::Reported::reported(
            crate::service::scoped(pid, &pids),
            "keep a program apart from the service it was started in",
        );
    }
    Ok(())
}

/// Writes down process `pid`, which Link's own program started and which
/// made its session itself, as `ssh -f` does, as one that outlives what
/// started it.
pub fn made(pid: u32) -> anyhow::Result<()> {
    anyhow::ensure!(session(pid) == Some(pid), "{pid} leads no session");
    keep(&folder()?, pid)
}

/// Whether process `pid` is in a service of the user's own systemd, whose
/// stop ends every process of it.
fn in_a_service(pid: u32) -> anyhow::Result<bool> {
    Ok(service_of(pid)?.is_some())
}

/// The service of the user's own systemd that process `pid` is in.
pub(crate) fn service_of(pid: u32) -> anyhow::Result<Option<String>> {
    if !cfg!(target_os = "linux") {
        return Ok(None);
    }
    let path = format!("/proc/{pid}/cgroup");
    let groups = std::fs::read_to_string(&path).with_context(|| format!("reading {path}"))?;
    Ok(groups.lines().find_map(service).map(str::to_string))
}

/// The service of a user's systemd whose control group `line` names.
fn service(line: &str) -> Option<&str> {
    let (_, within) = line.split_once("/user@")?;
    let (_, unit) = within.split_once('/')?;
    unit.split('/').find(|part| part.ends_with(".service"))
}

fn file(folder: &Path, pid: u32) -> PathBuf {
    folder.join(format!("{pid}.json"))
}

/// Removes each record of a session with no process left.
fn forget(folder: &Path) -> anyhow::Result<()> {
    // Read before the processes are listed: one written since is there.
    let apart = Apart::read(folder)?;
    let sessions: std::collections::BTreeSet<u32> = crate::processes()?
        .into_iter()
        .filter_map(|(pid, _)| session(pid))
        .collect();
    for (pid, leader) in &apart.leaders {
        let leads = leader
            .as_ref()
            .map_or(true, |leader| leader.leads(&apart.boot));
        if sessions.contains(pid) && leads {
            continue;
        }
        // One that stays names no one, so it's in no start's way.
        match std::fs::remove_file(file(folder, *pid)) {
            Err(why) if why.kind() == std::io::ErrorKind::NotFound => {} // by another start
            removed => link_format::Reported::reported(
                removed,
                "remove the record of a program that has ended",
            ),
        }
    }
    Ok(())
}

/// The sessions kept apart, as written down when it was read.
pub struct Apart {
    boot: String,
    /// Each by the process its file is named for, with why where it can't
    /// be read: that counts against that process alone.
    leaders: BTreeMap<u32, Result<Leader, String>>,
}

impl Apart {
    /// Those of this user.
    pub fn here() -> anyhow::Result<Self> {
        Self::read(&folder()?)
    }

    fn read(folder: &Path) -> anyhow::Result<Self> {
        let mut leaders = BTreeMap::new();
        let entries = match std::fs::read_dir(folder) {
            Err(why) if why.kind() == std::io::ErrorKind::NotFound => None,
            entries => Some(entries.with_context(|| format!("listing {}", folder.display()))?),
        };
        for entry in entries.into_iter().flatten() {
            let path = entry?.path();
            // Any other name is a record still being written.
            let Some(pid) = path
                .file_name()
                .and_then(|name| name.to_str()?.strip_suffix(".json")?.parse::<u32>().ok())
            else {
                continue;
            };
            let leader = match std::fs::read(&path) {
                Err(why) if why.kind() == std::io::ErrorKind::NotFound => continue,
                Err(why) => Err(why.to_string()),
                Ok(text) => match serde_json::from_slice::<Leader>(&text) {
                    Ok(leader) if leader.pid == pid => Ok(leader),
                    Ok(_) => Err("it names another process".to_string()),
                    Err(why) => Err(why.to_string()),
                },
            };
            leaders.insert(
                pid,
                leader.map_err(|why| format!("couldn't read {}: {why}", path.display())),
            );
        }
        Ok(Self {
            boot: boot()?,
            leaders,
        })
    }

    /// Whether this process leads a session kept apart, as one that runs a
    /// command [`again`] does.
    pub fn is_this(&self) -> bool {
        let leader = self.leaders.get(&std::process::id());
        leader.is_some_and(|leader| leader.as_ref().is_ok_and(|leader| leader.leads(&self.boot)))
    }

    /// Whether process `pid`, found in what process `run` started, is kept
    /// apart from it: in a session written down that `run` isn't in too. An
    /// error where that session's record can't be read: it may be another
    /// agent's, so it's neither ended nor taken for one that may go on.
    pub fn from(&self, run: u32, pid: u32) -> anyhow::Result<bool> {
        let Some(of) = session(pid).filter(|of| session(run) != Some(*of)) else {
            return Ok(false);
        };
        match self.leaders.get(&of) {
            None => Ok(false),
            Some(Ok(leader)) => Ok(leader.leads(&self.boot)),
            Some(Err(why)) => anyhow::bail!(
                "process {pid} may be another agent's, so it runs on: {why}. End it with \
                 kill -KILL {pid} if it's not, then try again"
            ),
        }
    }
}

/// Ends each program this process adopted, as its subreaper, but those kept
/// apart from it and those `spared`. One whose record can't be read is left
/// too, an error once all the others are ended.
pub fn end_all_left(spared: impl Fn(u32) -> std::io::Result<bool>) -> anyhow::Result<()> {
    let unsure = std::cell::RefCell::new(BTreeMap::new());
    link_secretive::process::end_all_left(|pid| {
        if spared(pid)? {
            return Ok(true);
        }
        let apart = Apart::here().map_err(std::io::Error::other)?;
        Ok(apart.from(std::process::id(), pid).unwrap_or_else(|why| {
            unsure.borrow_mut().insert(pid, why);
            true
        }))
    })?;
    match unsure.into_inner().into_values().next() {
        Some(why) => Err(why),
        None => Ok(()),
    }
}

mod again;
mod held;
pub use again::{NETWORK_AROUND, again, again_without, inside, is_apart};

#[cfg(test)]
mod tests {
    use super::*;

    /// A program in a service of the user's systemd is told from one in a
    /// scope of it, or in a login.
    #[test]
    fn a_service_of_the_users_systemd_is_told_by_its_group() {
        let user = "0::/user.slice/user-1000.slice";
        for (group, service) in [
            ("user@1000.service/app.slice/lnk-agent-main.service", true),
            ("user@1000.service/app.slice/lnk-a.service/inner", true),
            ("user@1000.service/app.slice/lnk-apart-7.scope", false),
            ("user@1000.service/init.scope", false),
            ("session-2.scope", false),
        ] {
            assert_eq!(
                super::service(&format!("{user}/{group}")).is_some(),
                service,
                "{group}"
            );
        }
    }

    fn sleep(home: &Path) -> Command {
        let mut command = link_test_kit::env::command("/bin/sleep", home);
        command.arg("120");
        command
    }

    /// Ends the session of a process this test started.
    struct End(u32);
    impl Drop for End {
        fn drop(&mut self) {
            // SAFETY: the group of a process this test started.
            unsafe { libc::kill(-(self.0 as i32), libc::SIGKILL) };
        }
    }

    /// What's started here is apart, and its record goes once it has
    /// ended; what only makes a session of its own never is, nor is
    /// anything a record of another process or boot names.
    #[test]
    fn only_what_is_started_here_is_apart() {
        let home = link_test_kit::TempDir::new("apart");
        let folder = home.join("apart");
        let me = std::process::id();
        let kept = start_in(&folder, &mut sleep(&home), |_| Ok(())).unwrap();
        let end = End(kept);
        let own = link_test_kit::ChildGroup::spawn_session(&mut sleep(&home)).unwrap();
        let apart = Apart::read(&folder).unwrap();
        assert!(apart.from(me, kept).unwrap());
        assert!(!apart.from(me, own.id()).unwrap());
        assert!(
            !apart.from(kept, kept).unwrap(),
            "its own run's is never apart from it"
        );

        let path = file(&folder, kept);
        let leader = Leader::of(kept).unwrap();
        for wrong in [
            Leader {
                start: leader.start + 1,
                ..leader.clone()
            },
            Leader {
                boot: "another".into(),
                ..leader.clone()
            },
        ] {
            std::fs::write(&path, serde_json::to_vec(&wrong).unwrap()).unwrap();
            let apart = Apart::read(&folder).unwrap();
            assert!(!apart.from(me, kept).unwrap(), "{wrong:?}");
        }
        std::fs::write(&path, "{}").unwrap();
        let apart = Apart::read(&folder).unwrap();
        assert!(apart.from(me, kept).is_err(), "a torn record is said");
        assert!(!apart.from(me, own.id()).unwrap(), "of its process alone");
        let beside = End(start_in(&folder, &mut sleep(&home), |_| Ok(())).unwrap());
        assert!(file(&folder, beside.0).exists(), "another start goes on");
        assert!(path.exists(), "kept while its process runs");

        drop(end);
        link_test_kit::eventually("it to end", std::time::Duration::from_secs(10), || {
            crate::started(kept).is_none().then_some(())
        });
        let next = End(start_in(&folder, &mut sleep(&home), |_| Ok(())).unwrap());
        assert!(!path.exists(), "a record of no one is left");
        assert!(file(&folder, next.0).exists());
    }
}
