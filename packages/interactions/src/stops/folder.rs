//! An agent's stops in its own folder, on this machine.

use std::ffi::OsStr;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::ensure;
use link_files::nofollow::{Dir, Kind, Locked};

use super::{File, Held, Home, Writes};
use crate::constants::*;
use crate::whole::{remove, replace, step};

const NUMBER: &str = "number.json";
const JSON: &str = ".json";

/// The end of the name of a file that was set aside.
const DAMAGED: &str = ".damaged";

/// `stops/` holds the number, and a call that goes out shares its lock.
/// `stops/of/` holds each conversation's file, and whoever writes either
/// has its lock alone. Both are opened at each look: the agent's folder
/// may have been replaced since the last.
pub struct Folder {
    path: PathBuf,
}

impl Folder {
    /// That of `agent`, by its ID, in the approvals folder `approvals`.
    pub fn of(approvals: &Path, agent: &str) -> anyhow::Result<Self> {
        ensure!(
            crate::questions::plain(agent),
            "{agent:?} isn't an agent's ID, which names its stops' folder"
        );
        let below = Path::new(agent).join("stops");
        crate::whole::folder(approvals, &below.join("of"))?;
        Ok(Self {
            path: approvals.join(below),
        })
    }

    fn numbers(&self) -> io::Result<Dir> {
        opened(&self.path)
    }

    fn chats(&self) -> io::Result<Dir> {
        opened(&self.path.join("of"))
    }

    /// The folder of `file`, and its name there.
    fn at(&self, file: &File) -> io::Result<(Dir, String)> {
        Ok(match file {
            File::Number => (self.numbers()?, NUMBER.into()),
            File::Of(key) => (self.chats()?, format!("{key}{JSON}")),
        })
    }
}

/// The folder at `path`. One that's gone is an error that names it.
fn opened(path: &Path) -> io::Result<Dir> {
    Dir::open_unlinked(path).map_err(|err| match err.kind() {
        ErrorKind::NotFound => io::Error::other(format!("{} is gone", path.display())),
        _ => err,
    })
}

fn lock(path: &Path, how: libc::c_int, until: Instant) -> io::Result<Option<Locked>> {
    crate::whole::lock(how, until, || opened(path), || opened(path).map(Some))
}

fn held_too_long() -> io::Error {
    io::Error::new(
        ErrorKind::TimedOut,
        "another program held them for too long",
    )
}

impl Home for Folder {
    fn read(&self, file: &File) -> io::Result<Option<Vec<u8>>> {
        let (dir, name) = self.at(file)?;
        let name = OsStr::new(&name);
        match dir.read(name, MAX_STOP_BYTES) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
            // A link or a folder there is none of Link's, ever.
            Err(err) if dir.kind(name).is_ok_and(|kind| kind != Kind::File) => {
                Err(io::Error::new(ErrorKind::InvalidData, err))
            }
            Err(err) => Err(err),
        }
    }

    fn conversations(&self) -> io::Result<Vec<File>> {
        let names = self.chats()?.names()?.into_iter();
        Ok(names
            .filter_map(|name| name.into_string().ok()) // Link writes none that isn't text.
            .filter_map(|name| name.strip_suffix(JSON).map(str::to_string))
            // Any other is another program's.
            .filter(|key| crate::is_key(key))
            .map(File::Of)
            .collect())
    }

    fn is_new(&self) -> io::Result<bool> {
        let aside = |dir: Dir| -> io::Result<bool> {
            let mut names = dir.names()?.into_iter();
            Ok(names.any(|name| name.as_encoded_bytes().ends_with(DAMAGED.as_bytes())))
        };
        Ok(self.read(&File::Number)?.is_none()
            && self.conversations()?.is_empty()
            && !aside(self.numbers()?)?
            && !aside(self.chats()?)?)
    }

    fn writes(&self, until: Instant) -> io::Result<Box<dyn Writes + '_>> {
        let lock = lock(&self.path.join("of"), libc::LOCK_EX, until)?.ok_or_else(held_too_long)?;
        Ok(Box::new(Writing {
            folder: self,
            until,
            _lock: lock,
        }))
    }

    fn goes_out(&self, until: Instant) -> io::Result<Held> {
        let lock = lock(&self.path, libc::LOCK_SH, until)?.ok_or_else(held_too_long)?;
        Ok(Held::new(lock))
    }

    fn none_going_out(&self, until: Instant) -> io::Result<bool> {
        Ok(lock(&self.path, libc::LOCK_EX, until)?.is_some())
    }
}

/// The folder's lock, which the system lets go of with its holder.
struct Writing<'a> {
    folder: &'a Folder,
    until: Instant,
    _lock: Locked,
}

impl Writes for Writing<'_> {
    fn write(&self, file: &File, bytes: &[u8]) -> io::Result<()> {
        let (dir, name) = self.folder.at(file)?;
        // An upgrade converts a file under a lock of its own, and mustn't
        // put back what it read before this.
        let at = match file {
            File::Number => self.folder.path.join(&name),
            File::Of(_) => self.folder.path.join("of").join(&name),
        };
        let _converts = link_files::saved::lock_until(&at, self.until)
            .map_err(io::Error::other)?
            .ok_or_else(held_too_long)?;
        replace(&dir, &name, bytes)
    }

    fn remove(&self, file: &File) -> io::Result<()> {
        let (dir, name) = self.folder.at(file)?;
        remove(&dir, &name)?;
        step("sync folder", || dir.sync_all())
    }

    fn set_aside(&self, file: &File) -> io::Result<()> {
        let (dir, name) = self.folder.at(file)?;
        let aside = format!("{name}.{}{DAMAGED}", crate::now());
        step("rename", || {
            dir.rename(OsStr::new(&name), OsStr::new(&aside))
        })?;
        step("sync folder", || dir.sync_all())
    }
}
