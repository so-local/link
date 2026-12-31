//! What sandboxes here have in people's folders (`placeholders.json`), read
//! and changed by one process at a time.

use std::io::ErrorKind::{Interrupted, WouldBlock};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use anyhow::Context;
use serde::{Deserialize, Serialize};

use super::links;
use crate::constants::WAITS_UNSAID;

/// A placeholder Link made, or a path it sweeps, and who holds it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Record {
    pub(super) path: PathBuf,
    /// The folder the sandbox writes that it's in.
    pub(super) folder: PathBuf,
    /// The placeholder's device and inode, 0 until it's made; for a path
    /// swept, those of what a sweep couldn't remove there, and 0 before one.
    pub(super) dev: u64,
    pub(super) ino: u64,
    pub(super) file: bool,
    /// A path swept when its run ends ([`super::sweep`]), never a placeholder.
    pub(super) sweep: bool,
    /// The runs that hold it ([`super::runs`]).
    pub(super) holders: Vec<String>,
}

/// `placeholders.json`: each placeholder and path swept, and who holds it,
/// and each link a run left where a hook manager's settings go.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Listed {
    pub(super) records: Vec<Record>,
    pub(super) links: Vec<links::Link>,
}

link_files::specification!(Listed, include_str!("../mounts.schema.toml"));

fn list(dir: &Path) -> PathBuf {
    dir.join("placeholders.json")
}

/// What `dir`'s list holds: None when there's no list, or one that can't
/// be read (its records then lost, as ever).
pub(super) fn read(dir: &Path) -> Option<Listed> {
    let list = list(dir);
    match std::fs::read(&list) {
        Ok(bytes) => Some(link_files::saved::parse_json::<Listed>(&bytes).unwrap_or_default()),
        Err(err) => {
            if err.kind() != std::io::ErrorKind::NotFound {
                link_format::aside_failed(&format!("read {}", list.display()), &err);
            }
            None
        }
    }
}

/// Writes `listed` as `dir`'s list: no file where it holds nothing.
pub(super) fn write(dir: &Path, listed: &Listed) -> anyhow::Result<()> {
    let list = list(dir);
    let written = match *listed == Listed::default() {
        true => match std::fs::remove_file(&list) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.into()),
            _ => Ok(()),
        },
        false => link_files::saved::print_json(listed)
            .and_then(|text| Ok(link_files::write_private(&list, &text)?)),
    };
    written.with_context(|| format!("writing {}", list.display()))
}

/// The list in `dir`, under a lock for `change` (the folder itself,
/// locked, so nothing is left there when the list is empty), written
/// back after, whatever `change` answers.
pub(super) fn locked<T>(
    dir: &Path,
    change: impl FnOnce(&mut Listed) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    link_files::create_private_dir(dir).with_context(|| format!("making {}", dir.display()))?;
    let _lock = lock(dir).with_context(|| format!("locking {}", dir.display()))?;
    let read = read(dir);
    let mut listed = read.clone().unwrap_or_default();
    let out = change(&mut listed);
    // Written back only when it changed: a run whose placeholders are all
    // there already, or which had none to make, rewrites nothing.
    let same = read.as_ref() == Some(&listed) && listed != Listed::default();
    if !same && (read.is_some() || listed != Listed::default()) {
        write(dir, &listed)?;
    }
    out
}

/// `dir`, locked until it's dropped. One that waits on another that's halted
/// would wait without end, so past a moment it says what it waits for.
fn lock(dir: &Path) -> std::io::Result<std::fs::File> {
    let folder = std::fs::File::open(dir)?;
    match flock(&folder, libc::LOCK_EX | libc::LOCK_NB) {
        Err(err) if err.kind() == WouldBlock => {}
        locked => return locked.map(|()| folder),
    }
    let (locked, waiting) = mpsc::channel::<()>();
    std::thread::scope(|scope| {
        scope.spawn(move || {
            if waiting.recv_timeout(WAITS_UNSAID) == Err(mpsc::RecvTimeoutError::Timeout) {
                link_format::aside(link_format::Note(link_format::sentence!(
                    "Waiting for another sandbox to be done starting or ending. If you paused one \
                     (Ctrl+Z), continue it, or end it."
                )));
            }
        });
        let done = flock(&folder, libc::LOCK_EX);
        drop(locked);
        done
    })?;
    Ok(folder)
}

/// `flock(2)`, asked again where a signal stopped it.
pub(super) fn flock(file: &std::fs::File, how: libc::c_int) -> std::io::Result<()> {
    loop {
        // SAFETY: flock on a descriptor `file` holds.
        if unsafe { libc::flock(file.as_raw_fd(), how) } == 0 {
            return Ok(());
        }
        let err = std::io::Error::last_os_error();
        if err.kind() != Interrupted {
            return Err(err);
        }
    }
}
