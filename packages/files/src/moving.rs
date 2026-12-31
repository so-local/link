//! A folder or a file moved whole, wherever it goes: renamed, or, onto
//! another disk, where no rename reaches, copied, checked, and only then
//! removed.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use anyhow::{Context, ensure};

use crate::layout::temporary_name;
use crate::nofollow::{Dir, Kind};

/// Moves `from`, a folder, a file or a link, to `to`, where nothing is.
/// On one disk it's one rename. On two, it's copied beside `to` under a
/// temporary name, each file as it is, its mode and time with it, and a
/// link as the same link; read back and compared; written through to the
/// disk; and renamed to `to`. Only then does `from` go, renamed away from
/// its name first, so what's at `from` is always whole: a stop at any
/// point leaves it whole at `from`, at `to`, or at both. A pipe or a
/// socket holds nothing, and stays behind.
///
/// Nothing may write in `from` meanwhile: a file that changed while it
/// was copied is an error, and `from` stays.
pub fn move_whole(from: &Path, to: &Path) -> anyhow::Result<()> {
    let moving = || format!("moving {} to {}", from.display(), to.display());
    ensure!(
        to.symlink_metadata().is_err(),
        "{} is there already, so {} isn't moved over it",
        to.display(),
        from.display()
    );
    match std::fs::rename(from, to) {
        Err(err) if err.kind() == io::ErrorKind::CrossesDevices => {
            copy_then_remove(from, to).with_context(moving)
        }
        done => done.with_context(moving),
    }
}

/// Moves the file `name` in `from` to `to` in the folder `into`, which
/// another may write: what's there, a link itself, is replaced where
/// `over`, and refused (`AlreadyExists`) where not. Onto another disk it's
/// copied beside `to` first, its mode, but for what this user's own mask
/// leaves out, and its time with it, so `to` is never there in part.
pub fn move_file(from: &Dir, name: &OsStr, into: &Dir, to: &OsStr, over: bool) -> io::Result<()> {
    let put = |dir: &Dir, name: &OsStr| match over {
        true => dir.rename_to(name, into, to),
        false => dir.rename_new_to(name, into, to),
    };
    match put(from, name) {
        Err(err) if err.kind() == io::ErrorKind::CrossesDevices => {}
        done => return done,
    }
    let beside = OsString::from(temporary_name());
    let copied = (|| {
        let mut source = from.open_file(name, libc::O_RDONLY, 0)?;
        let meta = source.metadata()?;
        let mut copy = into.create_new(&beside, meta.permissions().mode() & 0o777)?;
        io::copy(&mut source, &mut copy)?;
        copy.set_modified(meta.modified()?)?;
        copy.sync_all()?;
        put(into, &beside)
    })();
    if let Err(err) = copied {
        return Err(match into.remove_file(&beside) {
            Err(left) if left.kind() != io::ErrorKind::NotFound => io::Error::new(
                err.kind(),
                format!(
                    "{err}; and removing its copy {} failed: {left}",
                    beside.to_string_lossy()
                ),
            ),
            _ => err,
        });
    }
    from.remove_file(name)
}

/// `path`'s folder, held open, and its name there.
fn within(path: &Path) -> anyhow::Result<(Dir, &OsStr)> {
    let folder = path
        .parent()
        .with_context(|| format!("{} is in no folder", path.display()))?;
    let name = path
        .file_name()
        .with_context(|| format!("{} has no name", path.display()))?;
    let dir = Dir::open(folder).with_context(|| format!("opening {}", folder.display()))?;
    Ok((dir, name))
}

fn copy_then_remove(from: &Path, to: &Path) -> anyhow::Result<()> {
    let (source, name) = within(from)?;
    let (target, named) = within(to)?;
    let beside = OsString::from(temporary_name());
    let copied = copy(&source, name, &target, &beside, from)
        .and_then(
            |()| match differing(&source, name, &target, &beside, from)? {
                None => Ok(()),
                Some(Differing::Mode(path)) => Err(unkept(&path)),
                Some(Differing::Rest(path)) => Err(anyhow::anyhow!(
                    "{} changed while it was copied: stop what writes it, and try again",
                    path.display()
                )),
            },
        )
        .and_then(|()| Ok(target.rename_new_to(&beside, &target, named)?))
        .and_then(|()| Ok(target.sync_all()?));
    if let Err(err) = copied {
        return Err(match remove(&target, &beside, to) {
            Ok(()) => err,
            Err(left) => err.context(format!("{left:#}")),
        });
    }
    // Whole where it goes now.
    remove_whole(from)
}

/// Removes `path`, a folder, a file or a link: renamed away from its name
/// before any of it goes, so a stop never leaves a part of it there.
pub fn remove_whole(path: &Path) -> anyhow::Result<()> {
    let (dir, name) = within(path)?;
    let removing = || format!("removing {}", path.display());
    let going = OsString::from(temporary_name());
    dir.rename(name, &going).with_context(removing)?;
    dir.sync_all().with_context(removing)?;
    remove(&dir, &going, path)
}

/// Removes `name` in `dir`, beside `shown`, a temporary name no one's only
/// copy is under: what of it can't go is an error saying where it is. One
/// that isn't there is as good.
fn remove(dir: &Dir, name: &OsStr, shown: &Path) -> anyhow::Result<()> {
    match dir.remove_all(name) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err).with_context(|| {
            format!(
                "a copy of {} stays, {}",
                shown.display(),
                shown.with_file_name(name).display()
            )
        }),
        _ => Ok(()),
    }
}

/// Why `path` can't go: the disk it goes to doesn't keep its mode, as FAT
/// doesn't, so a script or a private file would come to be another.
fn unkept(path: &Path) -> anyhow::Error {
    anyhow::anyhow!(
        "{} can't keep its permissions on the disk it goes to: put that folder on a disk that \
         keeps them (FAT and exFAT don't), and try again",
        path.display()
    )
}

/// `err`, of reading `path`: what to do where it's the file's own
/// permissions.
fn unread(err: io::Error, path: &Path) -> anyhow::Error {
    let denied = err.kind() == io::ErrorKind::PermissionDenied;
    let err = anyhow::Error::new(err);
    match denied {
        true => err.context(format!(
            "you may not read {}: give yourself access to it (chmod u+rwX), and try again",
            path.display()
        )),
        false => err.context(format!("copying {}", path.display())),
    }
}

/// Copies `name` in `from` to `to` as `named`, never through a link, each
/// file and folder written through to the disk.
fn copy(from: &Dir, name: &OsStr, to: &Dir, named: &OsStr, shown: &Path) -> anyhow::Result<()> {
    let reading = || format!("copying {}", shown.display());
    let stat = from.stat(name).with_context(reading)?;
    match stat.kind {
        Kind::Link => {
            let target = from.read_link(name).with_context(reading)?;
            to.symlink(&target, named).with_context(reading)?;
        }
        Kind::File => {
            let mut source = from.open_entry(name).map_err(|err| unread(err, shown))?;
            let mut copy = to.create_new(named, 0o600).with_context(reading)?;
            io::copy(&mut source, &mut copy).with_context(reading)?;
            let meta = source.metadata().with_context(reading)?;
            copy.set_permissions(std::fs::Permissions::from_mode(stat.mode & 0o777))
                .map_err(|err| unkept(shown).context(err))?;
            copy.set_modified(meta.modified().with_context(reading)?)
                .and_then(|()| copy.sync_all())
                .with_context(reading)?;
        }
        Kind::Folder => {
            let source = from.folder(name).map_err(|err| unread(err, shown))?;
            let copy_of = to.create_new_folder(named, 0o700).with_context(reading)?;
            for entry in source.names().map_err(|err| unread(err, shown))? {
                copy(&source, &entry, &copy_of, &entry, &shown.join(&entry))?;
            }
            copy_of
                .set_mode(stat.mode & 0o777)
                .map_err(|err| unkept(shown).context(err))?;
            // Opened to read, whatever its mode now lets a new handle do.
            copy_of.sync_all().with_context(reading)?;
        }
        Kind::Other => {}
    }
    Ok(())
}

/// Whether what's at `a` and at `b` hold the same: the same names, each
/// the same kind, mode, bytes and link. What no move carries, a pipe or a
/// socket, isn't compared.
pub fn same(a: &Path, b: &Path) -> anyhow::Result<bool> {
    let (at_a, name_a) = within(a)?;
    let (at_b, name_b) = within(b)?;
    Ok(differing(&at_a, name_a, &at_b, name_b, a)?.is_none())
}

/// The first of a tree that isn't the same in another, by where it is.
#[derive(Debug, PartialEq)]
enum Differing {
    /// Its mode alone.
    Mode(PathBuf),
    /// Its kind, names, bytes or link.
    Rest(PathBuf),
}

/// What of `in_a`, shown as `shown`, isn't the same as `in_b`: none when
/// they hold the same ([`same`]).
fn differing(
    a: &Dir,
    in_a: &OsStr,
    b: &Dir,
    in_b: &OsStr,
    shown: &Path,
) -> anyhow::Result<Option<Differing>> {
    let rest = || Some(Differing::Rest(shown.to_path_buf()));
    let (stat_a, stat_b) = (a.stat(in_a)?, b.stat(in_b)?);
    if stat_a.kind != stat_b.kind {
        return Ok(rest());
    }
    // A link's own mode is its system's.
    if stat_a.kind != Kind::Link && stat_a.mode & 0o777 != stat_b.mode & 0o777 {
        return Ok(Some(Differing::Mode(shown.to_path_buf())));
    }
    let same = match stat_a.kind {
        Kind::Link => a.read_link(in_a)? == b.read_link(in_b)?,
        Kind::File => same_bytes(a.open_entry(in_a)?, b.open_entry(in_b)?)?,
        Kind::Folder => {
            let (a, b) = (a.folder(in_a)?, b.folder(in_b)?);
            let names = carried(&a)?;
            if names != carried(&b)? {
                return Ok(rest());
            }
            for name in names {
                let found = differing(&a, &name, &b, &name, &shown.join(&name))?;
                if found.is_some() {
                    return Ok(found);
                }
            }
            true
        }
        Kind::Other => true,
    };
    Ok(if same { None } else { rest() })
}

/// The names in `dir` a move carries, in order.
fn carried(dir: &Dir) -> anyhow::Result<Vec<OsString>> {
    let mut names = Vec::new();
    for name in dir.names()? {
        if dir.stat(&name)?.kind != Kind::Other {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

fn same_bytes(a: std::fs::File, b: std::fs::File) -> io::Result<bool> {
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let (mut a, mut b) = (io::BufReader::new(a), io::BufReader::new(b));
    let (mut in_a, mut in_b) = (vec![0; 64 << 10], vec![0; 64 << 10]);
    loop {
        let read = a.read(&mut in_a)?;
        if read == 0 {
            // Neither holds more: one that grew meanwhile isn't the same.
            return Ok(b.read(&mut in_b[..1])? == 0);
        }
        match b.read_exact(&mut in_b[..read]) {
            Ok(()) if in_a[..read] == in_b[..read] => {}
            Ok(()) => return Ok(false),
            Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => return Ok(false),
            Err(err) => return Err(err),
        }
    }
}

#[cfg(test)]
mod tests;
