//! A name in a folder, looked at or made empty there: by its folder's
//! handle, never through a link.

use std::os::unix::fs::MetadataExt;
use std::path::Path;

use link_files::nofollow::{Dir, Kind};

/// `path`, a folder, opened whole ([`Dir`]): what's made or removed in it
/// is by name in this very folder, so a folder above it swapped for a
/// link meanwhile changes nothing. Refused where its last part is a link,
/// or where a link on the way took it elsewhere.
pub(super) fn open_folder(path: &Path) -> std::io::Result<Dir> {
    let folder = Dir::open_unlinked(path)?;
    let opened = folder.metadata()?;
    let there = std::fs::metadata(path)?;
    if path.canonicalize()? != path || (opened.dev(), opened.ino()) != (there.dev(), there.ino()) {
        return Err(std::io::Error::other(format!(
            "{} isn't where it was",
            path.display()
        )));
    }
    Ok(folder)
}

/// [`open_folder`], to take what's in it away: a program that closed it
/// keeps nothing there, since this user is given its rights back.
pub(super) fn open_to_empty(path: &Path) -> std::io::Result<Dir> {
    crate::reopened::to_empty(path)?;
    open_folder(path)
}

/// What a name in a folder is, never following a link: its kind, and for
/// a file or folder its device, inode and size, read from the handle it
/// was opened as (none, and no size, where it can't be).
pub(super) struct Found {
    pub(super) kind: Kind,
    pub(super) dev: u64,
    pub(super) ino: u64,
    pub(super) size: u64,
}

/// `name` in `folder`, as it is ([`Found`]).
pub(super) fn found(folder: &Dir, name: &std::ffi::OsStr) -> std::io::Result<Found> {
    let kind = folder.kind(name)?;
    let (dev, ino, size) = match kind {
        // One that can't be opened (not readable) is none Link made.
        Kind::File | Kind::Folder => match folder.open_entry(name).and_then(|f| f.metadata()) {
            Ok(meta) => (meta.dev(), meta.ino(), meta.len()),
            Err(_) => (0, 0, u64::MAX),
        },
        Kind::Link | Kind::Other => (0, 0, u64::MAX),
    };
    Ok(Found {
        kind,
        dev,
        ino,
        size,
    })
}

/// What a placeholder that's a file holds: nothing, but in one git reads as
/// where a repository's rest is, that it's here. Git stops at an empty one.
pub(super) fn holds(name: &std::ffi::OsStr) -> &'static str {
    let names = &link_sandbox_contract::dot_files::get().repository;
    match name == names.commondir.as_str() {
        true => &names.here,
        false => "",
    }
}

/// Makes `name` in `folder`: a file ([`holds`]), or an empty folder; never
/// through a link, never over what's there.
fn make(folder: &Dir, name: &std::ffi::OsStr, file: bool) -> std::io::Result<()> {
    use std::io::Write;
    match file {
        true => folder
            .create_new(name, 0o644)?
            .write_all(holds(name).as_bytes()),
        false => folder.create_new_folder(name, 0o755).map(drop),
    }
}

/// [`make`], in `folder` at `path`: where a program took its owner's right
/// to write it away, that's given back first.
pub(super) fn make_in(
    folder: &Dir,
    path: Option<&Path>,
    name: &std::ffi::OsStr,
    file: bool,
) -> std::io::Result<()> {
    match (make(folder, name, file), path) {
        (Err(err), Some(path)) if err.kind() == std::io::ErrorKind::PermissionDenied => {
            crate::reopened::to_empty(path)?;
            make(folder, name, file)
        }
        (made, _) => made,
    }
}
