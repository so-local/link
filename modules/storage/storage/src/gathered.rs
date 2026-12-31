//! The files a push sends, copied where nothing but Link can change
//! what's at a name. An owner may run while its folder is pushed, and
//! write there: a folder it swaps for a link after Link looked would lead
//! the engine, which opens each file by its path, outside the folder. So
//! the engine is given this folder instead, each file in it read from the
//! owner's through a handle on each folder on the way, never a link.
//!
//! Each is a clone where the disk makes one, which takes no room until
//! the file changes, and a copy elsewhere. Copies are made a part at a
//! time, each sent and removed before the next, and none takes the last
//! of the disk: a file there's no room to copy is left out.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::{File, Permissions};
use std::io::{self, ErrorKind, Read as _};
use std::iter::Peekable;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};

use link_files::nofollow::{Dir, is_link};
use link_format::{Foreign, WithinExt, sentence};

use crate::constants::{COPIED_MAX, LEFT_FREE, RUN_BYTES, RUN_FILES};
use crate::files::{Local, Stamp};

/// A folder of files on their way to or from a cloud, which only Link
/// writes to, removed when dropped, and by its sweeper when the command
/// ends any other way (Ctrl-C, `kill -9`). A machine that stops leaves it
/// to the engine's next start.
pub(crate) struct Swept {
    at: PathBuf,
    sweeper: Child,
}

/// The folder of the files gathered.
pub struct Gathered {
    folder: Swept,
    from: Dir,
    /// The most bytes copied in one part.
    most: u64,
    disk: Disk,
    /// Each file of the part, as it was once copied: its size and stamp.
    taken: BTreeMap<String, (u64, Stamp)>,
}

/// What the disk copies are made on does.
#[derive(Clone, Copy)]
struct Disk {
    clone: Clone,
    /// How many bytes are free where the path is.
    free: fn(&Path) -> anyhow::Result<u64>,
}

impl Disk {
    const HERE: Self = Self {
        clone,
        free: link_files::fs::free_bytes,
    };
}

/// Makes the new file the path names a clone of the open one, sharing its
/// room: false where the disk makes none, and nothing is there then.
type Clone = fn(&File, &Path) -> bool;

/// Waits for its input to end, as it does when the command does, then
/// removes the folder it's given.
const SWEEP: &str = r#"trap '' INT TERM HUP; read -r _; exec rm -rf -- "$1""#;

impl Swept {
    /// The folder `at`, made here.
    pub(crate) fn new(at: PathBuf) -> anyhow::Result<Self> {
        link_files::create_private_dir(&at).within(format!("making {}", at.display()))?;
        // From here on, dropped with what it holds.
        let sweeper = link_secretive::process::command(Path::new("/bin/sh"))
            .args(["-c", SWEEP, "sh"])
            .arg(&at)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .within("starting what removes the files copied here on their way")?;
        Ok(Self { at, sweeper })
    }

    /// Where one part of the files is, each at its own path.
    pub(crate) fn part_path(&self) -> PathBuf {
        self.at.join("part")
    }

    /// [`Self::part_path`] made empty, in place of the part before.
    pub(crate) fn part(&self) -> anyhow::Result<Dir> {
        let at = Dir::open(&self.at)?;
        match at.remove_all(OsStr::new("part")) {
            Err(err) if err.kind() != ErrorKind::NotFound => {
                return Err(err).within(format!("removing {}", self.part_path().display()));
            }
            _ => {}
        }
        Ok(at.create_new_folder(OsStr::new("part"), 0o700)?)
    }
}

impl Gathered {
    /// Files of `root` to be gathered in `at`, a folder it makes.
    pub fn new(at: PathBuf, root: &Path) -> anyhow::Result<Self> {
        Self::with(at, root, COPIED_MAX, Disk::HERE)
    }

    fn with(at: PathBuf, root: &Path, most: u64, disk: Disk) -> anyhow::Result<Self> {
        let from = Dir::open(root).within(format!("opening {}", root.display()))?;
        let folder = Swept::new(at)?;
        Ok(Self {
            folder,
            from,
            most,
            disk,
            taken: BTreeMap::new(),
        })
    }

    /// Whether `local` is as it was when it was gathered.
    pub fn took(&self, local: &Local) -> bool {
        self.taken
            .get(&local.path)
            .is_some_and(|(size, stamp)| *size == local.size && *stamp == local.stamp)
    }

    /// The folder to send from: each file of the part at its own path.
    pub fn root(&self) -> PathBuf {
        self.folder.part_path()
    }

    /// The next of `files` gathered, in place of the part before: as many
    /// as are copied at once. One that's gone, can't be read, has a link on
    /// the way to it now, or is too big to copy here is left out and said:
    /// the check after the sending names it as not checked.
    pub fn part<'a>(
        &mut self,
        files: &mut Peekable<impl Iterator<Item = &'a str>>,
    ) -> anyhow::Result<Vec<&'a str>> {
        let to = self.folder.part()?;
        self.taken.clear();
        let mut part = Vec::new();
        let mut copied = 0;
        while let Some(file) = files.peek().copied() {
            // A clone takes no room, however much is cloned.
            let bytes: u64 = self.taken.values().map(|(size, _)| size).sum();
            if part.len() >= RUN_FILES || bytes >= RUN_BYTES {
                break;
            }
            match self.gather(&to, file, copied, part.is_empty()) {
                Ok(Some(more)) => copied += more,
                Ok(None) => break,
                Err(err) => match err.downcast::<io::Error>() {
                    Ok(err) if is_link(&err) || of_it_alone(&err) => {
                        crate::said::warn(
                            sentence!("{} isn't sent.", Foreign::new(file)),
                            &err.into(),
                        );
                    }
                    Ok(err) => {
                        return Err(err).within(format!(
                            "gathering {file} in {} to send it",
                            self.folder.at.display()
                        ));
                    }
                    Err(err) => return Err(err),
                },
            }
            part.push(file);
            files.next();
        }
        Ok(part)
    }

    /// `file` in `to`, at the same path, after `copied` bytes: how many
    /// more it took, none when it's for the next part. That's one there's
    /// no room for beside the others, or, but for the `first`, whose name
    /// this disk takes for one of theirs: two that differ only in case, of
    /// a folder on a disk that tells them apart.
    fn gather(
        &mut self,
        to: &Dir,
        file: &str,
        copied: u64,
        first: bool,
    ) -> anyhow::Result<Option<u64>> {
        let (mut from, mut to) = (self.from.try_clone()?, to.try_clone()?);
        let (folders, name) = file.rsplit_once('/').unwrap_or(("", file));
        for folder in folders.split('/').filter(|part| !part.is_empty()) {
            from = from.folder(OsStr::new(folder))?;
            to = match to.create_folder(OsStr::new(folder), 0o700) {
                Err(err) if !first && err.kind() == ErrorKind::NotADirectory => return Ok(None),
                made => made?,
            };
        }
        let name = OsStr::new(name);
        if !first && to.stat(name).is_ok() {
            return Ok(None);
        }
        let source = from.open_entry(name)?;
        let meta = source.metadata()?;
        if !meta.is_file() {
            return Err(io::Error::new(ErrorKind::InvalidInput, "it's no file now").into());
        }
        let cloned = (self.disk.clone)(&source, &self.root().join(file));
        let (copy, took) = match cloned {
            true => (to.open_entry(name)?, 0),
            false => {
                let length = meta.len();
                let free = (self.disk.free)(&self.folder.at)?;
                let fits = free >= length.saturating_add(LEFT_FREE);
                if copied > 0 && (!fits || copied.saturating_add(length) > self.most) {
                    return Ok(None);
                }
                if !fits {
                    let why = format!(
                        "it's copied first, so that nothing changes it as it's sent, and the disk \
                         {} is on is too full for it: free {} more, then push again",
                        self.folder.at.display(),
                        shown(length.saturating_add(LEFT_FREE) - free)
                    );
                    return Err(io::Error::new(ErrorKind::FileTooLarge, why).into());
                }
                let mut copy = to.create_new(name, 0o600)?;
                // Never past what it held when Link looked, however it grows.
                io::copy(&mut (&source).take(length), &mut copy)?;
                (copy, length)
            }
        };
        copy.set_modified(meta.modified()?)?;
        copy.set_permissions(Permissions::from_mode(meta.permissions().mode() & 0o777))?;
        // After it's copied, so that one written meanwhile is told from
        // the one the push looked at.
        let now = source.metadata()?;
        let (before, mut after) = (Stamp::of(&meta), Stamp::of(&now));
        // Cloning a file may count as a change of it, of nothing it holds,
        // and a clone is of one moment: it's as it was right before.
        if cloned && now.len() == meta.len() && after.nanos == before.nanos {
            after = before;
        }
        self.taken.insert(file.to_string(), (now.len(), after));
        Ok(Some(took))
    }
}

/// `bytes` in the largest unit a person reads it by, rounded up.
pub(crate) fn shown(bytes: u64) -> String {
    match bytes.div_ceil(1 << 20) {
        megabytes if megabytes < 1 << 10 => format!("{megabytes} MiB"),
        megabytes => format!("{} GiB", megabytes.div_ceil(1 << 10)),
    }
}

/// [`Clone`] as Linux makes one, on Btrfs and XFS among others.
#[cfg(target_os = "linux")]
fn clone(source: &File, to: &Path) -> bool {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    let made = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(to);
    // Whatever keeps it from being cloned, copying it is tried, and says.
    let Ok(copy) = made else {
        return false;
    };
    // SAFETY: two open files, which outlive the call.
    let cloned = unsafe { libc::ioctl(copy.as_raw_fd(), libc::FICLONE as _, source.as_raw_fd()) };
    if cloned != 0 {
        link_format::aside_unless_missing(to, std::fs::remove_file(to));
    }
    cloned == 0
}

/// [`Clone`] as macOS makes one, on APFS.
#[cfg(target_os = "macos")]
fn clone(source: &File, to: &Path) -> bool {
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;
    let Ok(to) = std::ffi::CString::new(to.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: an open file and a NUL-ended path, which outlive the call.
    if unsafe { libc::fclonefileat(source.as_raw_fd(), libc::AT_FDCWD, to.as_ptr(), 0) } != 0 {
        return false;
    }
    // A clone of a locked file is locked, and could be neither given its
    // time nor removed. What keeps it so is said by the next to change it.
    // SAFETY: a NUL-ended path, which outlives the call.
    if unsafe { libc::chflags(to.as_ptr(), 0) } != 0 {
        link_format::aside_failed("unlocking a copy to send", &io::Error::last_os_error());
    }
    true
}

impl Drop for Swept {
    fn drop(&mut self) {
        remove(&self.at);
        // Its input ends, and it finds nothing left to remove.
        drop(self.sweeper.stdin.take());
        if let Err(err) = self.sweeper.wait() {
            link_format::aside_failed(
                "waiting for what removes the files copied on their way",
                &err,
            );
        }
    }
}

/// Removes the folder `at` and all it holds, never through a
/// link: what can't go is said.
pub(crate) fn remove(at: &Path) {
    let (Some(folder), Some(name)) = (at.parent(), at.file_name()) else {
        return;
    };
    let removed = Dir::open(folder).and_then(|folder| folder.remove_all(name));
    link_format::aside_unless_missing(at, removed);
}

/// Whether `err` says what was a file, or a folder on its way, isn't now,
/// can't be read, or is too big to copy here: of that file alone, never of
/// the ones beside it.
fn of_it_alone(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        ErrorKind::NotFound
            | ErrorKind::NotADirectory
            | ErrorKind::InvalidInput
            | ErrorKind::PermissionDenied
            | ErrorKind::FileTooLarge
    )
}

#[cfg(test)]
impl Gathered {
    /// [`Gathered::new`], each part of at most `most` bytes copied, and
    /// no clone made.
    pub(crate) fn copying(at: PathBuf, root: &Path, most: u64) -> anyhow::Result<Self> {
        Self::with(at, root, most, COPIES)
    }
}

/// [`Disk::HERE`], as one that makes no clone.
#[cfg(test)]
const COPIES: Disk = Disk {
    clone: |_, _| false,
    ..Disk::HERE
};

#[cfg(test)]
mod tests {
    use super::*;
    use link_test_kit::{TempDir, gate};
    use std::os::unix::fs::MetadataExt;

    /// Each file by its path, the same bytes and time and never the same
    /// file; a link, a file reached through one and one that's gone are
    /// left out; and all of it goes, the files here as they were.
    #[test]
    fn files_are_gathered_and_never_through_a_link() {
        let here = TempDir::new("gathered");
        let root = here.join("root");
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join("a/b/c.txt"), "deep").unwrap();
        std::fs::write(root.join("top.txt"), "top").unwrap();
        std::fs::create_dir(here.join("outside")).unwrap();
        std::fs::write(here.join("outside/key"), "private").unwrap();
        std::os::unix::fs::symlink(here.join("outside"), root.join("x")).unwrap();
        std::os::unix::fs::symlink(here.join("outside/key"), root.join("key")).unwrap();
        let files = ["a/b/c.txt", "gone.txt", "key", "top.txt", "x/key"];
        let elsewhere = TempDir::in_memory("gathered-elsewhere");
        for runs in [&here, &elsewhere] {
            if runs.path() != here.path() && !gate::two_disks(here.path(), runs.path()) {
                continue;
            }
            let at = runs.join("runs/one.files");
            let mut gathered = Gathered::new(at.clone(), &root).unwrap();
            let part = gathered.part(&mut files.into_iter().peekable()).unwrap();
            assert_eq!(part, files);
            let sent = gathered.root();
            let read = |file: &str| std::fs::read_to_string(sent.join(file)).unwrap();
            assert_eq!(
                (read("a/b/c.txt"), read("top.txt")),
                ("deep".into(), "top".into())
            );
            let time = |at: PathBuf| std::fs::metadata(at).unwrap().modified().unwrap();
            assert_eq!(time(sent.join("top.txt")), time(root.join("top.txt")));
            for left in ["gone.txt", "key", "x/key"] {
                assert!(sent.join(left).symlink_metadata().is_err(), "{left}");
            }
            // An owner writing in its own file changes nothing sent.
            assert_eq!(std::fs::metadata(root.join("top.txt")).unwrap().nlink(), 1);
            std::fs::write(root.join("top.txt"), "new").unwrap();
            assert_eq!(read("top.txt"), "top");
            std::fs::write(root.join("top.txt"), "top").unwrap();
            drop(gathered);
            assert!(!at.exists());
        }
        assert_eq!(
            std::fs::read_to_string(root.join("a/b/c.txt")).unwrap(),
            "deep"
        );
    }

    /// Copies are made a part at a time, the part before removed first,
    /// so what they take of the disk has a limit; a file past it goes
    /// alone.
    #[test]
    fn copies_are_made_a_part_at_a_time() {
        let here = TempDir::new("gathered-parts");
        let root = here.join("root");
        std::fs::create_dir_all(&root).unwrap();
        for (name, size) in [("a", 4), ("b", 4), ("c", 4), ("large", 40), ("z", 1)] {
            std::fs::write(root.join(name), vec![b'x'; size]).unwrap();
        }
        let mut gathered = Gathered::copying(here.join("runs"), &root, 10).unwrap();
        let mut files = ["a", "b", "c", "large", "z"].into_iter().peekable();
        let mut parts = Vec::new();
        while files.peek().is_some() {
            let part = gathered.part(&mut files).unwrap();
            let there = Dir::open(&gathered.root()).unwrap().names().unwrap();
            assert_eq!(there.len(), part.len(), "{there:?}");
            parts.push(part);
        }
        assert_eq!(parts, [vec!["a", "b"], vec!["c"], vec!["large"], vec!["z"]]);
    }

    /// Files whose names the disk copies are made on takes for one, as a
    /// Mac's does two that differ only in case, go in parts of their own,
    /// each whole, whether the later is a file or in a folder.
    #[test]
    fn names_a_disk_takes_for_one_go_a_part_each() {
        /// As such a disk: `a` made is `A` there too.
        fn folding(source: &File, to: &Path) -> bool {
            let mut held = String::new();
            { source }.read_to_string(&mut held).unwrap();
            let other = to.with_file_name(to.file_name().unwrap().to_ascii_lowercase());
            for at in [to, &other] {
                std::fs::write(at, &held).unwrap();
            }
            true
        }
        let here = TempDir::new("gathered-case");
        let root = here.join("root");
        std::fs::create_dir_all(root.join("b")).unwrap();
        for (name, text) in [
            ("A", "upper"),
            ("a", "lower"),
            ("B", "file"),
            ("b/c", "deep"),
        ] {
            std::fs::write(root.join(name), text).unwrap();
        }
        let disk = Disk {
            clone: folding,
            ..COPIES
        };
        let mut gathered = Gathered::with(here.join("runs"), &root, COPIED_MAX, disk).unwrap();
        let mut files = ["A", "B", "a", "b/c"].into_iter().peekable();
        let mut parts = Vec::new();
        while files.peek().is_some() {
            let part = gathered.part(&mut files).unwrap();
            for file in &part {
                assert_eq!(
                    std::fs::read(gathered.root().join(file)).unwrap(),
                    std::fs::read(root.join(file)).unwrap(),
                    "{file}"
                );
            }
            parts.push(part);
        }
        assert_eq!(parts, [vec!["A", "B"], vec!["a", "b/c"]]);
    }

    /// A file that grows as it's copied is copied to where it ended when
    /// Link looked, never for as long as it's written.
    #[test]
    fn a_file_that_grows_is_copied_to_its_first_length() {
        fn grown(source: &File, _: &Path) -> bool {
            let at = format!("/dev/fd/{}", std::os::fd::AsRawFd::as_raw_fd(source));
            let at = std::fs::canonicalize(at).unwrap();
            std::fs::write(at, vec![b'y'; 1 << 20]).unwrap();
            false
        }
        let here = TempDir::new("gathered-grows");
        let root = here.join("root");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("log"), "x").unwrap();
        let mut gathered = Gathered::with(
            here.join("runs"),
            &root,
            COPIED_MAX,
            Disk {
                clone: grown,
                ..COPIES
            },
        )
        .unwrap();
        gathered.part(&mut ["log"].into_iter().peekable()).unwrap();
        let sent = std::fs::metadata(gathered.root().join("log")).unwrap();
        assert_eq!(sent.len(), 1);
    }

    /// A disk whose clone of a file changes when the file last changed, as
    /// giving it another mode does, still gives the file as it was; one
    /// written as it's cloned is another.
    #[test]
    fn a_clone_that_touches_its_file_is_no_change() {
        fn touching(source: &File, to: &Path) -> bool {
            source
                .set_permissions(Permissions::from_mode(0o640))
                .unwrap();
            std::fs::write(to, "x").unwrap();
            true
        }
        fn written(source: &File, to: &Path) -> bool {
            let at = format!("/dev/fd/{}", std::os::fd::AsRawFd::as_raw_fd(source));
            std::fs::write(std::fs::canonicalize(at).unwrap(), "longer").unwrap();
            std::fs::write(to, "x").unwrap();
            true
        }
        for (clone, same) in [(touching as Clone, true), (written, false)] {
            let here = TempDir::new("gathered-touched");
            let root = here.join("root");
            std::fs::create_dir_all(&root).unwrap();
            std::fs::write(root.join("log"), "x").unwrap();
            // A clock's tick later than it was written.
            let at = root.join("log");
            let first = Stamp::of(&at.metadata().unwrap()).changed;
            link_test_kit::wait::eventually(
                "the clock ticks",
                std::time::Duration::from_secs(5),
                || {
                    std::fs::write(here.join("tick"), "").unwrap();
                    Stamp::of(&here.join("tick").metadata().unwrap()).changed > first
                },
            );
            let disk = Disk { clone, ..COPIES };
            let local = crate::files::walk(&root, "log").unwrap().remove(0);
            let mut gathered = Gathered::with(here.join("runs"), &root, COPIED_MAX, disk).unwrap();
            gathered.part(&mut ["log"].into_iter().peekable()).unwrap();
            assert_eq!(gathered.took(&local), same);
        }
    }

    /// A file no copy of which fits is left out before a byte of it is
    /// written, and those after it go.
    #[test]
    fn a_disk_too_full_for_a_copy_is_said() {
        let here = TempDir::new("gathered-full");
        let root = here.join("root");
        std::fs::create_dir_all(&root).unwrap();
        for (name, size) in [("a", 1), ("huge", 3 << 20), ("z", 1)] {
            std::fs::write(root.join(name), vec![b'x'; size]).unwrap();
        }
        let disk = Disk {
            free: |_| Ok(LEFT_FREE + (1 << 20)),
            ..COPIES
        };
        let mut gathered = Gathered::with(here.join("runs"), &root, COPIED_MAX, disk).unwrap();
        let mut files = ["a", "huge", "z"].into_iter().peekable();
        assert_eq!(gathered.part(&mut files).unwrap(), ["a"]);
        assert_eq!(gathered.part(&mut files).unwrap(), ["huge", "z"]);
        assert!(gathered.root().join("z").exists());
        assert!(!gathered.root().join("huge").exists());
    }
}
