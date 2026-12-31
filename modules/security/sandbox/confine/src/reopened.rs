//! A folder a sandbox writes, given back to its owner to look in.
//!
//! A program owns what it writes, so it may close its folder to reading
//! and leave it so. What's in it can't then be seen, and what can't be
//! seen can't be kept. The next run opens it again first, once what it was
//! given is checked, so a program closing its folder hides nothing in it,
//! and never stops the next start.
//!
//! Each folder is reached from `/` one part at a time, never through a
//! link, and judged and opened as the one reached: a program swapping one
//! for a link meanwhile has nothing opened where that leads.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io::{Error, ErrorKind};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, ensure};
use link_files::nofollow::Dir;

use crate::Common;
use crate::git_settings::Named;

/// The rights to list and search a folder, and to take names out of it too.
const LOOKED_IN: u32 = 0o500;
const EMPTIED: u32 = 0o700;

/// Gives this user the right to list and search each folder of what
/// `policy` writes that closes what's kept there: what it writes, and each
/// on the way to what else it's given or refused inside, or to what git's
/// settings name there. `policy` is resolved ([`crate::resolve_files`]) and has
/// passed every check. An error where one opened shows a grant to lead
/// elsewhere than was checked.
///
/// A program in the sandbox may set the same, so this opens nothing it
/// couldn't. One that stays closed is refused by name as the sandbox
/// starts ([`crate::dotfiles::refuse_unkept`]).
///
/// What git's settings name, read on the way, for [`crate::Rules::opened`].
pub fn reopen(policy: &link_sandbox_client::Confinement) -> anyhow::Result<Named> {
    let (opened, named) = through(&Files::of(policy), true)?;
    let commands = policy.commands.clone().listed().unwrap_or_default();
    for path in policy.write.iter().chain(&policy.read).chain(&commands) {
        // Taken as named while a folder above it was closed.
        if opened.iter().any(|at| path != at && path.starts_with(at)) {
            let real = crate::resolve_grant(path)?;
            ensure!(
                real == *path,
                "{} leads to {}, through a folder that was closed when it was checked; start it \
                 again",
                path.display(),
                real.display()
            );
        }
    }
    // What's hidden is followed again as each run starts.
    Ok(named)
}

/// The outermost of the folders [`reopen`] would open for `policy`, none
/// opened: what's in one can't be told.
pub fn closed(policy: &link_sandbox_client::Confinement) -> anyhow::Result<Vec<PathBuf>> {
    let (closed, _) = through(&Files::of(policy), false)?;
    Ok(closed.into_iter().collect())
}

/// [`reopen`], for `common`'s paths as each run of a saved command starts:
/// its last may have closed them. What git's settings name there now.
pub(crate) fn again(common: &Common) -> anyhow::Result<Named> {
    let files = Files {
        write: &common.write,
        read: &common.read,
        open: &common.open,
        keep: &common.keep,
        hide: &common.closed,
    };
    Ok(through(&files, true)?.1)
}

/// The folders and files a policy names, resolved.
struct Files<'a> {
    write: &'a [PathBuf],
    read: &'a [PathBuf],
    /// Of `write`, those whose dot files are written too.
    open: &'a [PathBuf],
    /// In `write`, those only read.
    keep: &'a [PathBuf],
    hide: &'a [PathBuf],
}

impl<'a> Files<'a> {
    fn of(policy: &'a link_sandbox_client::Confinement) -> Self {
        Self {
            write: &policy.write,
            read: &policy.read,
            open: &policy.write_dot_files,
            keep: &policy.keep,
            hide: &policy.hide,
        }
    }
}

/// What a look at a path finds.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Seen {
    There(Is),
    /// It surely isn't there.
    Missing,
    /// In a folder of another user's that's closed to this one, and so to
    /// every program it runs.
    Theirs,
    /// In this folder of the user's own, closed to them: a program may
    /// open it.
    Closed(PathBuf),
}

/// Which file or folder something is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Is {
    pub(crate) dev: u64,
    pub(crate) ino: u64,
    pub(crate) folder: bool,
}

impl Is {
    pub(crate) fn of(meta: &std::fs::Metadata) -> Self {
        use std::os::unix::fs::MetadataExt;
        Self {
            dev: meta.dev(),
            ino: meta.ino(),
            folder: meta.is_dir(),
        }
    }
}

/// What's at `path`, as far as this user may look.
pub(crate) fn look(path: &Path) -> std::io::Result<Seen> {
    match path.symlink_metadata() {
        Ok(meta) => Ok(Seen::There(Is::of(&meta))),
        Err(err) if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(Seen::Missing)
        }
        Err(err) if err.kind() == ErrorKind::PermissionDenied => {
            closed_at(path.parent().unwrap_or(path))
        }
        Err(err) => Err(err),
    }
}

/// Whose `folder` is, which couldn't be looked in: the innermost that can be
/// looked at, of it and those above, is the one that's closed.
pub(crate) fn closed_at(folder: &Path) -> std::io::Result<Seen> {
    use std::os::unix::fs::MetadataExt;
    for above in folder.ancestors() {
        match above.symlink_metadata() {
            Err(err) if err.kind() == ErrorKind::PermissionDenied => {}
            Err(err) => return Err(err),
            // SAFETY: geteuid has no preconditions.
            Ok(meta) if meta.uid() == unsafe { libc::geteuid() } => {
                return Ok(Seen::Closed(above.to_path_buf()));
            }
            Ok(_) => return Ok(Seen::Theirs),
        }
    }
    Err(Error::from(ErrorKind::PermissionDenied))
}

/// The folders on the way to `files` closed to this user, opened with
/// `give`, and what git's settings name once they are.
fn through(files: &Files<'_>, give: bool) -> anyhow::Result<(BTreeSet<PathBuf>, Named)> {
    let home = crate::resolve(&link_files::home_dir());
    let mut given: Vec<PathBuf> = files
        .write
        .iter()
        .chain(files.read)
        .chain(files.open)
        .chain(files.keep)
        .cloned()
        .collect();
    let mut found = BTreeSet::new();
    loop {
        // What's hidden is covered where it is, which a closed folder above it
        // would keep unknown. A link in one opened may lead on.
        for path in files.hide {
            let leads = crate::links::leads(path);
            let leads = leads.with_context(|| format!("looking at {}", path.display()))?;
            given.extend(leads.parent().map(Path::to_path_buf)); // `/` has none
        }
        let kept = crate::dotfiles::kept(files.write, files.open);
        let named = crate::git_settings::named(&kept, &home)?;
        let on = [&given[..], &crate::dotfiles::ways(&kept, &named)].concat();
        let mut on = ways(files.write, &on);
        on.retain(|way| !found.contains(way));
        // One opened may hold settings that name more.
        let more = open(&on, give);
        let last = more.is_empty() || !give;
        found.extend(more);
        if last {
            return Ok((found, named));
        }
    }
}

/// Each folder of `write`, and each in one of them on the way to one of
/// `inside`, which is one itself: the outermost first, since one inside
/// can't be reached before.
fn ways(write: &[PathBuf], inside: &[PathBuf]) -> BTreeSet<PathBuf> {
    let grants: BTreeSet<&Path> = write.iter().map(PathBuf::as_path).collect();
    let mut found = BTreeSet::new();
    for path in write.iter().chain(inside) {
        let outermost = path.ancestors().filter(|above| grants.contains(above));
        let Some(outermost) = outermost.last() else {
            continue;
        };
        let in_it = path.ancestors().take_while(|at| at.starts_with(outermost));
        found.extend(in_it.map(Path::to_path_buf));
    }
    found
}

/// Gives this user the right to list and search each of `folders` that's
/// theirs and lacks it, or without `give` only finds them. One that can't
/// be opened is said.
fn open(folders: &BTreeSet<PathBuf>, give: bool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for folder in folders {
        match one(folder, LOOKED_IN, give) {
            Ok(false) => {}
            Ok(true) => found.push(folder.clone()),
            // A link on the way, or what isn't a folder: nothing of it is
            // mounted, and its grant's refusal says so.
            Err(err)
                if err.kind() == ErrorKind::NotADirectory
                    || err.raw_os_error() == Some(libc::ELOOP) => {}
            // In one found closed, not opened.
            Err(err) if !give && err.kind() == ErrorKind::PermissionDenied => {}
            Err(err) => link_format::aside(link_format::Note(link_format::sentence!(
                "{} is closed to its owner, and couldn't be opened ({}).",
                link_format::Foreign::new(&folder.display().to_string()),
                link_format::Foreign::new(&err.to_string())
            ))),
        }
    }
    found
}

/// Gives this user the right to take away what's in `folder`, and to list
/// and search each folder on the way to it: only one a sandbox closed is
/// closed to its own owner, or nothing could have started there.
pub(crate) fn to_empty(folder: &Path) -> std::io::Result<()> {
    let mut way: Vec<&Path> = folder.ancestors().skip(1).collect();
    way.reverse();
    for above in way {
        one(above, LOOKED_IN, true)?;
    }
    one(folder, EMPTIED, true).map(drop)
}

/// Whether this user owns `folder` and lacks one of `rights` to it, given
/// with `give`: false where it isn't there. Root's own too: root passes any
/// here, but not inside, where it has no more rights than anyone.
fn one(folder: &Path, rights: u32, give: bool) -> std::io::Result<bool> {
    let (Some(parent), Some(name)) = (folder.parent(), folder.file_name()) else {
        return Ok(false);
    };
    let found = reached(parent).and_then(|dir| dir.owner_rights(name, rights, give));
    match found {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        found => found,
    }
}

/// `folder`, an absolute path, from `/` one part at a time: a link on the
/// way is refused, never followed.
fn reached(folder: &Path) -> std::io::Result<Dir> {
    let name = |part| match part {
        Component::Normal(name) => Ok(name),
        _ => Err(Error::from(ErrorKind::InvalidInput)),
    };
    let mut parts = folder.components();
    if parts.next() != Some(Component::RootDir) {
        return Err(Error::from(ErrorKind::InvalidInput));
    }
    parts.try_fold(Dir::root_to_pass()?, |dir, part| {
        name(part).and_then(|name: &OsStr| dir.passing(name, false, 0))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn mode(path: &Path, bits: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(bits)).unwrap();
    }

    fn bits(path: &Path) -> u32 {
        path.symlink_metadata().unwrap().permissions().mode() & 0o7777
    }

    /// Each folder on the way to a grant inside another is opened, and
    /// only for its owner. One nobody granted, and what a link leads to,
    /// stay as they are.
    #[test]
    fn only_the_folders_granted_are_opened_and_only_to_their_owner() {
        let temp = link_test_kit::TempDir::new("reopened");
        let root = temp.canonicalize().unwrap();
        let (outer, between) = (root.join("outer"), root.join("outer/between"));
        let (inner, beside) = (between.join("inner"), root.join("beside"));
        for folder in [&inner, &beside] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let link = root.join("link");
        std::os::unix::fs::symlink(&beside, &link).unwrap();
        for folder in [&inner, &between, &outer, &beside] {
            mode(folder, 0o000);
        }
        let given = [inner.clone(), outer.clone(), link];
        open(&ways(&given, &given), true);
        let found = (bits(&outer), bits(&between), bits(&inner), bits(&beside));
        for folder in [&outer, &between, &inner, &beside] {
            mode(folder, 0o755);
        }
        assert_eq!(found, (0o500, 0o500, 0o500, 0o000));
    }
    /// A folder on the way swapped for a link takes nothing elsewhere: what
    /// it leads to keeps its mode, whichever way it's reached.
    #[test]
    fn a_link_on_the_way_opens_nothing_where_it_leads() {
        let temp = link_test_kit::TempDir::new("reopened-link");
        let root = temp.canonicalize().unwrap();
        let (outer, theirs) = (root.join("outer"), root.join("theirs"));
        std::fs::create_dir_all(theirs.join("inner")).unwrap();
        std::fs::create_dir_all(&outer).unwrap();
        std::os::unix::fs::symlink(&theirs, outer.join("between")).unwrap();
        mode(&theirs.join("inner"), 0o000);
        let inner = outer.join("between/inner");
        let given = [outer.clone(), inner.clone()];
        open(&ways(&given, &given), true);
        let by_grant = bits(&theirs.join("inner"));
        let emptied = to_empty(&inner);
        let by_sweep = bits(&theirs.join("inner"));
        mode(&theirs.join("inner"), 0o755);
        assert_eq!((by_grant, by_sweep), (0o000, 0o000));
        assert!(emptied.is_err());
    }
}
