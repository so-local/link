//! Where what a program made at a name swept in one of Link's own folders
//! lives between runs, so that it's there for the next: in the folder's own
//! `.lnk/kept`, by a name no tool looks for. Each run mounts it, writable,
//! where it was made, over an empty placeholder, and hides `.lnk/kept` itself.
//! So a repository's history goes on from one run to the next, is never where
//! a person's tools would run it, and goes wherever its folder does: a move, a
//! backup, a delete.

use std::ffi::{OsStr, OsString};
use std::io::ErrorKind::{AlreadyExists, DirectoryNotEmpty, NotFound};
use std::path::{Component, Path, PathBuf};

use link_files::nofollow::{Dir, Kind};

use super::Wanted;
use super::names::open_folder;
use crate::constants::KEPT_WITHIN;

/// One that's kept, for a run to mount.
#[derive(Debug, PartialEq)]
pub(super) struct Kept {
    /// Where it's mounted, and the placeholder there.
    pub(super) over: Wanted,
    /// Where it is.
    pub(super) from: PathBuf,
}

/// Where in its folder what's at `rel` there is kept, each name told apart from
/// the one a tool looks for. None for a path that isn't plain.
fn names(rel: &Path) -> Option<Vec<OsString>> {
    let mut names: Vec<OsString> = KEPT_WITHIN.iter().map(OsString::from).collect();
    for part in rel.components() {
        let Component::Normal(name) = part else {
            return None;
        };
        names.push(match name.to_string_lossy().strip_prefix('.') {
            Some(plain) => format!("dot-{plain}").into(),
            None => name.to_os_string(),
        });
    }
    Some(names)
}

/// Where what's at `rel` in `folder` is kept, whether or not anything is: only
/// where `folder` is in one of `data`, Link's data folders.
fn place(folder: &Path, rel: &Path, data: &[PathBuf]) -> Option<PathBuf> {
    let links = link_sandbox_contract::dot_files::in_swept(folder, data);
    let names = names(rel).filter(|_| links)?;
    Some(
        folder
            .iter()
            .chain(names.iter().map(OsString::as_os_str))
            .collect(),
    )
}

/// The folder all that's kept of `folder` is in, where it's there: what's in
/// it shows only where it's mounted.
pub(super) fn all(folder: &Path) -> Option<PathBuf> {
    let at = KEPT_WITHIN
        .iter()
        .fold(folder.to_path_buf(), |at, name| at.join(name));
    at.canonicalize()
        .is_ok_and(|real| real == at && at.is_dir())
        .then_some(at)
}

/// What's kept for `one`, a path that's swept: a file or a folder, never
/// anything a link leads to.
pub(super) fn kept(one: &Wanted, data: &[PathBuf]) -> Option<Kept> {
    let from = place(&one.folder, &one.rel, data)?;
    let meta = from.symlink_metadata().ok()?; // most often there's none
    let whole = from.canonicalize().is_ok_and(|real| real == from);
    ((meta.is_file() || meta.is_dir()) && whole).then(|| Kept {
        over: Wanted {
            file: meta.is_file(),
            ..one.clone()
        },
        from,
    })
}

/// Keeps `name` in `holder`, which is at `rel` in `folder`: where it is now,
/// or None where nothing is kept of `folder`, or one of that name already is.
pub(super) fn keep(
    holder: &Dir,
    name: &OsStr,
    folder: &Path,
    rel: &Path,
    data: &[PathBuf],
) -> std::io::Result<Option<PathBuf>> {
    let (Some(place), Some(mut names)) = (place(folder, rel, data), names(rel)) else {
        return Ok(None);
    };
    let Some(last) = names.pop() else {
        return Ok(None);
    };
    holder.owner_rights(name, 0o700, true)?;
    let mut into = open_folder(folder)?;
    for name in &names {
        into = into.create_folder(name, 0o700)?;
    }
    match holder.rename_new_to(name, &into, &last) {
        Ok(()) => Ok(Some(place)),
        Err(err) if err.kind() == AlreadyExists => Ok(None),
        Err(err) => Err(err),
    }
}

/// Takes away what's kept of `rel` in `folder` once a program emptied it, and
/// each folder on the way that holds nothing else.
pub(super) fn tidy(folder: &Path, rel: &Path, data: &[PathBuf]) -> std::io::Result<()> {
    let Some(at) = place(folder, rel, data) else {
        return Ok(());
    };
    let done = |err: &std::io::Error| matches!(err.kind(), NotFound | DirectoryNotEmpty);
    for at in at.ancestors().take_while(|at| *at != folder) {
        let (Some(parent), Some(name)) = (at.parent(), at.file_name()) else {
            return Ok(());
        };
        let taken = open_folder(parent).and_then(|parent| {
            let there = parent.stat(name)?;
            match there.kind {
                Kind::Folder => parent.remove_folder(name),
                Kind::File if there.size == 0 => parent.remove_file(name),
                _ => Err(DirectoryNotEmpty.into()),
            }
        });
        match taken {
            Err(err) if done(&err) => return Ok(()),
            taken => taken?,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
