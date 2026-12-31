//! Which drive a folder is. A disk's mount point stays once the disk is
//! unmounted, and another disk may be mounted there, so a folder being
//! there says nothing. A drive is known by an ID Link writes on it when
//! it's connected, and is the one it was while it has that ID.

//!
//! Others may write on a drive too, and put a link where Link keeps a
//! folder: each folder there is opened from the one above it, never
//! through a link ([`Drive::folder`]).

use std::ffi::OsStr;
use std::io::{self, ErrorKind, Read as _};
use std::path::{Path, PathBuf};

use anyhow::anyhow;
use link_files::nofollow::{Dir, is_link};
use link_format::WithinExt;

use crate::constants::DRIVE_FOLDER;

/// The folder of drive `path`, beside those kept on it and in none, where
/// it says its ID, and the file that does.
const ID_FOLDER: &str = ".lnk";
const ID_FILE: &str = "drive";

/// The folder that is a drive, opened once: what says which drive it is,
/// and all that's done there, is done in this one, whatever takes its
/// place at the path meanwhile.
#[derive(Debug)]
pub struct Drive {
    path: PathBuf,
    dir: Dir,
}

impl Drive {
    /// The folder at `path`, a link there followed, once, here: none when
    /// it isn't there.
    pub fn open(path: &Path) -> anyhow::Result<Option<Self>> {
        let path = path.to_path_buf();
        match Dir::open_passing(&path) {
            Ok(dir) => Ok(Some(Self { path, dir })),
            Err(err) if not_there(&err) => Ok(None),
            Err(err) => Err(err).within(format!("opening {}", path.display())),
        }
    }

    /// The drive at `path` while it's the one with `id`.
    pub fn known(path: &Path, id: Option<&str>) -> anyhow::Result<Option<Self>> {
        let (Some(drive), Some(id)) = (Self::open(path)?, id) else {
            return Ok(None);
        };
        Ok((drive.id()?.as_deref() == Some(id)).then_some(drive))
    }

    /// Where `below` is on this computer, for people.
    pub fn shown(&self, below: &str) -> PathBuf {
        self.path.join(below)
    }

    /// Folder `below` (`local-link/personal`) of it, opened to pass
    /// through, made with `make` where it's missing, for this user alone:
    /// none when it isn't there. Each folder on the way is real: a link
    /// there is an error, never followed.
    pub fn folder(&self, below: &str, make: bool) -> anyhow::Result<Option<Dir>> {
        let opening = |at: &Path| format!("opening {}", at.display());
        let mut at = self.dir.try_clone().within(opening(&self.path))?;
        let mut named = self.path.clone();
        for part in below.split('/').filter(|part| !part.is_empty()) {
            named.push(part);
            at = match at.passing(OsStr::new(part), make, 0o700) {
                Ok(folder) => folder,
                Err(err) if is_link(&err) || err.kind() == ErrorKind::NotADirectory => {
                    return Err(linked(&named));
                }
                Err(err) if !make && not_there(&err) => return Ok(None),
                Err(err) => return Err(err).within(opening(&named)),
            };
        }
        Ok(Some(at))
    }

    /// Copies `file` of its folder `below` to the same path in `to`, with
    /// its time: it, and each folder on the way, opened from the one above
    /// and never through a link, so nothing but what's on the drive comes.
    pub fn copy_out(&self, below: &str, file: &str, to: &Dir) -> anyhow::Result<()> {
        let (within, name) = crate::files::split(file);
        let within = within.to_str().within("its folder's name isn't text")?;
        let from = self
            .folder(&format!("{below}/{within}"), false)?
            .within("it isn't on the drive")?;
        let source = from.open_entry(name)?;
        let meta = source.metadata()?;
        anyhow::ensure!(meta.is_file(), "it's no file on the drive");
        let mut to = to.try_clone()?;
        for folder in within.split('/').filter(|part| !part.is_empty()) {
            to = to.create_folder(OsStr::new(folder), 0o700)?;
        }
        let mut copy = to.create_new(name, 0o666)?;
        // Never past what it held when Link looked, however it grows.
        let copied = io::copy(&mut source.take(meta.len()), &mut copy)
            .and_then(|_| copy.set_modified(meta.modified()?));
        if copied.is_err() {
            // Half of it would be taken for all of it.
            to.remove_file(name)?;
        }
        Ok(copied?)
    }

    /// Folder `below` of it removed, with all it holds or only when it's
    /// empty: false when it isn't there. Nothing in it is reached through
    /// a link: one goes itself, and what it leads to stays.
    pub fn remove(&self, below: &str, all: bool) -> anyhow::Result<bool> {
        // Said of a link in its place too, which isn't Link's to remove.
        if self.folder(below, false)?.is_none() {
            return Ok(false);
        }
        let (above, name) = below.rsplit_once('/').unwrap_or(("", below));
        let Some(above) = self.folder(above, false)? else {
            return Ok(false);
        };
        let removed = match all {
            true => above.remove_all(OsStr::new(name)),
            false => above.remove_folder(OsStr::new(name)),
        };
        match removed {
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
            removed => {
                removed.within(format!("deleting {}", self.path.join(below).display()))?;
                Ok(true)
            }
        }
    }

    /// The folder that holds its ID.
    fn id_folder(&self, make: bool) -> anyhow::Result<Option<Dir>> {
        self.folder(&format!("{DRIVE_FOLDER}/{ID_FOLDER}"), make)
    }

    /// Its ID: none where nothing says one. Anyone may
    /// have written what's there, so only a plain file is read, never waited
    /// on or followed, and one that holds no ID, or that this user can't read,
    /// says none.
    fn id(&self) -> anyhow::Result<Option<String>> {
        let Some(folder) = self.id_folder(false)? else {
            return Ok(None);
        };
        let reading = || format!("reading {}", file(&self.path).display());
        let file = match folder.open_entry(OsStr::new(ID_FILE)) {
            Ok(file) => file,
            Err(err) if not_there(&err) || is_link(&err) => return Ok(None),
            // A socket.
            Err(err) if err.raw_os_error() == Some(libc::ENXIO) => return Ok(None),
            Err(err) => return Err(err).within(reading()),
        };
        if !file.metadata().within(reading())?.is_file() {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        // No more is read than an ID takes.
        file.take(64).read_to_end(&mut bytes).within(reading())?;
        Ok(std::str::from_utf8(&bytes)
            .map(str::trim)
            .ok()
            .filter(|id| link_id::is_candidate(id))
            .map(str::to_string))
    }
}

/// Whether `err` says there's no folder, or none this user may open.
fn not_there(err: &io::Error) -> bool {
    matches!(
        err.kind(),
        ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::PermissionDenied
    )
}

/// That `at`, where Link keeps a folder on a drive, is none.
fn linked(at: &Path) -> anyhow::Error {
    let what = match std::fs::symlink_metadata(at).is_ok_and(|meta| meta.is_symlink()) {
        true => "a link",
        false => "no folder",
    };
    link_format::refused(anyhow!(
        "{} is {what}, and Link keeps a folder there, so nothing was done through it: put the \
         folder back in its place, or remove what's there now, then try again",
        at.display()
    ))
}

/// Where drive `path` says its ID, for people.
fn file(path: &Path) -> PathBuf {
    path.join(DRIVE_FOLDER).join(ID_FOLDER).join(ID_FILE)
}

/// The ID of the drive at `path`, given one when it has none. One it has
/// stays, and nothing takes it away: another machine the drive is
/// connected to knows it by that. It's no secret, and a drive may show
/// every file as another user's, so whose its folder is isn't asked.
pub fn identify(path: &Path) -> anyhow::Result<String> {
    let drive = Drive::open(path)?.within(format!("{} isn't there", path.display()))?;
    if let Some(id) = drive.id()? {
        return Ok(id);
    }
    let id = link_id::candidate()?;
    let writing = || {
        format!(
            "writing {}, by which Link knows the drive",
            file(path).display()
        )
    };
    let folder = drive.id_folder(true)?.within(writing())?;
    // Whole, in place of whatever is there, followed nowhere, and with the
    // rights it's made with: some file systems refuse any change of them.
    folder
        .readable()
        .and_then(|folder| {
            folder.write_whole(OsStr::new(ID_FILE), format!("{id}\n").as_bytes(), 0o600)
        })
        .within(writing())?;
    Ok(id)
}

/// Whether the drive at `path` is the one with `id`.
pub fn is(path: &Path, id: Option<&str>) -> anyhow::Result<bool> {
    Ok(Drive::known(path, id)?.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn opened(path: &Path) -> Drive {
        Drive::open(path).unwrap().unwrap()
    }

    /// A drive keeps its ID, another isn't it, and neither is its empty
    /// mount point, whatever folder was made there.
    #[test]
    fn a_drive_is_known_by_the_id_on_it() {
        let dir = link_test_kit::TempDir::new("drives");
        let (one, two) = (dir.join("one"), dir.join("two"));
        std::fs::create_dir_all(one.join(DRIVE_FOLDER).join("personal")).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        assert!(!is(&one, None).unwrap());
        let id = identify(&one).unwrap();
        assert_eq!(identify(&one).unwrap(), id);
        // The rights it's made with: no change of them is asked for, which
        // some file systems refuse.
        let rights = std::fs::metadata(file(&one)).unwrap().permissions();
        assert_eq!(rights.mode() & 0o077, 0);
        assert!(is(&one, Some(&id)).unwrap());
        assert!(!is(&two, Some(&id)).unwrap());
        assert_ne!(identify(&two).unwrap(), id);
        assert!(!is(&dir.join("none"), Some(&id)).unwrap());
    }

    /// What's at its ID's place and says none is written over: words that
    /// are no text, a link, and a pipe, which keeps nobody waiting.
    #[test]
    fn what_says_no_id_is_written_over() {
        let dir = link_test_kit::TempDir::new("drives-other");
        let theirs = dir.join("theirs");
        std::fs::write(&theirs, format!("{}\n", link_id::candidate().unwrap())).unwrap();
        for what in ["bytes", "link", "pipe"] {
            let drive = dir.join(what);
            let at = file(&drive);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            match what {
                "bytes" => std::fs::write(&at, [0xff, 0xfe, 0]).unwrap(),
                "link" => std::os::unix::fs::symlink(&theirs, &at).unwrap(),
                _ => {
                    let path = std::ffi::CString::new(at.to_str().unwrap()).unwrap();
                    // SAFETY: a valid C string.
                    assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
                }
            }
            assert!(!is(&drive, Some("a1b2c3d4e5f6")).unwrap(), "{what}");
            let before = std::fs::read(&theirs).unwrap();
            let id = identify(&drive).unwrap();
            assert!(is(&drive, Some(&id)).unwrap(), "{what}");
            assert!(std::fs::symlink_metadata(&at).unwrap().is_file(), "{what}");
            assert_eq!(std::fs::read(&theirs).unwrap(), before);
        }
    }

    /// A folder on a drive is opened, made and removed for what it is: one
    /// that a link leads to is never made in, removed or emptied.
    #[test]
    fn a_folder_on_a_drive_is_never_reached_through_a_link() {
        let dir = link_test_kit::TempDir::new("drives-linked");
        let (drive, mine) = (dir.join("drive"), dir.join("mine"));
        std::fs::create_dir_all(&drive).unwrap();
        std::fs::create_dir_all(mine.join("kept")).unwrap();
        assert!(opened(&drive).folder("a/b", false).unwrap().is_none());
        assert!(!opened(&drive).remove("a/b", true).unwrap());
        assert!(opened(&drive).folder("a/b", true).unwrap().is_some());
        std::fs::write(drive.join("a/b/file"), "x").unwrap();
        std::os::unix::fs::symlink(&mine, drive.join("a/b/to")).unwrap();
        assert!(opened(&drive).remove("a/b", false).is_err());
        assert!(opened(&drive).remove("a/b", true).unwrap());
        assert!(mine.join("kept").exists() && !drive.join("a/b").exists());
        std::os::unix::fs::symlink(&mine, drive.join("a/b")).unwrap();
        for below in ["a/b", "a/b/kept", "a/b/new"] {
            for make in [false, true] {
                let err = opened(&drive).folder(below, make).unwrap_err().to_string();
                assert!(err.contains("a/b is a link"), "{below}: {err}");
            }
            assert!(opened(&drive).remove(below, true).is_err(), "{below}");
        }
        assert!(mine.join("kept").exists() && !mine.join("new").exists());
        assert!(drive.join("a/b").is_symlink());
    }

    /// The folder an ID is in a link: nothing is written where it leads.
    #[test]
    fn an_id_is_never_written_through_a_link() {
        for linked in [
            DRIVE_FOLDER.to_string(),
            format!("{DRIVE_FOLDER}/{ID_FOLDER}"),
        ] {
            let dir = link_test_kit::TempDir::new("drives-id-linked");
            let (drive, mine) = (dir.join("drive"), dir.join("mine"));
            std::fs::create_dir_all(&mine).unwrap();
            let at = drive.join(&linked);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(&mine, &at).unwrap();
            let err = identify(&drive).unwrap_err().to_string();
            assert!(err.contains(&format!("{linked} is a link")), "{err}");
            assert_eq!(std::fs::read_dir(&mine).unwrap().count(), 0);
        }
    }

    /// A drive whose folders are another user's, as one mounted by root
    /// with open permissions, is given an ID too.
    #[test]
    fn a_drive_that_shows_another_owner_is_given_an_id() {
        let dir = link_test_kit::TempDir::new("drives-owned");
        let folder = dir.join("local-link/.lnk");
        std::fs::create_dir_all(&folder).unwrap();
        // Only root gives a folder away.
        if std::os::unix::fs::chown(&folder, Some(12345), None).is_err() {
            return;
        }
        let id = identify(&dir).unwrap();
        assert!(is(&dir, Some(&id)).unwrap());
    }

    /// The folder is one from when it's opened: another put at its path
    /// since is neither deleted from nor read.
    #[test]
    fn what_takes_a_drives_place_is_left_alone() {
        let dir = link_test_kit::TempDir::new("drives-swapped");
        let (drive, mine) = (dir.join("drive"), dir.join("mine"));
        for at in [&drive, &mine] {
            std::fs::create_dir_all(at.join("Photos/a")).unwrap();
        }
        std::fs::write(drive.join("Photos/a/key"), "theirs").unwrap();
        std::fs::write(mine.join("Photos/a/key"), "of mine").unwrap();
        let id = identify(&drive).unwrap();
        let known = Drive::known(&drive, Some(&id)).unwrap().unwrap();
        std::fs::rename(&drive, dir.join("was")).unwrap();
        std::os::unix::fs::symlink(&mine, &drive).unwrap();
        let came = dir.join("came");
        std::fs::create_dir(&came).unwrap();
        let to = Dir::open(&came).unwrap();
        known.copy_out("Photos", "a/key", &to).unwrap();
        assert_eq!(std::fs::read(came.join("a/key")).unwrap(), b"theirs");
        assert!(known.remove("Photos", true).unwrap());
        assert!(mine.join("Photos/a/key").exists() && !dir.join("was/Photos").exists());
    }

    /// A folder on the drive swapped for a link, over and over, as a file
    /// in it is read: only the drive's own ever comes.
    #[test]
    fn a_file_is_never_read_through_a_link_on_the_drive() {
        let dir = link_test_kit::TempDir::new("drives-read");
        let (drive, mine) = (dir.join("drive"), dir.join("mine"));
        for (at, holds) in [(drive.join("b/a"), "theirs"), (mine.clone(), "of mine")] {
            std::fs::create_dir_all(&at).unwrap();
            std::fs::write(at.join("key"), holds).unwrap();
        }
        let link = dir.join("link");
        std::os::unix::fs::symlink(&mine, &link).unwrap();
        let swapping = link_test_kit::fault::Swapping::start(&drive.join("b/a"), &link);
        for n in 0..1000 {
            let came = dir.join(format!("came-{n}"));
            std::fs::create_dir(&came).unwrap();
            let to = Dir::open(&came).unwrap();
            if opened(&drive).copy_out("b", "a/key", &to).is_ok() {
                assert_eq!(std::fs::read(came.join("a/key")).unwrap(), b"theirs");
            }
        }
        drop(swapping);
    }
}
