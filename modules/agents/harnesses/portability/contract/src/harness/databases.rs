//! A SQLite database another process may be writing, copied whole as
//! files: it's never opened where it is, since SQLite writes a database's
//! shared memory beside it as it opens it, even read only.

use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How often a database that changes as it's copied is copied again, and
/// how long each try waits for it to settle.
const TRIES: u32 = 50;
const SETTLE: Duration = Duration::from_millis(100);

/// What a database's files are named after its own name: itself, its
/// write-ahead log and its rollback journal.
const ENDS: [&str; 3] = ["", "-wal", "-journal"];

/// The file beside `path` whose name is its own and then `end`.
pub fn beside(path: &Path, end: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    PathBuf::from(name)
}

/// `live`'s files copied beside each other to `held`, all of one moment:
/// again until none changed while it was copied, a missing one among
/// them. An error for a database that's missing or never settles. The
/// original's files stay as they were.
pub fn copy_whole(live: &Path, held: &Path) -> Result<()> {
    copy_with(live, held, TRIES, || {})
}

/// [`copy_whole`], `copied` run after each try's copy.
#[expect(clippy::disallowed_methods, reason = "backs off before copying again")]
fn copy_with(live: &Path, held: &Path, tries: u32, mut copied: impl FnMut()) -> Result<()> {
    for _ in 0..tries {
        let before = stamps(live)?;
        copy_files(live, held)?;
        copied();
        if before[0].is_some() && before == stamps(live)? {
            return Ok(());
        }
        std::thread::sleep(SETTLE);
    }
    Err(Error::other(format!(
        "{} is missing, or kept changing as it was copied",
        live.display()
    )))
}

/// Removes a copy [`copy_whole`] made at `held`, and the shared memory
/// SQLite made beside it.
pub fn remove_copy(held: &Path) {
    for end in ENDS.into_iter().chain(["-shm"]) {
        let path = beside(held, end);
        link_format::aside_unless_missing(&path, std::fs::remove_file(&path));
    }
}

/// `live`'s files as they are now, copied to `held` in place of all an
/// earlier try left there: a log since folded in would be replayed over
/// the newer file.
pub fn copy_files(live: &Path, held: &Path) -> Result<()> {
    for end in ENDS {
        let to = beside(held, end);
        match std::fs::remove_file(&to) {
            Err(err) if err.kind() != ErrorKind::NotFound => {
                return Err(named("removing", &to, err));
            }
            _ => {}
        }
        let from = beside(live, end);
        match copy_file(&from, &to) {
            // A log goes as it's folded in, and the database itself as
            // it's replaced, at any moment: the stamps then differ.
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => return Err(named("copying", &from, err)),
            Ok(_) => {}
        }
    }
    Ok(())
}

/// File `from` copied to `to`, with its mode. Anything else at `from`, such
/// as a pipe, is refused at once: opening one would wait for its writer.
fn copy_file(from: &Path, to: &Path) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut from = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(from)?;
    let held = from.metadata()?;
    if !held.is_file() {
        return Err(Error::new(ErrorKind::InvalidInput, "it isn't a file"));
    }
    let mut to = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(to)?;
    std::io::copy(&mut from, &mut to)?;
    to.set_permissions(held.permissions())
}

/// What tells one state of a file from another: which file it is, its
/// length, and when its contents and the file itself last changed.
pub type Stamp = (u64, u64, (i64, i64), (i64, i64));

/// The stamp of each of `live`'s files: none for one that isn't there.
pub fn stamps(live: &Path) -> Result<[Option<Stamp>; 3]> {
    use std::os::unix::fs::MetadataExt;
    let mut stamps = [None; 3];
    for (stamp, end) in stamps.iter_mut().zip(ENDS) {
        let path = beside(live, end);
        *stamp = match std::fs::metadata(&path) {
            Ok(m) => Some((
                m.ino(),
                m.len(),
                (m.mtime(), m.mtime_nsec()),
                (m.ctime(), m.ctime_nsec()),
            )),
            Err(err) if err.kind() == ErrorKind::NotFound => None,
            Err(err) => return Err(named("reading", &path, err)),
        };
    }
    Ok(stamps)
}

fn named(doing: &str, path: &Path, err: Error) -> Error {
    Error::new(err.kind(), format!("{doing} {}: {err}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Anything but a file where a database's own files go is refused at
    /// once: a pipe there is never waited on.
    #[test]
    fn a_pipe_beside_a_database_is_refused_not_waited_on() {
        for end in ENDS {
            let dir = link_test_kit::TempDir::new("databases-pipe");
            let (live, held) = (dir.join("live"), dir.join("held"));
            if !end.is_empty() {
                std::fs::write(&live, "a database").unwrap();
            }
            let pipe = beside(&live, end);
            let pipe = std::ffi::CString::new(pipe.as_os_str().as_encoded_bytes()).unwrap();
            // SAFETY: the path is a string that ends, made just above.
            assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
            let (told, copied) = std::sync::mpsc::channel();
            std::thread::spawn(move || told.send(copy_whole(&live, &held)));
            let copied = copied
                .recv_timeout(std::time::Duration::from_secs(10))
                .unwrap_or_else(|_| panic!("a pipe at {end:?} was waited on"));
            assert!(copied.is_err(), "{end:?}");
        }
    }

    /// A database written to and its log folded in while it was copied is
    /// copied again: never a file of one moment beside a log of another.
    #[test]
    fn a_database_that_changes_as_its_copied_is_copied_again() {
        let dir = link_test_kit::TempDir::new("databases-changing");
        let (live, held) = (dir.join("live"), dir.join("held"));
        std::fs::write(&live, "old").unwrap();
        std::fs::write(beside(&live, "-wal"), "its log").unwrap();
        let mut copies = 0;
        copy_with(&live, &held, 3, || {
            copies += 1;
            if copies == 1 {
                std::fs::write(&live, "old and its log").unwrap();
                std::fs::remove_file(beside(&live, "-wal")).unwrap();
            }
        })
        .unwrap();
        assert_eq!(std::fs::read_to_string(&held).unwrap(), "old and its log");
        assert!(!beside(&held, "-wal").exists());
        assert_eq!(copies, 2);
    }

    /// One that never settles, or isn't there, is an error naming it.
    #[test]
    fn a_database_that_never_settles_is_an_error() {
        let dir = link_test_kit::TempDir::new("databases-unsettled");
        let (live, held) = (dir.join("live"), dir.join("held"));
        let missing = copy_with(&live, &held, 1, || {}).unwrap_err();
        assert!(missing.to_string().contains(&live.display().to_string()));
        std::fs::write(&live, "x").unwrap();
        let mut length = 1;
        let changing = copy_with(&live, &held, 1, || {
            length += 1;
            std::fs::write(&live, "x".repeat(length)).unwrap();
        });
        assert!(changing.is_err());
    }
}
