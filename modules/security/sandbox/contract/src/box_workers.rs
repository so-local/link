//! The root launcher of an ordinary box. Packed boxes use their slot users;
//! computers keep the person's explicit keeper fallback.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, ensure};
use serde::{Deserialize, Serialize};

pub fn settings_path() -> &'static Path {
    static PATH: std::sync::LazyLock<PathBuf> =
        std::sync::LazyLock::new(|| link_files::layout::System::WorkerSettings.path());
    PATH.as_path()
}

pub fn program() -> &'static Path {
    static PATH: std::sync::LazyLock<PathBuf> =
        std::sync::LazyLock::new(|| link_files::layout::System::SandboxProgram.path());
    PATH.as_path()
}
pub const TEST_SETTINGS: &str = "LNK_TEST_WORKERS_SETTINGS";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Controller {
    pub uid: u32,
    pub gid: u32,
    pub groups: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Settings {
    Ordinary {
        controller: Controller,
    },
    /// Its slots are in the folder `slots`.
    Packed {
        slots: PathBuf,
    },
}

link_files::specification!(Settings, include_str!("box_workers.schema.toml"));

/// The folders a packed box may keep its slots under, in one of its own
/// there: `/run`, which lasts until the machine stops, and `/srv`, for what
/// a machine serves.
const HOLDS_SLOTS: [&str; 2] = ["/run", "/srv"];

/// What this machine's settings say, which only root writes; None where it
/// has none.
fn settings() -> anyhow::Result<Option<Settings>> {
    let path = link_secretive::test_var(TEST_SETTINGS)
        .map(PathBuf::from)
        .unwrap_or_else(|| settings_path().to_owned());
    settings_at(&path, owner())
}

/// [`settings`], as `path` holds them, which only root and `owner` write.
fn settings_at(path: &Path, owner: u32) -> anyhow::Result<Option<Settings>> {
    let trust = link_files::fs::Trust {
        owners: &[0, owner],
        deny_mode: 0o022,
        group: None,
        ancestors: true,
        no_link: true,
    };
    let read = match link_files::fs::read_trusted(path, trust, 4096, "the worker launcher") {
        Ok(read) => read,
        Err(err) if link_files::fs::missing(&err) => return Ok(None),
        Err(err) => return Err(err),
    };
    let settings = link_files::saved::parse_json(read.text.as_bytes())
        .context("reading the worker launcher")?;
    Ok(Some(settings))
}

/// Who may write the settings and the folder they name: root, and in a test
/// the test's own user.
fn owner() -> u32 {
    match link_secretive::test_var(TEST_SETTINGS) {
        // SAFETY: geteuid has no failure.
        Some(_) => unsafe { libc::geteuid() },
        None => 0,
    }
}

/// The folder a packed box keeps its slots in; None on any other machine. A
/// sandbox writes in its slot there, though the system's own `/run` may hold
/// it. Root's settings say so, never a specification, so no agent names one.
/// An error where anyone else could put another folder in its place.
pub fn slots() -> anyhow::Result<Option<PathBuf>> {
    if !cfg!(target_os = "linux") {
        return Ok(None);
    }
    let Some(Settings::Packed { slots }) = settings()? else {
        return Ok(None);
    };
    check_slots(&slots)?;
    Ok(Some(slots))
}

/// An error unless a packed box may keep its slots in `folder`: one of its
/// own in one of [`HOLDS_SLOTS`], where only root writes on the way to a slot.
pub fn check_slots(folder: &Path) -> anyhow::Result<()> {
    use std::path::Component;
    let plain = folder
        .components()
        .all(|part| matches!(part, Component::RootDir | Component::Normal(_)));
    // In a folder of its owner's there, never beside the system's services.
    let deep = HOLDS_SLOTS.iter().any(|holds| {
        folder
            .strip_prefix(holds)
            .is_ok_and(|rest| rest.iter().count() > 1)
    });
    ensure!(
        plain && deep,
        "{}: a packed box keeps its slots in a folder inside one of its own in {}, such as \
         {}/<name>/slots",
        folder.display(),
        HOLDS_SLOTS.join(" or "),
        HOLDS_SLOTS[1]
    );
    let trust = link_files::fs::Trust {
        owners: &[0, owner()],
        deny_mode: 0o022,
        group: None,
        ancestors: true,
        no_link: true,
    };
    match link_files::fs::check_folders(&folder.join("slot"), trust) {
        // Marked before the service that makes it starts.
        Err(err) if link_files::fs::missing(&err) => Ok(()),
        checked => checked,
    }
}

pub fn controller() -> anyhow::Result<Option<Controller>> {
    if !cfg!(target_os = "linux") {
        return Ok(None);
    }
    // Existing fake boxes replace init and sudo, not the host's accounts.
    // Worker integration stand-ins explicitly provide their launcher settings.
    if link_secretive::test_var(TEST_SETTINGS).is_none()
        && link_secretive::test_var(link_machine::machine::TEST_KIND_FILE).is_some()
    {
        return Ok(None);
    }
    let Some(settings) = settings()? else {
        if link_machine::machine::kind()?.is_box() {
            return Err(link_format::refused(anyhow::anyhow!(
                "this box has no worker launcher: lnk sandbox workers --install installs one"
            )));
        }
        return Ok(None);
    };
    match settings {
        Settings::Packed { .. } => Ok(None),
        Settings::Ordinary { controller } => {
            // Named box users already have separate non-sudo identities. Only
            // root's installed record and the passwd identity select that path;
            // USER, HOME and workload environment cannot claim the exception.
            let uid = unsafe { libc::geteuid() };
            let machine = crate::box_users::Places {
                root: "/".into(),
                owners: vec![0],
            };
            if uid != 0 && uid != controller.uid && is_box_user(&machine)? {
                return Ok(None);
            }
            Ok(Some(controller))
        }
    }
}

/// Whether the user this runs as, by the password file, is one of the box's
/// users in `places`.
fn is_box_user(places: &crate::box_users::Places) -> anyhow::Result<bool> {
    let Some(name) = link_machine::machine::user_name() else {
        return Ok(false);
    };
    if crate::box_users::check_name(&name).is_err() {
        return Ok(false);
    }
    Ok(crate::box_users::load(places, &name)?.is_some())
}

/// Whether this runs as the owner of the box in `places`, who alone reaches
/// its users' wires: root, or the user root's launcher record names, by ID,
/// never by `HOME`. With no such record, anyone but one of its users.
pub fn owns_box(places: &crate::box_users::Places) -> anyhow::Result<bool> {
    // SAFETY: geteuid has no failure.
    let uid = unsafe { libc::geteuid() };
    if uid == 0 {
        return Ok(true);
    }
    // A test's stand-in box never takes this machine's record for its own.
    let stand_in = link_secretive::test_var(TEST_SETTINGS).is_none()
        && [
            link_machine::machine::TEST_KIND_FILE,
            crate::box_users::TEST_ROOT,
        ]
        .iter()
        .any(|var| link_secretive::test_var(var).is_some());
    match if stand_in { None } else { settings()? } {
        Some(Settings::Ordinary { controller }) => Ok(uid == controller.uid),
        _ => Ok(!is_box_user(places)?),
    }
}

/// The root-owned helper. Only an already authorized controller can ask sudo;
/// no sudo rule is given to a worker. Preserve explicitly inherited descriptors
/// (the proxy's namespace handshake), as well as the child's given environment.
pub fn privileged(program: &Path) -> Command {
    // SAFETY: geteuid has no failure.
    if unsafe { libc::geteuid() } == 0 {
        link_secretive::process::command(program)
    } else {
        let mut command = link_secretive::process::command("/usr/bin/sudo");
        command
            .args(["-n", "-E", "-C", "2147483647", "--"])
            .arg(program);
        command
    }
}

/// What an install records, and what to say of it.
pub struct Installing {
    pub controller: Controller,
    /// Why the record that was here couldn't be read, so it's written anew.
    pub unread: Option<String>,
    /// Whether another user's record is kept, so who installs still
    /// launches nothing.
    pub another_keeps: bool,
}

/// The controller an install records: the one this machine records already,
/// unless it's the user installing again (their groups may have changed),
/// root, which is never kept, or a user with no account any more. Else who
/// installs: this process's user, or the one whose `sudo` it runs under,
/// never root for them. A record that can't be read is as none: only an
/// install puts it right.
pub fn to_install() -> anyhow::Result<Installing> {
    let me = current()?;
    let by = match me.uid {
        0 => invoker(Path::new("/proc"), std::process::id())?.unwrap_or(me),
        _ => me,
    };
    let (recorded, unread) = recorded(settings());
    let uid = by.uid;
    let controller = kept_or(by, recorded, |uid| {
        link_machine::machine::user_name_of(uid).is_some()
    });
    Ok(Installing {
        another_keeps: controller.uid != uid,
        controller,
        unread,
    })
}

/// The controller `read` records, and why it couldn't be read where it
/// couldn't.
fn recorded(read: anyhow::Result<Option<Settings>>) -> (Option<Controller>, Option<String>) {
    match read {
        Ok(Some(Settings::Ordinary { controller })) => (Some(controller), None),
        Ok(_) => (None, None),
        Err(err) => (None, Some(format!("{err:#}"))),
    }
}

/// `by`, who installs, unless another user who `exists` is recorded already.
fn kept_or(
    by: Controller,
    recorded: Option<Controller>,
    exists: impl Fn(u32) -> bool,
) -> Controller {
    match recorded {
        Some(kept) if kept.uid != 0 && kept.uid != by.uid && exists(kept.uid) => kept,
        _ => by,
    }
}

/// The user who started root's process `pid`: the nearest process above it
/// whose real user isn't root, as `sudo`'s own is its caller's. Read from
/// what the kernel keeps in `proc`, never from a variable, which whoever
/// starts a program sets. None where root started it all the way up.
fn invoker(proc: &Path, pid: u32) -> anyhow::Result<Option<Controller>> {
    let mut at = pid;
    loop {
        let path = proc.join(at.to_string()).join("status");
        let status = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        let numbers = |name: &str| -> anyhow::Result<Vec<u32>> {
            let line = status.lines().find_map(|line| line.strip_prefix(name));
            line.with_context(|| format!("no {name} in {}", path.display()))?
                .split_whitespace()
                .map(|n| n.parse().with_context(|| format!("in {}", path.display())))
                .collect()
        };
        let first = |name: &str| -> anyhow::Result<u32> {
            let found = numbers(name)?.first().copied();
            found.with_context(|| format!("no {name} in {}", path.display()))
        };
        let uid = first("Uid:")?;
        if at != pid && uid != 0 {
            let gid = first("Gid:")?;
            return Ok(Some(controlling(uid, gid, numbers("Groups:")?)));
        }
        at = first("PPid:")?;
        if at == 0 {
            return Ok(None);
        }
    }
}

/// `uid` with its groups, the primary `gid` first and each once.
fn controlling(uid: u32, gid: u32, mut groups: Vec<u32>) -> Controller {
    groups.retain(|g| *g != gid);
    groups.sort_unstable();
    groups.dedup();
    groups.insert(0, gid);
    Controller { uid, gid, groups }
}

pub fn current() -> anyhow::Result<Controller> {
    // SAFETY: these getters have no failure; getgroups fills the sized buffer.
    unsafe {
        let count = libc::getgroups(0, std::ptr::null_mut());
        ensure!(count >= 0, "reading the controller's groups");
        let mut groups = vec![0; count as usize];
        ensure!(
            libc::getgroups(count, groups.as_mut_ptr()) == count,
            "reading the controller's groups"
        );
        Ok(controlling(libc::geteuid(), libc::getegid(), groups))
    }
}

#[cfg(test)]
mod tests {
    use super::{Controller, controlling, current, invoker, kept_or, recorded, settings_at};

    fn user(uid: u32) -> Controller {
        controlling(uid, uid, vec![27, uid])
    }

    /// An install again, by root itself or by another user, keeps the box's
    /// user; theirs takes their groups as they are now; a root recorded by
    /// an earlier release is never kept.
    #[test]
    fn a_reinstall_keeps_the_recorded_controller() {
        let kept_or = |by, recorded| kept_or(by, recorded, |uid| uid != 1002);
        // A recorded user deleted since doesn't keep the box.
        assert_eq!(kept_or(user(1000), Some(user(1002))), user(1000));
        assert_eq!(kept_or(user(0), Some(user(1000))), user(1000));
        assert_eq!(kept_or(user(1001), Some(user(1000))), user(1000));
        let regrouped = controlling(1000, 1000, vec![27, 999]);
        assert_eq!(kept_or(regrouped.clone(), Some(user(1000))), regrouped);
        assert_eq!(kept_or(user(1000), Some(user(0))), user(1000));
        assert_eq!(kept_or(user(0), None), user(0));
    }

    /// A packed box's slots are inside a folder of its own in `/run` or
    /// `/srv`, never that folder itself, nor anywhere else.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_packed_boxs_slots_are_in_a_folder_of_its_own() {
        use super::{Path, check_slots};

        for kept in ["/run/my-box/slots", "/srv/my-box/slots"] {
            check_slots(Path::new(kept)).unwrap();
        }
        for refused in [
            "/run/slots",
            "/srv/slots",
            "/srv",
            "/var/my-box/slots",
            "/srv/my-box/../slots",
            "srv/my-box/slots",
        ] {
            let said = check_slots(Path::new(refused)).unwrap_err().to_string();
            assert!(said.contains("in /run or /srv"), "{refused}: {said}");
        }
    }

    /// A record that's junk is installed over, saying why.
    #[test]
    fn a_damaged_record_is_no_record() {
        let dir = link_test_kit::TempDir::new("junk-record");
        let path = dir.join("workers.json");
        std::fs::write(&path, "junk").unwrap();
        let (kept, unread) = recorded(settings_at(&path, current().unwrap().uid));
        assert_eq!(kept, None);
        assert!(unread.is_some_and(|why| why.contains("worker launcher")));
    }

    /// Under `sudo` the install is its caller's, by the kernel's record of
    /// the processes above it; started by root all the way up, no one's.
    #[test]
    fn a_sudo_install_records_the_user_who_ran_sudo() {
        let proc = link_test_kit::TempDir::new("invoker");
        let process = |pid: u32, parent: u32, uid: u32| {
            let folder = proc.join(pid.to_string());
            std::fs::create_dir_all(&folder).unwrap();
            let status = format!(
                "Name:\tx\nPPid:\t{parent}\nUid:\t{uid}\t0\t0\t0\nGid:\t{uid}\t0\t0\t0\nGroups:\t{uid} 27 \n"
            );
            std::fs::write(folder.join("status"), status).unwrap();
        };
        process(1, 0, 0);
        process(20, 1, 1000);
        process(30, 20, 1000);
        process(40, 30, 0);
        process(50, 1, 0);
        assert_eq!(invoker(proc.path(), 40).unwrap(), Some(user(1000)));
        assert_eq!(invoker(proc.path(), 50).unwrap(), None);
    }
}
