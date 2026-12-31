//! What a run made where nothing was, taken away as it ends and never lost:
//! put aside, under its own name in a folder no sandbox sees, and the command
//! that brings it back is said. In Link's own data folders it's kept for the
//! next run instead ([`within`]), and one that holds nothing, or only leads
//! elsewhere, is removed.

use std::ffi::{OsStr, OsString};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use link_files::nofollow::{Copying, Dir, Kind, Links, Stat};

use super::{Record, open_to_empty, within};
use crate::constants::{RECOVERED, SET_ASIDE};

/// What a sweep couldn't remove.
pub(super) struct Left {
    pub path: PathBuf,
    pub folder: PathBuf,
    why: std::io::Error,
    /// Its device and inode, where it could be seen.
    pub which: Option<(u64, u64)>,
}

impl std::fmt::Display for Left {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.path.display(), self.why)
    }
}

/// The first link on the way to `path` from `folder`, which had none when
/// its run started; `path` itself where there's none.
fn first_link(folder: &Path, path: &Path) -> PathBuf {
    let mut at = folder.to_path_buf();
    for part in path.strip_prefix(folder).unwrap_or(path).components() {
        at.push(part);
        if at.is_symlink() {
            return at;
        }
    }
    path.to_path_buf()
}

/// Puts `name` in `folder`, which is at `at`, aside: in a new folder of its
/// own in `dir`, where Link keeps what sandboxes hold. On another disk it's
/// copied there, and what no copy can be (a pipe) is let go. What can't be
/// copied whole, such as a file its program closed, gets a name beside where
/// it was that no tool reads. A folder its program closed is given back to
/// its owner first: none moves closed. Where it is now.
fn set_aside(folder: &Dir, at: &Path, name: &OsStr, dir: &Path) -> std::io::Result<PathBuf> {
    folder.owner_rights(name, 0o700, true)?;
    let all = dir.join(SET_ASIDE);
    link_files::create_private_dir(&all)?;
    let into = Dir::open(&all)?;
    let (number, own) = numbered(|number| {
        let name = OsString::from(number.to_string());
        Ok((name.clone(), into.create_new_folder(&name, 0o700)?))
    })?;
    let moved = match folder.rename_new_to(name, &own, name) {
        Err(err) if err.kind() == ErrorKind::CrossesDevices => {
            let copying = Copying {
                skip: &|path| !path.starts_with(name),
                private: false,
                ..Copying::private(Links::Keep)
            };
            match folder.copy_into(&own, &copying) {
                Ok(_) => folder.remove_all(name),
                Err(_) => {
                    // What was copied of it goes: all of it is beside.
                    if own.kind(name).is_ok() {
                        own.remove_all(name)?;
                    }
                    into.remove_folder(&number)?;
                    return numbered(|number| {
                        let mut beside = name.to_os_string();
                        beside.push(format!(".{SET_ASIDE}-{number}"));
                        folder.rename_new_to(name, folder, &beside)?;
                        Ok(at.join(&beside))
                    });
                }
            }
        }
        moved => moved,
    };
    match moved {
        Ok(()) => Ok(all.join(number).join(name)),
        Err(err) => {
            // Empty, unless what's copied couldn't be taken away after.
            let unused = into.remove_folder(&number);
            if let Err(kept) = unused
                && err.kind() != ErrorKind::NotFound
            {
                let place = all.join(&number);
                link_format::aside_failed(&format!("remove {}", place.display()), &kept);
            }
            Err(err)
        }
    }
}

/// What `make` answers for the first number, from 1, whose name isn't taken.
fn numbered<T>(mut make: impl FnMut(u32) -> std::io::Result<T>) -> std::io::Result<T> {
    let mut number = 1;
    loop {
        match make(number) {
            Err(err) if err.kind() == ErrorKind::AlreadyExists => number += 1,
            made => return made,
        }
    }
}

/// That what was at `path` is at `aside` now, and the command that brings
/// it back: on a line of its own, whole however narrow the terminal, and
/// never over what's there by then. In one of Link's folders (`links`), whose
/// agent reads this too, what works there instead, and for a repository the
/// command that copies its history without what would run.
pub(super) fn said(path: &Path, aside: &Path, links: bool) -> link_format::Report {
    let text = |path: &Path| path.display().to_string();
    let report = link_format::Report::warning(link_format::sentence!(
        "{} appeared while a sandbox ran here, so it was put aside.",
        link_format::Foreign::new(&text(path))
    ));
    if links {
        return found(
            report.why(link_format::prose!(
                "Its owner's tools would run what's in it. A project in a folder of its own \
                 inside this one stays."
            )),
            aside,
        );
    }
    let report = report.why(link_format::prose!("Your tools would run what's in it."));
    report
        .next(
            link_format::cmd!("mv -n {} {}", text(aside).as_str(), text(path).as_str()),
            link_format::phrase!("bring it back, if it's yours"),
        )
        // `mv -n` says nothing where it declines.
        .next(
            link_format::cmd!("ls -d {}", text(aside).as_str()),
            link_format::phrase!("see if it's still there, as when something has its name"),
        )
}

/// That what was at `path`, in one of Link's folders, is `kept` for the next
/// run there.
fn said_kept(path: &Path, kept: &Path) -> link_format::Report {
    let report = link_format::Report::warning(link_format::sentence!(
        "{} is kept for the next command here, and not shown outside the sandbox.",
        link_format::Foreign::new(&path.display().to_string())
    ));
    let why = link_format::prose!("Its owner's tools would run what's in it.");
    found(report.why(why), kept)
}

/// `report`, with how the owner of what was at `path` gets to it where it is
/// now, `at`: a repository's history by a copy, which has none of its hooks
/// or settings, under a name of its own in a folder the owner picks. One in the
/// folder `path` is in could be a link its agent left there.
fn found(report: link_format::Report, at: &Path) -> link_format::Report {
    let head = &link_sandbox_contract::dot_files::get().repository.head;
    let text = at.display().to_string();
    match (at.join(head).is_file(), super::which(at)) {
        (true, Some((_, number))) => report.next(
            link_format::cmd!(
                "git clone --no-local {} {}",
                text.as_str(),
                format!("{RECOVERED}-{number}").as_str()
            ),
            link_format::phrase!("copy its history, in a folder of your own"),
        ),
        _ => report.next(
            link_format::cmd!("ls -d {}", text.as_str()),
            link_format::phrase!("find it, outside the sandbox"),
        ),
    }
}

/// Takes `name` in `folder`, at `path`, where `record` sweeps, out of sight and
/// says where to: kept for the next run where it's in one of `data`
/// ([`within`]), and aside in `dir` where it isn't, or can't be.
fn put_away(
    folder: &Dir,
    name: &OsStr,
    path: &Path,
    record: &Record,
    dir: &Path,
    data: &[PathBuf],
) -> std::io::Result<()> {
    let (rel, at) = (path.strip_prefix(&record.folder), path.parent());
    match rel.map(|rel| within::keep(folder, name, &record.folder, rel, data)) {
        Ok(Ok(Some(kept))) => {
            link_format::aside(said_kept(path, &kept));
            return Ok(());
        }
        Ok(Err(err)) if err.kind() != ErrorKind::CrossesDevices => {
            link_format::aside_failed(&format!("keep {} for the next run", path.display()), &err);
        }
        _ => {}
    }
    let links = link_sandbox_contract::dot_files::in_swept(&record.folder, data);
    let aside = set_aside(folder, at.unwrap_or(path), name, dir)?;
    link_format::aside(said(path, &aside, links));
    Ok(())
}

/// Removes `name`, in one of Link's folders, where it holds nothing or is no
/// file or folder, a link itself: whether it did. What holds something stays.
fn removed(folder: &Dir, name: &OsStr, there: &Stat) -> std::io::Result<bool> {
    let gone = match there.kind {
        Kind::Folder => folder.remove_folder(name),
        Kind::File if there.size > 0 => return Ok(false),
        _ => folder.remove_file(name),
    };
    match gone {
        Err(err) if err.kind() == ErrorKind::DirectoryNotEmpty => Ok(false),
        gone => gone.map(|()| true),
    }
}

/// Takes away what's at the path of each of `swept`, all it holds with it:
/// put aside in `dir` ([`set_aside`]), but for one in `data`, Link's own data
/// folders, which is kept there ([`put_away`]), or removed where it holds
/// nothing. Its folder is opened without following a link, and a
/// link there or on the way removed itself, never followed. One with a
/// device and inode is removed only while that's what is there: what a
/// person made in its place since is theirs. So is an empty file of `made`,
/// the placeholders Link has there now, by device and inode. Nothing there is nothing to
/// do. What's left is every other one.
pub(super) fn sweep(
    swept: &[Record],
    made: &[(u64, u64)],
    dir: &Path,
    data: &[PathBuf],
) -> Vec<Left> {
    use ErrorKind::{NotFound, PermissionDenied};
    let mut left = Vec::new();
    for record in swept {
        let was = (record.dev, record.ino);
        let path = first_link(&record.folder, &record.path);
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            continue;
        };
        let kept = |why, which| Left {
            path: path.clone(),
            folder: record.folder.clone(),
            why,
            which,
        };
        let folder = match open_to_empty(parent) {
            Ok(folder) => folder,
            Err(why) if why.kind() == PermissionDenied => {
                left.push(kept(why, None));
                continue;
            }
            // A folder above it that's gone, or a link now, holds nothing
            // of it to remove.
            Err(_) => continue,
        };
        let there = folder.stat(name);
        // Link's own, which another run holds, and may have mounted over.
        let empty = |there: &Stat| match there.kind {
            Kind::File => there.size == 0,
            Kind::Folder => folder
                .folder(name)
                .and_then(|there| there.names())
                .is_ok_and(|names| names.is_empty()),
            Kind::Link | Kind::Other => false,
        };
        if let Ok(there) = &there
            && empty(there)
            && made.contains(&(there.dev, there.ino))
        {
            continue;
        }
        let which = |there: &Stat| (there.dev, there.ino);
        if there.as_ref().is_err_and(|err| err.kind() == NotFound) {
            continue;
        }
        if was != (0, 0) && there.as_ref().is_ok_and(|there| which(there) != was) {
            continue;
        }
        let links = link_sandbox_contract::dot_files::in_swept(&record.folder, data);
        let empty = match &there {
            Ok(there) if links => removed(&folder, name, there),
            _ => Ok(false),
        };
        let taken = empty.and_then(|empty| match empty {
            true => Ok(()),
            false => put_away(&folder, name, &path, record, dir, data),
        });
        match taken {
            Ok(()) => {}
            Err(err) if err.kind() == NotFound => {}
            Err(why) => left.push(kept(why, there.ok().as_ref().map(which))), // it was gone before, or can't be seen
        }
    }
    left
}

#[cfg(test)]
mod tests;
