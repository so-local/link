//! Folders of copies a run holds while it uses them, and what's done with
//! those a killed run left. What says one is in use is a lock file, never
//! the folder: a network file system locks only what's opened for writing,
//! which a folder can't be.

use std::fs::File;
use std::path::Path;
use std::time::Duration;

/// `folder`'s lock file, opened: beside it, or, for one in Link's settings,
/// in the runtime folder (`link_files::lock_path`).
fn opened(folder: &Path) -> anyhow::Result<File> {
    use std::os::unix::fs::OpenOptionsExt as _;
    let lock = link_files::lock_path(folder)?;
    if let Some(locks) = lock.parent()
        && Some(locks) != folder.parent()
    {
        link_files::create_private_dir(locks)?;
    }
    Ok(File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(lock)?)
}

/// Holds `folder` until what's returned is dropped.
pub fn hold(folder: &Path) -> anyhow::Result<File> {
    let held = opened(folder)?;
    link_files::fs::lock(&held)?;
    Ok(held)
}

/// `folder` removed, then its lock file. A failure is said.
pub fn remove(folder: &Path) {
    link_format::aside_unless_missing(folder, std::fs::remove_dir_all(folder));
    match link_files::lock_path(folder) {
        Ok(lock) => link_format::aside_unless_missing(&lock, std::fs::remove_file(&lock)),
        Err(err) => link_format::aside_failed(&format!("remove {}'s lock", folder.display()), &err),
    }
}

/// `remove`s each of this user's folders in `all` that's `ours`, was made
/// longer than `new` ago, and is held by no run. It's never why a run
/// fails: what couldn't be looked at is said.
pub fn sweep(all: &Path, new: Duration, ours: impl Fn(&Path) -> bool, remove: impl Fn(&Path)) {
    let entries = match std::fs::read_dir(all) {
        Ok(entries) => entries,
        Err(err) => return link_format::aside_failed(&format!("read {}", all.display()), &err),
    };
    for entry in entries {
        let left = match entry {
            Ok(entry) => entry.path(),
            Err(err) => return link_format::aside_failed(&format!("read {}", all.display()), &err),
        };
        if !ours(&left) {
            continue;
        }
        match unheld(&left, new) {
            Ok(None) => {}
            // Held until it's gone, so no other takes it for its own.
            Ok(Some(_held)) => remove(&left),
            Err(err) if link_files::fs::missing(&err) => {}
            Err(err) => link_format::aside_failed(&format!("remove {}", left.display()), &err),
        }
    }
}

/// `folder`'s lock, taken: none when it isn't this user's folder, was made
/// less than `new` ago, or is held.
fn unheld(folder: &Path, new: Duration) -> anyhow::Result<Option<File>> {
    use std::os::unix::fs::MetadataExt as _;
    let there = folder.symlink_metadata()?;
    // SAFETY: geteuid has no failure.
    let own = there.is_dir() && there.uid() == unsafe { libc::geteuid() };
    let old = there.modified()?.elapsed().is_ok_and(|since| since >= new);
    if !own || !old {
        return Ok(None);
    }
    let held = opened(folder)?;
    Ok(link_files::fs::try_lock(&held)?.then_some(held))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a run stopped at its question left goes with the next one;
    /// another run's, still held, and one just made stay.
    #[test]
    fn a_copy_no_run_holds_is_removed_by_the_next() {
        let all = link_test_kit::TempDir::new("env-left");
        let at = |name: &str| all.join(name);
        for name in ["asked-left", "asked-held", "other-left"] {
            std::fs::create_dir(at(name)).unwrap();
        }
        let held = hold(&at("asked-held")).unwrap();
        let ours = |left: &Path| {
            let name = left.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("asked-")
        };
        sweep(&all, Duration::from_secs(60), ours, remove);
        assert!(at("asked-left").exists(), "just made");
        sweep(&all, Duration::ZERO, ours, remove);
        assert!(at("asked-held").exists() && at("other-left").exists());
        assert!(!at("asked-left").exists() && !at("asked-left.lock").exists());
        drop(held);
        sweep(&all, Duration::ZERO, ours, remove);
        assert!(!at("asked-held").exists() && !at("asked-held.lock").exists());
    }

    /// A folder is held by a file opened for writing: a network file system
    /// refuses to lock one that isn't, and a folder can't be.
    #[test]
    fn what_holds_a_folder_is_open_for_writing() {
        let all = link_test_kit::TempDir::new("env-held");
        let folder = all.join("copy");
        std::fs::create_dir(&folder).unwrap();
        let held = hold(&folder).unwrap();
        std::io::Write::write_all(&mut &held, b"held").unwrap();
        assert!(link_files::fs::try_lock(&File::open(&folder).unwrap()).unwrap());
        assert!(unheld(&folder, Duration::ZERO).unwrap().is_none());
    }

    /// A folder that can't be read is said, and the run goes on.
    #[test]
    fn a_sweep_that_fails_is_only_said() {
        let all = link_test_kit::TempDir::new("env-unread");
        sweep(
            &all.join("missing"),
            Duration::ZERO,
            |_| true,
            |_| panic!("nothing is there"),
        );
    }
}
