//! Changing the programs in `lnk`'s folder: one `lnk` of a home at a time,
//! each downloading into a folder of its own there, which goes when it
//! ends. What one killed partway left goes with the next.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use link_format::{Command, Note, Report, Version, WithinExt, phrase, prose, sentence};

/// How long a command waits for another `lnk` to finish changing the
/// programs, before it's refused.
const WAIT: Duration = Duration::from_secs(60);

/// Why a work folder was made, its name's beginning.
pub(crate) const UPGRADE: &str = "lnk-upgrade";
pub(crate) const INSTALL: &str = "lnk-install";
pub(crate) const ADD: &str = "lnk-add";

/// Held while a home's `lnk` changes its programs, and what's pinned with
/// them: the next one there waits. Its lock is the safe's, which nothing
/// sandboxed opens; the programs' folder may be read by anyone it was
/// granted to, so locking that would let them keep every `lnk` waiting.
pub(crate) struct Changing {
    dir: PathBuf,
    _held: link_files::saved::Held,
}

impl Changing {
    /// Waits for its turn, saying so. One whose own program another
    /// replaced or removed meanwhile is refused: it would undo that. A
    /// refusal names `again`, the command that waited.
    pub(crate) fn begin(again: Command) -> Result<Changing, Report> {
        let exe = crate::this_lnk()?;
        let dir = exe.parent().within("finding lnk's folder")?.to_path_buf();
        let home = link_files::layout::Hidden::Upgrades
            .at_default(&link_files::try_installation_dir().within("finding Link's folder")?);
        let taken = |until| link_files::saved::lock_until(&home, until);
        let first = taken(Instant::now())?;
        let waited = first.is_none();
        let held = match first {
            Some(held) => Some(held),
            None => {
                link_format::aside(Note(sentence!(
                    "Waiting for another lnk to finish changing the installed programs."
                )));
                taken(Instant::now() + WAIT)?
            }
        };
        let Some(held) = held else {
            return Err(busy(again));
        };
        if !exe.is_file() {
            return Err(removed());
        }
        let current = link_version::version();
        if waited && !crate::version_of(&exe).is_ok_and(|found| found == current) {
            return Err(replaced(&current, again));
        }
        Ok(Changing { dir, _held: held })
    }

    /// Removes the work folders killed `lnk`s left. One still locked is
    /// another home's, at work in the same programs' folder.
    pub(crate) fn sweep(&self) {
        sweep(&self.dir);
    }
}

fn sweep(dir: &Path) {
    for work in left_in(dir) {
        // Locked, and still the one there: another may have been made at its
        // path since it was opened.
        let taken = std::fs::File::open(&work).and_then(|dir| {
            Ok((
                link_files::fs::try_lock(&dir)? && still_at(&dir, &work)?,
                dir,
            ))
        });
        match taken {
            Ok((false, _)) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => link_format::aside_failed(&format!("remove {}", work.display()), &err),
            Ok((true, _held)) => {
                link_format::aside_unless_missing(&work, std::fs::remove_dir_all(&work));
            }
        }
    }
}

/// Whether the folder `held` is the one at `path`.
fn still_at(held: &std::fs::File, path: &Path) -> std::io::Result<bool> {
    let held = held.metadata()?;
    match path.symlink_metadata() {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        there => there.map(|there| (there.dev(), there.ino()) == (held.dev(), held.ino())),
    }
}

/// Another `lnk` kept its turn past [`WAIT`].
fn busy(again: Command) -> Report {
    Report::error(sentence!(
        "Nothing was changed: another lnk is still changing the installed programs."
    ))
    .next(again, phrase!("run it again once the other ends"))
}

/// Another `lnk` replaced this one, which was `current`.
fn replaced(current: &link_version::Version, again: Command) -> Report {
    Report::error(sentence!(
        "Nothing was changed: another lnk replaced this one, {}, while it waited.",
        Version::new(current.to_string())
    ))
    .next(again, phrase!("run it again, with the lnk installed now"))
}

/// Another `lnk` removed this one: no command of `lnk`'s is left to name.
fn removed() -> Report {
    Report::error(sentence!(
        "Nothing was changed: another lnk removed this one while it waited."
    ))
    .why(prose!(
        "There is no lnk here to run anymore: install it again if you still want it."
    ))
}

/// Each work folder in `dir`, by its name: why it was made and a number.
fn left_in(dir: &Path) -> Vec<PathBuf> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        // Gone with the rest of Link's as it was uninstalled.
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(err) => {
            link_format::aside_failed(&format!("list {}", dir.display()), &err);
            return Vec::new();
        }
    };
    let ours = |name: &str| {
        [UPGRADE, INSTALL, ADD].iter().any(|why| {
            name.strip_prefix(why)
                .and_then(|rest| rest.strip_prefix('-'))
                .and_then(|rest| rest.rsplit('-').next())
                .is_some_and(|number| number.parse::<u32>().is_ok())
        })
    };
    entries
        .flatten()
        .filter(|entry| entry.file_name().to_str().is_some_and(ours))
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect()
}

/// Makes `path`, a new folder only this user reads.
pub(crate) fn private_dir(path: &Path) -> std::io::Result<()> {
    std::os::unix::fs::DirBuilderExt::mode(&mut std::fs::DirBuilder::new(), 0o700).create(path)
}

/// A work folder beside the programs, private to this user, removed with
/// all it holds when dropped.
pub(crate) struct Work {
    path: PathBuf,
    /// Locked while it's in use, which the system ends with its `lnk`.
    _held: std::fs::File,
}

impl Work {
    /// What killed `lnk`s left there goes first ([`sweep`]).
    pub(crate) fn new(dir: &Path, why: &str) -> anyhow::Result<Work> {
        sweep(dir);
        let path = dir.join(format!("{why}-{}", std::process::id()));
        let making = || format!("making {} to download into", path.display());
        // Another home's sweep may take it for one left before it's locked:
        // it's made again until the folder locked is the one there.
        loop {
            private_dir(&path).within(making())?;
            let held = match std::fs::File::open(&path) {
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                opened => opened.within(making())?,
            };
            link_files::fs::lock(&held).within(making())?;
            if still_at(&held, &path).within(making())? {
                return Ok(Work { path, _held: held });
            }
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        link_format::aside_unless_missing(&self.path, std::fs::remove_dir_all(&self.path));
    }
}

#[cfg(test)]
mod tests {
    use link_format::cmd;

    use super::*;

    /// A work folder just made is never taken for one a killed `lnk` left,
    /// though another home's `lnk` sweeps the same folder as it's made.
    #[test]
    fn a_work_folder_being_made_is_never_swept() {
        use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
        let dir = link_test_kit::TempDir::new("changing-swept");
        let done = AtomicBool::new(false);
        let lost = std::thread::scope(|threads| {
            threads.spawn(|| {
                while !done.load(Relaxed) {
                    sweep(&dir);
                }
            });
            let lost = (0..3000)
                .map(|_| Work::new(&dir, INSTALL).map(|work| work.path().is_dir()))
                .filter(|made| !matches!(made, Ok(true)))
                .count();
            done.store(true, Relaxed);
            lost
        });
        assert_eq!(lost, 0);
        assert!(left_in(&dir).is_empty());
    }

    /// The next download clears what a killed one left, part of a program
    /// and all, its number this process's too; one a living `lnk` holds
    /// stays, and no link is followed.
    #[test]
    fn the_next_download_clears_what_a_killed_one_left() {
        let dir = link_test_kit::TempDir::new("changing-left");
        let folder = |name: &str| {
            let folder = dir.join(name);
            std::fs::create_dir(&folder).unwrap();
            std::fs::write(folder.join("lnk-agent"), "part of a program").unwrap();
            folder
        };
        let killed = folder("lnk-install-999999999");
        let reused = folder(&format!("lnk-install-{}", std::process::id()));
        let living = folder("lnk-add-1");
        let held = std::fs::File::open(&living).unwrap();
        link_files::fs::lock(&held).unwrap();
        let outside = folder("outside");
        let link = dir.join("lnk-upgrade-2");
        std::os::unix::fs::symlink(&outside, &link).unwrap();

        let work = Work::new(&dir, INSTALL).unwrap();
        assert!(!killed.exists(), "what a killed one left stays");
        assert_eq!(work.path(), reused);
        assert!(!reused.join("lnk-agent").exists());
        assert!(living.join("lnk-agent").is_file());
        assert!(link.symlink_metadata().unwrap().is_symlink());
        assert!(outside.join("lnk-agent").is_file());
    }

    /// A refusal names the command that waited, never another, and none
    /// once there is no `lnk` left to run it.
    #[test]
    fn a_refusal_names_a_command_that_works_from_there() {
        let uninstall = || cmd!("lnk uninstall");
        let current = link_version::version();
        for refusal in [busy(uninstall()), replaced(&current, uninstall())] {
            let next: Vec<_> = refusal.next.0.iter().map(|n| n.command.text()).collect();
            assert_eq!(next, ["lnk uninstall"]);
        }
        assert!(removed().next.0.is_empty());
    }
}
