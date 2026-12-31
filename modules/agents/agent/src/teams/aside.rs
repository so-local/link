//! A team's folder put aside, once no team here has its name.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use link_files::nofollow::{Copying, Dir, Kind, Links};
use link_format::{Foreign, Note, Path as Where, Value, WithinExt, sentence};

use super::constants;
use link_agent::settings;

/// What a person is told of a folder that was copied: what the copy
/// couldn't hold and `left_out`, by its path in the folder, and the
/// `earlier` folders put aside under the team's name, an earlier team's
/// or a copy cut short.
fn notes(left_out: &[PathBuf], earlier: &[PathBuf]) -> Vec<Note> {
    let mut notes = Vec::new();
    if !left_out.is_empty() {
        let named = |path: &PathBuf| Value::from(Foreign::new(&path.display().to_string()));
        notes.push(Note(sentence!(
            "The copy leaves out {}, each a socket, a pipe, or a device: {}.",
            Value::from(left_out.len()),
            Value::List(left_out.iter().map(named).collect())
        )));
    }
    if !earlier.is_empty() {
        let shown = |path: &PathBuf| Value::from(Where::new(path));
        notes.push(Note(sentence!(
            "Other folders are kept under the team's name, an earlier team's or a copy cut \
             short: {}.",
            Value::List(earlier.iter().map(shown).collect())
        )));
    }
    notes
}

/// Puts team `team`'s own folder aside, where it's there: no team of its
/// name made after shares what was in it. Its IDs, which an apply of the
/// team would take again, go. Where it had to be copied, what that left
/// out is said.
pub(crate) fn put_aside(team: &str) -> anyhow::Result<Option<PathBuf>> {
    let folder = settings::team_dir(team);
    match folder.symlink_metadata() {
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err).within(format!("reading {}", folder.display())),
    }
    let kept = crate::moved::aside_for(&format!("team-{team}"))?;
    let moved = move_folder(
        &folder,
        &kept,
        |from, to| std::fs::rename(from, to),
        &|_| false,
    )
    .within(format!("moving {} to {}", folder.display(), kept.display()))?;
    let identity = kept.join(constants::DEFINITION_IDENTITY);
    link_format::aside_unless_missing(&identity, std::fs::remove_file(&identity));
    if let Some(left_out) = moved {
        for note in notes(&left_out, &earlier(team, &kept)?) {
            link_format::aside(note);
        }
    }
    Ok(Some(kept))
}

/// The folders put aside under team `team`'s name, but `kept`.
fn earlier(team: &str, kept: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let beside = kept.parent().within("the folder has no parent")?;
    // Named `team-<team>-<date>`, and a longer team's name isn't this one's.
    let ours = |name: &str| {
        name.strip_prefix(&format!("team-{team}-"))
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
    };
    let mut earlier = Vec::new();
    for entry in std::fs::read_dir(beside).within(format!("reading {}", beside.display()))? {
        let entry = entry?;
        if ours(&entry.file_name().to_string_lossy()) && entry.path() != kept {
            earlier.push(entry.path());
        }
    }
    earlier.sort();
    Ok(earlier)
}

/// Moves folder `from` to `to`, where nothing is, on another disk or not
/// ([`move_folder`]), saying what a copy left out.
pub(crate) fn place(from: &Path, to: &Path) -> anyhow::Result<()> {
    let moved = move_folder(from, to, |from, to| std::fs::rename(from, to), &|_| false)?;
    for note in notes(&moved.unwrap_or_default(), &[]) {
        link_format::aside(note);
    }
    Ok(())
}

/// Moves folder `from` to `to`, where nothing is: renamed (none), or where
/// it can't be, on another disk or a disk of its own, copied whole and
/// then emptied (what the copy left out). It's emptied only once the copy
/// is on its disk and nothing in `from` changed meanwhile: a copy that
/// fails, or missed a change, leaves `from` as it was, and a file written
/// to after that stays there. A disk's own folder
/// stays, empty. `skip` is told each path before it's copied.
fn move_folder(
    from: &Path,
    to: &Path,
    rename: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
    skip: &dyn Fn(&Path) -> bool,
) -> anyhow::Result<Option<Vec<PathBuf>>> {
    use std::io::ErrorKind::{CrossesDevices, ResourceBusy};
    match rename(from, to) {
        Err(err) if matches!(err.kind(), CrossesDevices | ResourceBusy) => {}
        done => return Ok(done.map(|()| None)?),
    }
    link_files::create_private_dir(to)?;
    let held = Dir::open_unlinked(from)?;
    let (left_out, copied) = match copy_settled(&held, to, skip) {
        Ok(copied) => copied,
        Err(err) => {
            link_format::aside_unless_missing(to, std::fs::remove_dir_all(to));
            return Err(err);
        }
    };
    // The folder that names the copy is on its disk too, or a crash could
    // lose both.
    let beside = to.parent().within("the folder has no parent")?;
    Dir::open_unlinked(beside)?.sync_all()?;
    emptied(&held, Path::new(""), &copied)
        .within(format!("emptying it, copied to {}", to.display()))?;
    match std::fs::remove_dir(from) {
        Err(err) if err.kind() != ResourceBusy => Err(err.into()),
        _ => Ok(Some(left_out)),
    }
}

/// Removes from `folder`, `under` in what was `copied`, all that stands as
/// it did then. An error where something doesn't: it stays, with whatever
/// wasn't removed before it.
fn emptied(folder: &Dir, under: &Path, copied: &BTreeMap<PathBuf, Stands>) -> anyhow::Result<()> {
    for name in folder.names()? {
        let path = under.join(&name);
        let kind = folder.kind(&name)?;
        let stands = stands(folder, &name, &kind)?;
        anyhow::ensure!(
            copied.get(&path) == Some(&stands),
            "{} changed once it was copied, so it stays where it was",
            path.display()
        );
        match kind {
            Kind::Folder => {
                emptied(&folder.folder(&name)?, &path, copied)?;
                folder.remove_folder(&name)?;
            }
            Kind::File | Kind::Link | Kind::Other => folder.remove_file(&name)?,
        }
    }
    Ok(())
}

/// Copies what `from` holds into folder `to`, on its disk before this
/// returns: what it left out. An error where anything changed as it was
/// copied.
fn copy_settled(
    from: &Dir,
    to: &Path,
    skip: &dyn Fn(&Path) -> bool,
) -> anyhow::Result<(Vec<PathBuf>, BTreeMap<PathBuf, Stands>)> {
    let mut before = BTreeMap::new();
    listed(from, Path::new(""), &mut before)?;
    // In a folder that's the user's alone, so each file keeps its mode.
    let copying = Copying {
        skip,
        private: false,
        ..Copying::private(Links::Keep)
    };
    let made = Dir::open_unlinked(to)?;
    let copied = from.copy_into(&made, &copying)?;
    synced(&made)?;
    let mut after = BTreeMap::new();
    listed(from, Path::new(""), &mut after)?;
    anyhow::ensure!(
        before == after,
        "something in it changed as it was copied: run this again"
    );
    Ok((copied.left_out, before))
}

/// A file as it stands: its size, and when it last changed.
type Stands = Option<(u64, std::time::SystemTime)>;

/// What `name` in `folder`, a `kind`, stands as.
fn stands(folder: &Dir, name: &std::ffi::OsStr, kind: &Kind) -> anyhow::Result<Stands> {
    Ok(match kind {
        Kind::File => {
            let meta = folder.open_entry(name)?.metadata()?;
            Some((meta.len(), meta.modified()?))
        }
        Kind::Folder | Kind::Link | Kind::Other => None,
    })
}

/// Everything in `folder`, each file as it stands.
fn listed(folder: &Dir, under: &Path, all: &mut BTreeMap<PathBuf, Stands>) -> anyhow::Result<()> {
    for name in folder.names()? {
        let path = under.join(&name);
        let kind = folder.kind(&name)?;
        if let Kind::Folder = kind {
            listed(&folder.folder(&name)?, &path, all)?;
        }
        let stands = stands(folder, &name, &kind)?;
        all.insert(path, stands);
    }
    Ok(())
}

/// Writes everything in `folder` through to its disk.
fn synced(folder: &Dir) -> anyhow::Result<()> {
    for name in folder.names()? {
        match folder.kind(&name)? {
            Kind::Folder => synced(&folder.folder(&name)?)?,
            Kind::File => folder.open_entry(&name)?.sync_all()?,
            Kind::Link | Kind::Other => {}
        }
    }
    Ok(folder.sync_all()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_test_kit::TempDir;

    /// A folder that can't be renamed to where it's kept, on another disk
    /// or a disk of its own, is copied there whole and leaves nothing
    /// behind, a link in it kept as one and never followed.
    #[test]
    fn a_folder_that_cannot_be_renamed_is_copied_and_emptied() {
        for refused in [libc::EXDEV, libc::EBUSY] {
            let dir = TempDir::new("team-aside");
            let (from, to, outside) = (dir.join("from"), dir.join("to"), dir.join("outside"));
            std::fs::create_dir_all(from.join("shared/drafts")).unwrap();
            std::fs::create_dir_all(&outside).unwrap();
            std::fs::write(outside.join("mine"), "mine").unwrap();
            std::fs::write(from.join("shared/drafts/plan.md"), "ours").unwrap();
            std::os::unix::fs::symlink(&outside, from.join("shared/link")).unwrap();
            let _held = std::os::unix::net::UnixListener::bind(from.join("s")).unwrap();
            let left_out = move_folder(
                &from,
                &to,
                |_, _| Err(std::io::Error::from_raw_os_error(refused)),
                &|_| false,
            )
            .unwrap();
            assert!(!from.exists());
            // What can't be copied is named, never dropped unsaid.
            assert_eq!(left_out, Some(vec![PathBuf::from("s")]));
            let said = notes(&left_out.unwrap(), &[]).remove(0).0.to_string();
            assert!(
                said.contains("leaves out 1,") && said.contains(": s."),
                "{said}"
            );
            let kept = std::fs::read_to_string(to.join("shared/drafts/plan.md")).unwrap();
            assert_eq!(kept, "ours");
            assert_eq!(std::fs::read_link(to.join("shared/link")).unwrap(), outside);
            assert!(outside.join("mine").exists());
        }
    }

    /// What came of a team is put in place on another disk too.
    #[test]
    fn a_folder_is_placed_on_another_disk() {
        let (here, there) = (TempDir::in_memory("place"), TempDir::new("place"));
        if !link_test_kit::gate::two_disks(here.path(), there.path()) {
            return;
        }
        let (from, to) = (here.join("shared"), there.join("shared"));
        std::fs::create_dir_all(from.join("drafts")).unwrap();
        std::fs::write(from.join("drafts/plan.md"), "ours").unwrap();
        place(&from, &to).unwrap();
        assert!(!from.exists());
        let kept = std::fs::read_to_string(to.join("drafts/plan.md")).unwrap();
        assert_eq!(kept, "ours");
    }

    /// Any other refusal is said, with the folder as it was.
    #[test]
    fn a_folder_that_may_not_move_stays_as_it_was() {
        let dir = TempDir::new("team-aside-no");
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join("plan.md"), "ours").unwrap();
        let denied = || std::io::Error::from_raw_os_error(libc::EACCES);
        assert!(move_folder(&from, &to, |_, _| Err(denied()), &|_| false).is_err());
        assert!(from.join("plan.md").exists() && !to.exists());
    }

    /// A file that grows while the folder is copied is never lost: the
    /// copy is given up, and the folder stays as it was.
    #[test]
    fn a_file_that_grows_during_the_copy_is_never_lost() {
        let dir = TempDir::new("team-aside-grows");
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::create_dir_all(&from).unwrap();
        for name in ["a.md", "b.md"] {
            std::fs::write(from.join(name), "ours").unwrap();
        }
        let written = std::cell::RefCell::new(Vec::new());
        let grows = |path: &Path| {
            // The one copied before this one is written to again.
            if let Some(before) = written.borrow().last() {
                std::fs::write(from.join(before), "ours, and more").unwrap();
            }
            written.borrow_mut().push(path.to_path_buf());
            false
        };
        let moved = move_folder(
            &from,
            &to,
            |_, _| Err(std::io::Error::from_raw_os_error(libc::EXDEV)),
            &grows,
        );
        let first = written.borrow()[0].clone();
        assert!(moved.is_err(), "it's gone with what was written to it");
        assert_eq!(
            std::fs::read_to_string(from.join(first)).unwrap(),
            "ours, and more"
        );
        assert!(!to.exists());
    }

    /// A file written to, or made, once the copy is whole stays where it
    /// is, with what was written: only what was copied is removed.
    #[test]
    fn a_file_that_changes_as_the_folder_is_emptied_stays() {
        let dir = TempDir::new("team-aside-late");
        let from = dir.join("from");
        std::fs::create_dir_all(from.join("shared")).unwrap();
        for name in ["shared/a.md", "shared/b.md"] {
            std::fs::write(from.join(name), "ours").unwrap();
        }
        let held = Dir::open_unlinked(&from).unwrap();
        let mut copied = BTreeMap::new();
        listed(&held, Path::new(""), &mut copied).unwrap();
        std::fs::write(from.join("shared/b.md"), "ours, and more").unwrap();
        std::fs::write(from.join("shared/c.md"), "new").unwrap();
        let emptied = emptied(&held, Path::new(""), &copied);
        assert!(emptied.is_err(), "what was written is gone");
        let read = |name: &str| std::fs::read_to_string(from.join(name)).unwrap();
        assert_eq!(read("shared/b.md"), "ours, and more");
        assert_eq!(read("shared/c.md"), "new");
        assert!(!from.join("shared/a.md").exists());
    }
}
