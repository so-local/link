//! An agent's installs of a harness that nothing runs any more, removed: a
//! new adapter installs its harness beside the one before ([`programs`]),
//! and a harness is a gigabyte or more.
//!
//! [`programs`]: super::programs

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs::File;
use std::path::Path;

use link_files::nofollow::Dir;

use super::programs::{remove_staged, staged_name};

/// Removes every install beside `target`, one agent's install of a harness
/// now, that no process of this user runs, with what a stopped install left
/// in `staging` and what a stopped publication left beside `target`. Each
/// is removed holding its lock, in folder `locks`, so one being installed is
/// never touched. Returns how many installs went.
pub(super) fn remove(target: &Path, locks: &Path, staging: &Path) -> anyhow::Result<usize> {
    let (Some(parent), Some(current)) = (target.parent(), target.file_name()) else {
        return Ok(0);
    };
    let mut others = names(locks)?;
    for name in names(parent)? {
        match link_files::layout::is_temporary(&name) {
            true if maker_is_gone(&name) => remove_folder(parent, &name)?,
            true => {}
            false => {
                others.insert(name);
            }
        }
    }
    others.retain(|name| OsStr::new(name) != current && is_version(name));
    let mut removed = 0;
    for name in others {
        let path = parent.join(&name);
        let staged = staging.join(staged_name(&path));
        if !is_there(&path)? && !is_there(&staged)? {
            continue;
        }
        let lock = locks.join(&name);
        let held = match File::open(&lock) {
            Ok(lock) if link_files::fs::try_lock(&lock)? => lock,
            // It's being installed now.
            Ok(_) => continue,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => link_files::lock_file(&lock)?,
            Err(err) => return Err(err.into()),
        };
        if in_use(&name)? {
            continue;
        }
        remove_staged(&staged)?;
        if is_there(&path)? {
            remove_folder(parent, &name)?;
            removed += 1;
        }
        drop(held);
    }
    Ok(removed)
}

/// The names in folder `dir`; none when it isn't there.
fn names(dir: &Path) -> anyhow::Result<BTreeSet<String>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(err) => return Err(err.into()),
    };
    entries
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect()
}

/// Whether `name` names an install: its adapter's SHA-256.
fn is_version(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_there(path: &Path) -> anyhow::Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err.into()),
    }
}

fn remove_folder(parent: &Path, name: &str) -> anyhow::Result<()> {
    Ok(Dir::open_unlinked(parent)?.remove_all(OsStr::new(name))?)
}

/// Whether the process that made temporary folder `name` has ended
/// ([`link_files::layout::temporary_name`]: its ID is before the last dash).
/// One whose ID another process has now stays until that one ends too.
fn maker_is_gone(name: &str) -> bool {
    let maker = name.rsplit('-').nth(1).and_then(|id| id.parse().ok());
    maker.is_some_and(|id: libc::pid_t| {
        // SAFETY: signal 0 only asks whether the process is there.
        let there = unsafe { libc::kill(id, 0) } == 0;
        !there && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
    })
}

/// Whether a process of this user runs from the install named `version`, or
/// was given it: its program, folder, arguments, variables or, in a
/// sandbox, what's mounted for it names it. What another user's process or
/// a guarded one refuses to say is no answer; its arguments always are.
#[cfg(target_os = "linux")]
fn in_use(version: &str) -> anyhow::Result<bool> {
    use std::os::unix::ffi::OsStrExt;
    let named = |bytes: &[u8]| {
        bytes
            .windows(version.len())
            .any(|part| part == version.as_bytes())
    };
    for entry in std::fs::read_dir("/proc")? {
        let process = entry?;
        if !process
            .file_name()
            .as_bytes()
            .iter()
            .all(u8::is_ascii_digit)
        {
            continue;
        }
        let process = process.path();
        let linked = ["exe", "cwd"].iter().any(|name| {
            std::fs::read_link(process.join(name)).is_ok_and(|to| named(to.as_os_str().as_bytes()))
        });
        let said = ["cmdline", "environ", "mountinfo"]
            .iter()
            .any(|name| std::fs::read(process.join(name)).is_ok_and(|text| named(&text)));
        if linked || said {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether a process runs from the install named `version`: its arguments
/// name it, as `ps` lists every one.
#[cfg(not(target_os = "linux"))]
fn in_use(version: &str) -> anyhow::Result<bool> {
    let listed = link_secretive::process::command("/bin/ps")
        .args(["-A", "-ww", "-o", "args="])
        .output()?;
    anyhow::ensure!(listed.status.success(), "ps failed ({})", listed.status);
    Ok(String::from_utf8_lossy(&listed.stdout).contains(version))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Installs {
        _root: link_test_kit::TempDir,
        parent: PathBuf,
        locks: PathBuf,
        staging: PathBuf,
    }

    impl Installs {
        fn new(name: &str) -> Self {
            let root = link_test_kit::TempDir::new(name);
            let at = root.canonicalize().unwrap();
            let made = Installs {
                parent: at.join("programs"),
                locks: at.join("locks"),
                staging: at.join("staging"),
                _root: root,
            };
            for folder in [&made.parent, &made.locks, &made.staging] {
                std::fs::create_dir(folder).unwrap();
            }
            made
        }

        /// An install of the adapter whose bytes are `adapter`.
        fn install(&self, adapter: &str) -> PathBuf {
            let target = self.parent.join(self.version(adapter));
            std::fs::create_dir_all(target.join("bin")).unwrap();
            std::fs::write(self.locks.join(self.version(adapter)), "").unwrap();
            target
        }

        /// Its name, no other test's: a process anywhere that names it
        /// keeps it.
        fn version(&self, adapter: &str) -> String {
            link_digest::sha256(format!("{adapter} {}", self.parent.display()).as_bytes())
        }

        fn remove(&self, target: &Path) -> usize {
            remove(target, &self.locks, &self.staging).unwrap()
        }
    }

    /// An earlier install goes once nothing runs it, and what was left of
    /// one that stopped halfway; the one in use now stays, whoever's.
    #[test]
    fn an_install_nothing_runs_is_removed_and_the_current_one_kept() {
        let installs = Installs::new("old-installs");
        let (old, now) = (installs.install("old"), installs.install("now"));
        // An install stopped before it published anything: its lock and its
        // staging are all there is.
        let stopped = installs.parent.join(installs.version("stopped"));
        std::fs::write(installs.locks.join(installs.version("stopped")), "").unwrap();
        let staged = installs.staging.join(staged_name(&stopped));
        std::fs::create_dir(&staged).unwrap();
        let another = installs.staging.join("another-agents");
        std::fs::create_dir(&another).unwrap();
        assert_eq!(installs.remove(&now), 1);
        assert!(!old.exists() && !staged.exists());
        assert!(now.join("bin").exists() && another.exists());
        assert_eq!(installs.remove(&now), 0);
    }

    /// One a process runs from stays until that process ends.
    #[test]
    fn an_install_a_process_runs_from_stays_until_it_ends() {
        let installs = Installs::new("old-installs-running");
        let (old, now) = (installs.install("old"), installs.install("now"));
        let program = old.join("bin/lasting");
        link_test_kit::copy_program(Path::new("/bin/sleep"), &program).unwrap();
        let mut command = link_test_kit::env::command(&program, &installs.parent);
        command.arg("300");
        let running = link_test_kit::ChildGroup::spawn(&mut command).unwrap();
        assert_eq!(installs.remove(&now), 0);
        assert!(program.exists());
        drop(running);
        assert_eq!(installs.remove(&now), 1);
        assert!(!old.exists());
    }

    /// One being installed holds its lock, and stays, its staging too.
    #[test]
    fn an_install_under_way_is_left_alone() {
        let installs = Installs::new("old-installs-locked");
        let (other, now) = (installs.install("other"), installs.install("now"));
        let staged = installs.staging.join(staged_name(&other));
        std::fs::create_dir(&staged).unwrap();
        let lock = link_files::lock_file(&installs.locks.join(installs.version("other"))).unwrap();
        assert_eq!(installs.remove(&now), 0);
        assert!(other.exists() && staged.exists());
        drop(lock);
        assert_eq!(installs.remove(&now), 1);
        assert!(!staged.exists());
    }

    /// A publication's copy goes once the process that made it has ended,
    /// as one cut off by a full disk leaves it, and never before.
    #[test]
    fn a_half_made_copy_goes_once_its_maker_ended() {
        let installs = Installs::new("old-installs-copies");
        let now = installs.install("now");
        let mine = installs.parent.join(link_files::layout::temporary_name());
        std::fs::create_dir(&mine).unwrap();
        let mut ended = link_test_kit::env::command("true", &installs.parent)
            .spawn()
            .unwrap();
        let id = ended.id();
        ended.wait().unwrap();
        let made = link_files::layout::temporary_name();
        let theirs = made.replace(&format!("-{}-", std::process::id()), &format!("-{id}-"));
        let theirs = installs.parent.join(theirs);
        std::fs::create_dir_all(theirs.join("half")).unwrap();
        installs.remove(&now);
        assert!(mine.exists() && !theirs.exists());
    }
}
