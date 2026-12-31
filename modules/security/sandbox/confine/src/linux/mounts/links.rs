//! The links runs left where a hook manager's settings go. Such a link
//! can't be kept read only, so one of yours refuses the sandbox; one a
//! program made is let be, or it would stop the next start
//! ([`crate::dotfiles::refuse_unkept`]). Whose it is shows only as the run
//! that made it ends, so each is kept then, as the very link it is.

use std::collections::BTreeSet;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::list::read;
use super::{Listed, Record, locked, runs};
use crate::dotfiles::Entry;

/// A link a run left: it alone, not another made there since.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Link {
    path: PathBuf,
    dev: u64,
    ino: u64,
    /// When it was made.
    made: (i64, i64),
}

/// The link at `path`, as it is; None where there's none.
fn link(path: &Path) -> Option<Link> {
    let meta = path
        .symlink_metadata()
        .ok() // one that can't be looked at is no run's to have left
        .filter(|meta| meta.file_type().is_symlink())?;
    Some(Link {
        path: path.to_path_buf(),
        dev: meta.dev(),
        ino: meta.ino(),
        made: (meta.mtime(), meta.mtime_nsec()),
    })
}

/// Places a hook manager reads, each with the link there as a run started.
pub(super) type Places = Vec<(PathBuf, Option<Link>)>;

/// Each place in `folders` a hook manager reads, or on the way to one, and
/// the link there now: another one there when the run ends was made while
/// it ran.
pub(super) fn now_in<'a>(folders: impl Iterator<Item = &'a PathBuf>) -> Places {
    let names: BTreeSet<&Path> = crate::dotfiles::hook_managers()
        .iter()
        .flat_map(|name| Path::new(name).ancestors())
        .filter(|rel| !rel.as_os_str().is_empty())
        .collect();
    folders
        .collect::<BTreeSet<_>>()
        .into_iter()
        .flat_map(|folder| names.iter().map(|name| folder.join(name)))
        .map(|path| (path.clone(), link(&path)))
        .collect()
}

/// Keeps each link now at one of `places` that wasn't there before in
/// `dir`'s list, and drops those that are gone.
pub(super) fn note(dir: &Path, places: &Places) -> anyhow::Result<()> {
    let made: Vec<Link> = places
        .iter()
        .filter_map(|(path, before)| link(path).filter(|now| before.as_ref() != Some(now)))
        .collect();
    if made.is_empty() {
        return Ok(());
    }
    locked(dir, |Listed { links, .. }| {
        links.retain(|kept| link(&kept.path).as_ref() == Some(kept));
        for one in made {
            if !links.contains(&one) {
                links.push(one);
            }
        }
        Ok(())
    })
}

/// Whether the link at `entry` is a run's, by `dir`'s list: one it left, or
/// one the next start takes away, the run that made it gone.
pub(crate) fn left(dir: &Path, entry: &Entry) -> bool {
    let path = entry.path();
    let alive = runs::alive(dir, None);
    let gone = |record: &Record| {
        record.sweep && record.path == path && !record.holders.iter().any(|run| alive.contains(run))
    };
    read(dir).is_some_and(|listed| {
        entry.managed && is_left(&listed.links, &path) || listed.records.iter().any(gone)
    })
}

/// Whether the link at `path` is one of `links`, which runs left.
pub(super) fn is_left(links: &[Link], path: &Path) -> bool {
    link(path).is_some_and(|there| links.contains(&there))
}
