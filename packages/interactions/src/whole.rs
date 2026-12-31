//! A file that appears whole under its name, or not at all, and only if
//! nothing has that name: a temporary file beside it, linked into place.
//! Of all who try one name, one wins.

use std::ffi::OsStr;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::Instant;

use anyhow::Context;
use link_files::nofollow::{Dir, Locked};

use crate::constants::GOING_LOOK;

/// Whose file has the name now.
#[derive(Debug)]
pub(crate) enum Published {
    /// This one, still open and locked. Closing it lets go of the lock.
    Mine(std::fs::File),
    /// Another's, there first.
    Taken,
}

/// What a power cut may take. Never a file's bytes alone: a name whose
/// file is empty would be there for good.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lasts {
    /// The whole file, as if it had never been written.
    Whole,
    /// Nothing, once this returns.
    Always,
}

/// Puts `bytes` at `name` in `dir`, unless something is there. It's
/// synced first, and locked before anyone can see it, for as long as the file stays open.
pub(crate) fn publish(
    dir: &Dir,
    name: &str,
    bytes: &[u8],
    lasts: Lasts,
) -> std::io::Result<Published> {
    let temporary = link_files::layout::temporary_name();
    let temporary = OsStr::new(&temporary);
    let published = (|| {
        let mut file = step("create", || {
            let file = dir.create_new(temporary, 0o600)?;
            link_files::fs::lock(&file).map(|()| file)
        })?;
        step("write", || file.write_all(bytes))?;
        step("sync", || file.sync_all())?;
        match step("link", || dir.link(temporary, OsStr::new(name))) {
            Ok(()) => {}
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {
                // A network disk may say so of the link it has just made.
                if !same(dir, name, &file)? {
                    return Ok(Published::Taken);
                }
            }
            Err(err) => return Err(err),
        }
        if lasts == Lasts::Always {
            step("sync folder", || dir.sync_all())?;
        }
        Ok(Published::Mine(file))
    })();
    // The temporary name goes either way. Link's own sweep of old ones
    // takes one a crash left.
    match step("remove", || dir.remove_file(temporary)) {
        Err(err) if err.kind() != ErrorKind::NotFound => match published {
            Err(first) => Err(std::io::Error::new(
                first.kind(),
                format!("{first}; and removing its temporary file failed: {err}"),
            )),
            // It's in place all the same, so its caller goes on.
            Ok(published) => {
                link_format::aside_failed("remove a temporary file", &err);
                Ok(published)
            }
        },
        _ => published,
    }
}

/// The lock `how` of the folder `open` gives, tried until `until`: a
/// program that's halted may hold it for ever. `None` where another holds
/// it still. `there` gives the folder that has its name now.
pub(crate) fn lock<E: From<std::io::Error>>(
    how: libc::c_int,
    until: Instant,
    open: impl Fn() -> Result<Dir, E>,
    there: impl Fn() -> Result<Option<Dir>, E>,
) -> Result<Option<Locked>, E> {
    loop {
        let dir = open()?;
        match dir.lock(how | libc::LOCK_NB) {
            Ok(lock) => match there()? {
                Some(there) if same_folder(&there, &dir)? => return Ok(Some(lock)),
                // It went meanwhile, or another came in its place.
                _ => continue,
            },
            Err(err) if err.kind() == ErrorKind::WouldBlock => {}
            Err(err) => return Err(err.into()),
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(None);
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "the system says nothing as a lock comes free, and waiting for it has no limit"
        )]
        std::thread::sleep(left.min(GOING_LOOK));
    }
}

/// Whether `a` and `b` are one folder.
fn same_folder(a: &Dir, b: &Dir) -> std::io::Result<bool> {
    let (a, b) = (a.metadata()?, b.metadata()?);
    Ok((a.dev(), a.ino()) == (b.dev(), b.ino()))
}

/// Whether `name` in `dir` is the open file `file`.
fn same(dir: &Dir, name: &str, file: &std::fs::File) -> std::io::Result<bool> {
    let there = match dir.open_file(OsStr::new(name), libc::O_RDONLY, 0) {
        Ok(there) => there.metadata()?,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err),
    };
    let mine = file.metadata()?;
    Ok((there.dev(), there.ino()) == (mine.dev(), mine.ino()))
}

/// The folder `below` in `root`, made if it isn't there, so that no power
/// cut takes one that holds a synced file.
pub(crate) fn folder(root: &Path, below: &Path) -> anyhow::Result<Dir> {
    let at = root.join(below);
    let opening = || format!("opening {}", at.display());
    match Dir::open_unlinked(&at) {
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        folder => return folder.with_context(opening),
    }
    link_files::create_private_dir(&at).with_context(opening)?;
    for above in below.ancestors().skip(1) {
        step("sync folder", || {
            Dir::open_unlinked(&root.join(above))?.sync_all()
        })
        .with_context(opening)?;
    }
    Dir::open_unlinked(&at).with_context(opening)
}

/// Puts `bytes` at `name` in `dir` in place of what's there, and no power
/// cut takes it once this returns. For a file only one program writes at a
/// time.
pub(crate) fn replace(dir: &Dir, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    step("replace", || {
        dir.write_whole(OsStr::new(name), bytes, 0o600)
    })
}

/// Removes `name` from `dir`, if it's there.
pub(crate) fn remove(dir: &Dir, name: &str) -> std::io::Result<()> {
    match step("remove", || dir.remove_file(OsStr::new(name))) {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}

/// Does `act`, a change to a folder. Each passes here, so that a test sees
/// their order and stops a program at any one of them: from then on, it
/// changes nothing.
#[cfg(not(test))]
pub(crate) fn step<T>(
    _what: &'static str,
    act: impl FnOnce() -> std::io::Result<T>,
) -> std::io::Result<T> {
    act()
}

#[cfg(test)]
pub(crate) use faults::{killed_after, step, steps};

#[cfg(test)]
mod faults {
    use std::cell::{Cell, RefCell};

    thread_local! {
        /// How many more changes this thread may make.
        static LEFT: Cell<Option<usize>> = const { Cell::new(None) };
        /// Each change this thread made.
        static DONE: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    }

    /// The changes `program` makes, in order. No test here cuts the power,
    /// so this is how a sync that's left out is noticed.
    pub(crate) fn steps(program: impl FnOnce()) -> Vec<&'static str> {
        DONE.take();
        program();
        DONE.take()
    }

    pub(crate) fn step<T>(
        what: &'static str,
        act: impl FnOnce() -> std::io::Result<T>,
    ) -> std::io::Result<T> {
        match LEFT.get() {
            None => {}
            Some(0) => return Err(std::io::Error::other("this program was killed")),
            Some(left) => LEFT.set(Some(left - 1)),
        }
        DONE.with_borrow_mut(|done| done.push(what));
        act()
    }

    /// Runs `program`, killed once it has made `changes`. What it gives,
    /// and whether it was killed.
    pub(crate) fn killed_after<T>(changes: usize, program: impl FnOnce() -> T) -> (T, bool) {
        LEFT.set(Some(changes));
        let gave = program();
        let killed = LEFT.take() == Some(0);
        (gave, killed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> (link_test_kit::TempDir, Dir) {
        let root = link_test_kit::TempDir::new(name);
        let dir = Dir::open(root.path()).unwrap();
        (root, dir)
    }

    #[test]
    fn of_all_who_try_a_name_at_once_one_wins_and_its_bytes_are_whole() {
        let (root, dir) = folder("whole-race");
        for round in 0..20 {
            let name = format!("end-{round}");
            let start = std::sync::Barrier::new(8);
            let won: Vec<usize> = std::thread::scope(|scope| {
                let tries: Vec<_> = (0..8)
                    .map(|who| {
                        let (dir, name, start) = (&dir, &name, &start);
                        scope.spawn(move || {
                            start.wait();
                            let bytes = vec![b'0' + who as u8; 100_000];
                            let got = publish(dir, name, &bytes, Lasts::Whole).unwrap();
                            matches!(got, Published::Mine(_)).then_some(who)
                        })
                    })
                    .collect();
                tries
                    .into_iter()
                    .filter_map(|one| one.join().unwrap())
                    .collect()
            });
            assert_eq!(won.len(), 1);
            let bytes = std::fs::read(root.join(&name)).unwrap();
            assert_eq!(bytes, vec![b'0' + won[0] as u8; 100_000]);
        }
        assert_eq!(dir.names().unwrap().len(), 20, "a temporary file is left");
    }

    #[test]
    fn a_locked_file_is_never_seen_unlocked() {
        let (root, dir) = folder("whole-locked");
        let at = root.join("question");
        std::thread::scope(|scope| {
            let looks = scope.spawn(|| {
                loop {
                    match std::fs::File::open(&at) {
                        Ok(file) => return file.try_lock_shared().is_err(),
                        Err(_) => std::thread::yield_now(),
                    }
                }
            });
            let held = publish(&dir, "question", b"{}", Lasts::Whole).unwrap();
            assert!(looks.join().unwrap(), "it was seen with its lock free");
            drop(held);
        });
        let file = std::fs::File::open(&at).unwrap();
        assert!(file.try_lock_shared().is_ok(), "the lock outlived its file");
    }

    #[test]
    fn a_name_taken_is_told_from_one_just_made() {
        let (_root, dir) = folder("whole-same");
        let Published::Mine(mine) = publish(&dir, "a", b"1", Lasts::Always).unwrap() else {
            panic!("nothing was there");
        };
        assert!(same(&dir, "a", &mine).unwrap());
        let taken = publish(&dir, "a", b"2", Lasts::Whole).unwrap();
        assert!(matches!(taken, Published::Taken));
        assert_eq!(dir.read(OsStr::new("a"), 10).unwrap(), b"1");
    }

    /// Its bytes are on disk before its name is, or a power cut leaves a
    /// name with nothing in it for good.
    #[test]
    fn a_file_is_synced_before_its_named_and_its_folder_after() {
        let (_root, dir) = folder("whole-order");
        let put = |name, lasts| steps(|| _ = publish(&dir, name, b"1", lasts).unwrap());
        let whole = ["create", "write", "sync", "link", "remove"];
        assert_eq!(put("whole", Lasts::Whole), whole);
        let always = ["create", "write", "sync", "link", "sync folder", "remove"];
        assert_eq!(put("always", Lasts::Always), always);
    }
}
