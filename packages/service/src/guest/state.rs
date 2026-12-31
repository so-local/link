use super::*;
use std::{fs::File, os::fd::AsRawFd, os::unix::fs::OpenOptionsExt};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Identity {
    pub pid: u32,
    pub ticks: u64,
    pub boot: String,
}
/// How the process of an [`Identity`] stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stands {
    Runs,
    /// Ended and not yet reaped, so its number and group are still its own.
    Ended,
    /// No process has its number. Its group may still have others in it.
    Gone,
    /// Its number is another's now, or this is another boot. The kernel
    /// gives a number again only once no group has it, so its own is empty.
    Replaced,
}
/// Whether the kernel has `to`: a process, or a group as a negative number.
fn there(to: i32) -> bool {
    // SAFETY: signal 0 sends nothing: it only asks.
    let answered = unsafe { libc::kill(to, 0) } == 0;
    answered || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}
impl Identity {
    pub fn of(pid: u32) -> anyhow::Result<Self> {
        Ok(Self {
            pid,
            ticks: crate::started(pid).context("reading service process start identity")?,
            boot: std::fs::read_to_string("/proc/sys/kernel/random/boot_id")?,
        })
    }
    pub fn live(&self) -> anyhow::Result<bool> {
        Ok(self.stands()? == Stands::Runs)
    }
    pub fn stands(&self) -> anyhow::Result<Stands> {
        if self.boot != std::fs::read_to_string("/proc/sys/kernel/random/boot_id")? {
            return Ok(Stands::Replaced);
        }
        let stat = match std::fs::read_to_string(format!("/proc/{}/stat", self.pid)) {
            Ok(stat) => stat,
            Err(error) if gone(&error) => return Ok(Stands::Gone),
            Err(error) => return Err(error.into()),
        };
        let (_, fields) = stat
            .rsplit_once(')')
            .context("malformed service process identity")?;
        let fields: Vec<_> = fields.split_whitespace().collect();
        let ticks: u64 = fields
            .get(19)
            .context("missing process start identity")?
            .parse()?;
        Ok(match (ticks == self.ticks, ended(&fields)) {
            (false, _) => Stands::Replaced,
            (true, true) => Stands::Ended,
            (true, false) => Stands::Runs,
        })
    }
    /// Observation only: a dead guardian never authorizes signalling its stored PID.
    pub fn group_empty(&self) -> anyhow::Result<bool> {
        if self.boot != std::fs::read_to_string("/proc/sys/kernel/random/boot_id")? {
            return Ok(true);
        }
        for entry in std::fs::read_dir("/proc")? {
            let entry = entry?;
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            if self.leads(pid, std::fs::read_to_string(entry.path().join("stat")))? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    /// The processes that still run in the session this process leads or
    /// led, whatever group each is in, told as [`Self::group_empty`] tells
    /// a group's. An error where the kernel says there are some that
    /// `/proc` keeps from this user (mounted with `hidepid=2`).
    pub fn session(&self) -> anyhow::Result<Vec<u32>> {
        self.session_in(Path::new("/proc"))
    }
    /// [`Self::session`], as `proc` lists the processes.
    fn session_in(&self, proc: &Path) -> anyhow::Result<Vec<u32>> {
        if self.boot != std::fs::read_to_string("/proc/sys/kernel/random/boot_id")? {
            return Ok(Vec::new());
        }
        let mut live = Vec::new();
        let mut ended_too = false;
        for entry in std::fs::read_dir(proc)? {
            let entry = entry?;
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else {
                continue;
            };
            // SAFETY: a plain getter, -1 for a process that's gone.
            let session = unsafe { libc::getsid(i32::try_from(pid)?) };
            if u32::try_from(session).ok() != Some(self.pid) {
                continue;
            }
            match std::fs::read_to_string(entry.path().join("stat")) {
                Ok(stat) => {
                    let (_, rest) = stat
                        .rsplit_once(')')
                        .context("malformed process session identity")?;
                    match ended(&rest.split_whitespace().collect::<Vec<_>>()) {
                        true => ended_too = true,
                        false => live.push(pid),
                    }
                }
                Err(error) if gone(&error) => ended_too = true,
                // Its `stat` is kept from this user, not that it's there.
                Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                    live.push(pid)
                }
                Err(error) => return Err(error.into()),
            }
        }
        anyhow::ensure!(
            !live.is_empty() || ended_too || !self.kernel_has()?,
            "process {} or its group still runs, and /proc doesn't show it to you \
             (it's mounted with hidepid): end it with kill -KILL -{}, then try again",
            self.pid,
            self.pid
        );
        Ok(live)
    }
    /// Whether the kernel has a process of this number, or one in a group
    /// of it, whatever `/proc` shows.
    fn kernel_has(&self) -> anyhow::Result<bool> {
        let pid = i32::try_from(self.pid)?;
        Ok([pid, -pid].into_iter().any(there))
    }
    /// Whether the kernel has a process of this number that `/proc` doesn't
    /// show this user.
    pub fn hidden(&self) -> bool {
        self.hidden_in(Path::new("/proc"))
    }
    fn hidden_in(&self, proc: &Path) -> bool {
        !proc.join(self.pid.to_string()).exists() && i32::try_from(self.pid).is_ok_and(there)
    }
    /// Whether process `pid`, whose `stat` read so, still runs in the
    /// group this process leads or led.
    fn leads(&self, pid: u32, stat: std::io::Result<String>) -> anyhow::Result<bool> {
        let text = match stat {
            Ok(text) => text,
            Err(error) if gone(&error) => return Ok(false),
            // Hidden from this user (`/proc` mounted with `hidepid=1`), as
            // every other user's is. The kernel still says its group.
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                // SAFETY: a plain getter, -1 for a process that's gone.
                let group = unsafe { libc::getpgid(i32::try_from(pid)?) };
                return Ok(u32::try_from(group).is_ok_and(|group| group == self.pid));
            }
            Err(error) => return Err(error.into()),
        };
        let (_, rest) = text
            .rsplit_once(')')
            .context("malformed process group identity")?;
        let fields: Vec<_> = rest.split_whitespace().collect();
        if ended(&fields) {
            return Ok(false);
        }
        let group: u32 = fields.get(2).context("missing process group")?.parse()?;
        Ok(group == self.pid)
    }
}
/// Whether a process's `/proc` stat `fields`, from its state on, are an
/// ended one's: a zombie (`Z`) or dead (`X`).
fn ended(fields: &[&str]) -> bool {
    matches!(fields.first(), Some(&"Z" | &"X"))
}
/// Whether reading a process's `/proc` file failed because it's gone:
/// missing, or ended as it was read (`ESRCH`).
fn gone(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::NotFound || error.raw_os_error() == Some(libc::ESRCH)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Desired {
    Running,
    Paused,
    Removed,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    pub job: Job,
    pub desired: Desired,
    pub revision: u64,
    pub epoch: String,
    pub guardian: Option<Identity>,
    pub worker: Option<Identity>,
    pub main: Option<Identity>,
    pub observed: u64,
    pub runs: u32,
    pub error: Option<String>,
}

link_files::specification!(Record, include_str!("state.schema.toml"));

/// Each guest service's state, which an upgrade converts.
pub fn saved() -> link_files::upgrade::Saved {
    link_files::upgrade::Saved::of::<Record>()
}
impl Record {
    pub fn advance(&mut self, desired: Desired) -> anyhow::Result<u64> {
        self.revision = self
            .revision
            .checked_add(1)
            .context("service revision exhausted")?;
        self.desired = desired;
        self.error = None;
        Ok(self.revision)
    }
    pub fn guardian_live(&self) -> anyhow::Result<bool> {
        self.guardian.as_ref().map_or(Ok(false), Identity::live)
    }
    pub fn cleanup_confirmed(&self) -> anyhow::Result<bool> {
        self.worker.as_ref().map_or(Ok(true), Identity::group_empty)
    }
}
/// Where `unit`'s state is kept, if the name is one a folder can take.
pub(crate) fn service_dir(root: &Path, unit: &str) -> anyhow::Result<PathBuf> {
    anyhow::ensure!(
        !unit.is_empty()
            && unit.len() <= 128
            && unit
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
            && unit != "."
            && unit != "..",
        "invalid guest service unit"
    );
    Ok(link_files::layout::Hidden::Services
        .try_at(root)?
        .join(unit))
}
#[derive(Clone)]
pub(super) struct Store(pub PathBuf);
impl Store {
    pub fn new(root: &Path, unit: &str) -> anyhow::Result<Self> {
        let path = service_dir(root, unit)?;
        link_files::create_private_dir(&path)?;
        Ok(Self(path))
    }
    /// The record now, read under the lock its writers hold: a write
    /// replaces the file, and a read across one would see two.
    pub fn read(&self) -> anyhow::Result<Option<Record>> {
        let _lock = self.lock("state.lock", true)?;
        self.load()
    }
    fn load(&self) -> anyhow::Result<Option<Record>> {
        let path = self.0.join("state.json");
        match path.symlink_metadata() {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
            Ok(_) => {}
        }
        let uid = unsafe { libc::geteuid() };
        let read = link_files::fs::read_trusted(
            &path,
            link_files::fs::Trust::alone(&[uid]),
            MAX_STATE,
            "a guest service's",
        )?;
        let record: Record = link_files::saved::parse_json(read.text.as_bytes())?;
        Ok(Some(record))
    }
    pub fn update<T>(
        &self,
        change: impl FnOnce(&mut Option<Record>) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let _lock = self.lock("state.lock", true)?;
        let mut record = self.load()?;
        let result = change(&mut record)?;
        if let Some(record) = record {
            let bytes = link_files::saved::print_json(&record)?;
            anyhow::ensure!(
                bytes.len() as u64 <= MAX_STATE,
                "guest service state exceeds its limit"
            );
            link_files::write_private(&self.0.join("state.json"), &bytes)?;
        }
        Ok(result)
    }
    /// Where `role`'s own errors go, a file beside the record, emptied as
    /// the role starts: a detached program has no terminal to say them on.
    pub fn stderr_of(&self, role: &str) -> std::io::Result<std::process::Stdio> {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(self.0.join(format!("{role}.stderr")))?;
        Ok(std::process::Stdio::from(file))
    }
    /// What `role` last said on its stderr, its last [`link_format::said_bytes`] bytes,
    /// for the error of a failure it caused; why it can't be read when it
    /// can't.
    pub fn stderr_tail(&self, role: &str) -> String {
        use std::io::{Read, Seek, SeekFrom};
        let read = || -> std::io::Result<Vec<u8>> {
            let mut file = std::fs::File::open(self.0.join(format!("{role}.stderr")))?;
            let length = file.metadata()?.len();
            file.seek(SeekFrom::Start(
                length.saturating_sub(link_format::said_bytes() as u64),
            ))?;
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes)?;
            Ok(bytes)
        };
        match read() {
            Ok(bytes) => link_format::said_as_written(&bytes),
            Err(error) => format!("its errors couldn't be read: {error}"),
        }
    }
    pub fn lock(&self, name: &str, wait: bool) -> anyhow::Result<File> {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(self.0.join(name))?;
        let deadline = Instant::now() + CONTROL_TIMEOUT;
        loop {
            // SAFETY: this live descriptor names the non-replaced private lock file.
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
                return Ok(file);
            }
            let error = std::io::Error::last_os_error();
            if !wait
                || error.raw_os_error() != Some(libc::EWOULDBLOCK)
                || Instant::now() >= deadline
            {
                return Err(error.into());
            }
            poll();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A process number is its own until it's reaped, then no one's, and
    /// one started at another time is another's.
    #[test]
    fn a_process_ends_before_its_number_is_free() {
        let home = link_test_kit::TempDir::new("identity-stands");
        let mut child = link_test_kit::env::command("sleep", &home)
            .arg("300")
            .spawn()
            .unwrap();
        let mut identity = Identity::of(child.id()).unwrap();
        assert_eq!(identity.stands().unwrap(), Stands::Runs);
        child.kill().unwrap();
        link_test_kit::eventually("the process to end", Duration::from_secs(10), || {
            identity.stands().unwrap() == Stands::Ended
        });
        identity.ticks += 1;
        assert_eq!(identity.stands().unwrap(), Stands::Replaced);
        child.wait().unwrap();
        assert_eq!(identity.stands().unwrap(), Stands::Gone);
    }

    /// A session is every group of it, and one `/proc` doesn't list
    /// (`hidepid=2`) is never told empty while the kernel has it.
    #[test]
    fn a_session_the_kernel_has_and_proc_hides_is_never_empty() {
        let home = link_test_kit::TempDir::new("identity-session");
        let mut command = link_test_kit::env::command("sleep", &home);
        command.arg("300");
        let mut child = link_test_kit::ChildGroup::spawn_session(&mut command).unwrap();
        let identity = Identity::of(child.id()).unwrap();
        assert_eq!(identity.session().unwrap(), [child.id()]);
        let hidden = home.join("proc");
        std::fs::create_dir(&hidden).unwrap();
        let said = identity.session_in(&hidden).unwrap_err().to_string();
        assert!(said.contains("hidepid"), "{said}");
        assert!(identity.hidden_in(&hidden) && !identity.hidden());
        child.stop();
        assert!(!identity.hidden_in(&hidden));
        assert!(identity.session_in(&hidden).unwrap().is_empty());
    }

    /// Where `/proc` keeps other users' processes to themselves
    /// (`hidepid=1`), one whose `stat` is refused never keeps a group from
    /// being told empty, unless the kernel says it's in it.
    #[test]
    fn a_process_that_is_hidden_is_passed_over_unless_it_is_in_the_group() {
        let refused = || Err(std::io::Error::from_raw_os_error(libc::EPERM));
        // SAFETY: a plain getter.
        let group = u32::try_from(unsafe { libc::getpgrp() }).unwrap();
        let mut leader = Identity {
            pid: group,
            ticks: 0,
            boot: String::new(),
        };
        assert!(leader.leads(std::process::id(), refused()).unwrap());
        leader.pid = u32::MAX;
        assert!(!leader.leads(std::process::id(), refused()).unwrap());
    }
}
