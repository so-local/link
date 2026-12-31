//! Which runs go on. Each holds a file of its own locked while it does, in a
//! folder beside the list, and is known in the list by that file's name. The
//! system lets the lock go however a run ends. So a run is told alive from any
//! process namespace that has the same settings, where its process's number
//! says nothing, and no later process is ever taken for it.

use std::collections::BTreeSet;
use std::io::ErrorKind::{DirectoryNotEmpty, NotFound, WouldBlock};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use anyhow::Context;

use super::list::flock;
use crate::constants::RUNS;

/// A run, alive until it's dropped.
pub(super) struct Run {
    pub(super) name: String,
    _lock: std::fs::File,
}

/// Begins a run whose list is in `dir`, which is locked.
pub(super) fn begin(dir: &Path) -> anyhow::Result<Run> {
    let runs = dir.join(RUNS);
    let name = link_files::random_token()?;
    let begin = || {
        link_files::create_private_dir(&runs)?;
        let path = runs.join(&name);
        let mut options = std::fs::OpenOptions::new();
        let lock = options
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        flock(&lock, libc::LOCK_EX)?;
        Ok::<_, std::io::Error>(lock)
    };
    let lock = begin().with_context(|| format!("holding a run in {}", runs.display()))?;
    Ok(Run { name, _lock: lock })
}

/// The runs that go on, but for `ending`.
pub(super) fn alive(dir: &Path, ending: Option<&str>) -> BTreeSet<String> {
    let mut alive = BTreeSet::new();
    for path in files(dir) {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if Some(name) != ending && goes_on(&path) {
            alive.insert(name.to_string());
        }
    }
    alive
}

/// Takes away the file of each run in `dir`, which is locked, but for those
/// `alive`, and the folder once it's empty.
pub(super) fn clear(dir: &Path, alive: &BTreeSet<String>) {
    let files = files(dir);
    let gone = |path: &&PathBuf| {
        let name = path.file_name().and_then(|name| name.to_str());
        name.is_none_or(|name| !alive.contains(name))
    };
    for path in files.iter().filter(gone) {
        link_format::aside_unless_missing(path, std::fs::remove_file(path));
    }
    if alive.is_empty() && !files.is_empty() {
        let runs = dir.join(RUNS);
        match std::fs::remove_dir(&runs) {
            Err(err) if !matches!(err.kind(), NotFound | DirectoryNotEmpty) => {
                link_format::aside_failed(&format!("remove {}", runs.display()), &err);
            }
            _ => {}
        }
    }
}

/// Each run's file in `dir`.
fn files(dir: &Path) -> Vec<PathBuf> {
    let runs = dir.join(RUNS);
    let read = std::fs::read_dir(&runs).and_then(|entries| {
        let paths = entries.map(|entry| Ok(entry?.path()));
        paths.collect::<std::io::Result<_>>()
    });
    match read {
        Ok(files) => files,
        Err(err) => {
            if err.kind() != NotFound {
                link_format::aside_failed(&format!("read {}", runs.display()), &err);
            }
            Vec::new()
        }
    }
}

/// Whether the run whose file is at `path` goes on. One that can't be told
/// does: nothing is taken from under it.
fn goes_on(path: &Path) -> bool {
    let shared = libc::LOCK_SH | libc::LOCK_NB;
    match std::fs::File::open(path).and_then(|file| flock(&file, shared)) {
        Ok(()) => false,
        Err(err) if err.kind() == NotFound => false,
        Err(err) if err.kind() == WouldBlock => true,
        Err(err) => {
            link_format::aside_failed(&format!("tell whether {} is locked", path.display()), &err);
            true
        }
    }
}
