//! The folders no sandbox writes ([`Unwritten`]). Run by root, every
//! sandboxed program is root too, so a link's owner can't say whether the
//! system made it or a program planted it: where the link is can. A grant
//! follows a link only out of one of these folders
//! ([`crate::resolve_grant`]), and no sandbox root runs is given one to
//! write ([`never_written`]), so the two can't disagree.

use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use link_files::layout::{LAYOUT, SystemOs, SystemRoot};
use link_sandbox_client::SYSTEM_FOLDERS;

use crate::constants::{EVERYONES_FOLDERS, HELD_IN_SHARED, SHARED_FOLDERS};
use crate::mounted::{Mounts, Place};
use crate::rules::{resolve, settings};

/// What no sandbox root runs writes. Of the folders named here, the
/// nearest one a folder is in says whether it's closed.
pub(crate) struct Unwritten {
    named: Vec<Named>,
    /// Which folder each named one is, and each above it.
    above: HashSet<Id>,
    mounts: Mounts,
}

/// A folder's device and number there: the same by every path to it.
type Id = (u64, u64);

struct Named {
    path: PathBuf,
    id: Option<Id>,
    /// Where it is on its disk, so a second path to a part of it is known.
    place: Option<Place>,
    /// Closed with all that's in it, not only itself.
    whole: bool,
}

/// Which folder `path` is; None where there's none, or it can't be read:
/// then its path alone says.
fn id(path: &Path) -> Option<Id> {
    std::fs::metadata(path) // the path is compared either way
        .ok()
        .map(|meta| (meta.dev(), meta.ino()))
}

impl Unwritten {
    /// Of `closed`, folders closed with all that's in them, and
    /// `parents`, closed themselves though a folder in one isn't, each
    /// where it really is, by `mounts`. Every folder above one is closed
    /// itself too.
    pub fn of(closed: Vec<PathBuf>, parents: Vec<PathBuf>, mounts: Mounts) -> Self {
        let named = |whole| {
            let mounts = &mounts;
            move |path: PathBuf| Named {
                id: id(&path),
                place: mounts.place(&path),
                path,
                whole,
            }
        };
        let named: Vec<Named> = closed
            .into_iter()
            .map(named(true))
            .chain(parents.into_iter().map(named(false)))
            .collect();
        let above = named
            .iter()
            .flat_map(|named| named.path.ancestors())
            .filter_map(id)
            .collect();
        Self {
            named,
            above,
            mounts,
        }
    }

    /// This machine's. Closed whole: Link's settings and installed
    /// programs, the system's folders, and what's installed in those it
    /// shares ([`HELD_IN_SHARED`]). Closed themselves: the home, this
    /// user's own where `HOME` names another, the folders of agents, teams
    /// and archives, Link's own state, the folder a packed box keeps its
    /// slots in, and the system's folders that others keep theirs in
    /// ([`SHARED_FOLDERS`]).
    pub fn here() -> anyhow::Result<Self> {
        Self::beside(link_files::layout::Root::Runtime.try_path()?)
    }

    /// [`Self::here`], where Link's runtime folder is `runtime`.
    fn beside(runtime: PathBuf) -> anyhow::Result<Self> {
        let hidden = link_files::try_installation_dir()?;
        let mut closed = settings();
        closed.push(resolve(&hidden.join(&LAYOUT.boundaries.exec)));
        closed.push(resolve(&SystemRoot::Exec.path()));
        let (systems, shared) = systems_folders();
        closed.extend(systems);
        // This user's own home, and Link's own there, where `HOME` names
        // another.
        let account = link_machine::machine::account_home();
        closed.extend(account.iter().flat_map(|home| {
            let (roots, bounds) = (&LAYOUT.roots, &LAYOUT.boundaries);
            let hidden = home.join(&roots.hidden);
            [
                hidden.join(&bounds.hidden_safe),
                hidden.join(&bounds.exec),
                home.join(&roots.home).join(&bounds.home_safe),
            ]
            .map(|folder| resolve(&folder))
        }));
        let parents = [
            link_files::try_home_dir()?,
            hidden,
            SystemRoot::State.path(),
        ]
        .into_iter()
        .chain(SystemRoot::State.aliases_for(SystemOs::here()))
        .chain(link_sandbox_contract::hidden_dirs())
        .chain(shared)
        .chain(account)
        .chain(link_sandbox_contract::box_workers::slots()?)
        // Link's runtime folder, where the system's holds it: a sandbox
        // writes what it's given in there.
        .chain(Some(runtime).filter(|runtime| {
            SYSTEM_FOLDERS
                .iter()
                .any(|system| runtime.starts_with(system))
        }))
        .map(|folder| resolve(&folder))
        .collect();
        Ok(Self::of(closed, parents, Mounts::here()?))
    }

    /// [`Self::holds`], here: false of every folder, so no link is
    /// followed, where this machine's can't be found.
    pub fn holds_here(folder: &Path) -> bool {
        match Self::here() {
            Ok(unwritten) => unwritten.holds(folder),
            Err(why) => {
                link_format::aside_failed("find the folders no sandbox writes", &why);
                false
            }
        }
    }

    /// Whether no sandbox writes `folder`, a real path: it's above a
    /// named folder, or is one, or the nearest it's in is closed whole.
    /// Compared as a folder, by its path and by where it is on its disk,
    /// so a second path to one or to a part of it, as a bind mount is,
    /// answers alike.
    pub fn holds(&self, folder: &Path) -> bool {
        self.holds_named(folder)
            || self
                .mounts
                .place(folder)
                .is_some_and(|place| self.holds_place(&place))
    }

    /// The first thing mounted inside `folder` that no sandbox writes, and
    /// that a sandbox given the folder would be given with it.
    fn mounted_in(&self, folder: &Path) -> Option<&Path> {
        self.mounts
            .inside(folder)
            .find(|(_, shows)| self.holds_place(shows))
            .map(|(at, _)| at)
    }

    /// [`Self::holds`] by where a folder is on its disk.
    fn holds_place(&self, folder: &Place) -> bool {
        let named = || {
            self.named
                .iter()
                .filter_map(|named| Some((named.place.as_ref()?, named.whole)))
                .filter(|(place, _)| place.device == folder.device)
        };
        named().any(|(place, _)| place.path.starts_with(&folder.path))
            || folder
                .path
                .ancestors()
                .find_map(|at| {
                    let mut nearest = named().filter(|(place, _)| place.path == at).peekable();
                    nearest.peek()?;
                    Some(nearest.any(|(_, whole)| whole))
                })
                .unwrap_or(false)
    }

    /// [`Self::holds`] by which folder it is, and by its path.
    fn holds_named(&self, folder: &Path) -> bool {
        let above = |named: &Named| named.path.starts_with(folder);
        if self.named.iter().any(above) || id(folder).is_some_and(|id| self.above.contains(&id)) {
            return true;
        }
        for at in folder.ancestors() {
            let here = id(at);
            let mut nearest = self
                .named
                .iter()
                .filter(|named| named.path == at || here.is_some() && named.id == here)
                .peekable();
            if nearest.peek().is_some() {
                return nearest.any(|named| named.whole);
            }
        }
        false
    }
}

/// The system's folders, by both their names ([`both_names`]): those closed
/// whole, and those others keep their own in, closed themselves.
fn systems_folders() -> (Vec<PathBuf>, Vec<PathBuf>) {
    let whole = SYSTEM_FOLDERS
        .iter()
        .filter(|system| !SHARED_FOLDERS.contains(system))
        .chain(HELD_IN_SHARED);
    (both_names(whole), both_names(SHARED_FOLDERS.iter()))
}

/// Each of `folders` as it's named and where it really is, where they
/// differ: a Mac's `/var`, `/tmp` and `/etc` are links into `/private`, and
/// a folder in one that isn't there has no number to know it by.
fn both_names<'a>(
    folders: impl Iterator<Item = &'a (impl AsRef<Path> + ?Sized + 'a)>,
) -> Vec<PathBuf> {
    folders
        .map(AsRef::as_ref)
        .flat_map(|named| {
            let real = resolve(named);
            let named = (real != named).then(|| named.to_path_buf());
            named.into_iter().chain([real])
        })
        .collect()
}

/// Whether `folder`, a real path, is the system's to anyone: one of its
/// folders, or in one, or holds one. A project beside them, such as
/// `/opt/app`, isn't, by the lists root's own rule reads
/// ([`never_written`]). A folder every user writes ([`EVERYONES_FOLDERS`])
/// is too, though none in it is.
pub fn systems(folder: &Path) -> anyhow::Result<bool> {
    let (closed, mut parents) = systems_folders();
    parents.extend(both_names(EVERYONES_FOLDERS.iter()));
    Ok(Unwritten::of(closed, parents, Mounts::here()?).holds(folder))
}

/// An error if root runs this and `write`, the folders a sandbox is to
/// write, resolved, names one no sandbox writes ([`Unwritten`]).
pub fn never_written(write: &[PathBuf]) -> anyhow::Result<()> {
    // SAFETY: geteuid has no preconditions.
    if unsafe { libc::geteuid() } != 0 || write.is_empty() {
        return Ok(());
    }
    let unwritten = Unwritten::here()?;
    for folder in write {
        anyhow::ensure!(
            !unwritten.holds(folder),
            "{} is the system's, or holds your home or Link's own folders, which no sandbox run \
             by root writes; name the project's own folder, such as /srv/app or /opt/app",
            folder.display()
        );
        if let Some(mounted) = unwritten.mounted_in(folder) {
            anyhow::bail!(
                "{} is mounted inside {}, and is the system's, or holds your home or Link's own \
                 folders, which no sandbox run by root writes; unmount it, or name a folder that \
                 doesn't hold it",
                mounted.display(),
                folder.display()
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder is closed with all in it, or itself and those above it:
    /// a folder in a home, or beside what's closed, is a sandbox's to
    /// write, and so is a link there.
    #[test]
    fn what_is_above_or_in_a_closed_folder_is_never_written() {
        let unwritten = Unwritten::of(
            ["/usr", "/home/me/.lnk/safe"].map(PathBuf::from).into(),
            ["/home/me", "/home/me/Link/Agents", "/usr/local"]
                .map(PathBuf::from)
                .into(),
            Mounts::default(),
        );
        for folder in [
            "/",
            "/usr",
            "/usr/share/app",
            "/usr/local",
            "/home",
            "/home/me",
            "/home/me/.lnk",
            "/home/me/.lnk/safe/agents",
            "/home/me/Link",
        ] {
            assert!(unwritten.holds(Path::new(folder)), "{folder}");
        }
        for folder in [
            "/home/me/project",
            "/home/me/Link/Agents/main",
            "/home/other",
            "/usr/local/app",
            "/srv",
            "/usrs",
        ] {
            assert!(!unwritten.holds(Path::new(folder)), "{folder}");
        }
    }

    /// This machine's own: where its programs are and what holds a home.
    #[test]
    fn this_machines_system_folders_are_among_them() {
        let unwritten = Unwritten::here().unwrap();
        let home = resolve(&link_files::home_dir());
        for folder in [Path::new("/"), &resolve(Path::new("/usr/bin")), &home] {
            assert!(unwritten.holds(folder), "{}", folder.display());
        }
        assert!(!unwritten.holds(&home.join("project")));
    }

    /// A server's own projects are a sandbox's to write wherever they're
    /// kept, though not the folder they share, nor what a package or the
    /// system keeps beside them.
    #[test]
    fn a_project_beside_the_systems_folders_is_written_though_not_what_holds_it() {
        let unwritten = Unwritten::here().unwrap();
        for folder in [
            "/opt/app",
            "/opt/app/web",
            "/usr/local/src/app",
            "/usr/local/app",
            "/usr/src/app",
            "/var/www",
            "/var/www/site",
            "/var/lib/app",
            "/srv/app",
            "/dev/shm/app",
        ] {
            assert!(!unwritten.holds(Path::new(folder)), "{folder}");
        }
        for folder in [
            "/opt",
            "/opt/bin",
            "/opt/homebrew/Cellar",
            "/usr",
            "/usr/local",
            "/usr/local/bin",
            "/usr/local/lib/python3",
            "/usr/local/src",
            "/usr/src",
            "/usr/share/app",
            "/var",
            "/var/spool/cron/crontabs",
            "/dev/shm",
            "/dev/disk",
            "/etc/app",
        ] {
            assert!(unwritten.holds(&resolve(Path::new(folder))), "{folder}");
        }
    }

    /// A folder is what it is under any name: a second path to a home or
    /// a closed folder (as a bind mount is) is held as the first is, and
    /// a project in it is still written.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_second_path_to_a_folder_is_that_folder() {
        let temp = link_test_kit::TempDir::new("unwritten-twice");
        let root = temp.canonicalize().unwrap();
        for folder in ["home/project", "system/bin"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        let unwritten = Unwritten::of(
            vec![root.join("system")],
            vec![root.join("home")],
            Mounts::default(),
        );
        // This process's own root, by another name.
        let twice = Path::new("/proc/self/root").join(root.strip_prefix("/").unwrap());
        for held in ["", "home", "system", "system/bin"] {
            assert!(unwritten.holds(&twice.join(held)), "{held:?}");
        }
        assert!(!unwritten.holds(&twice.join("home/project")));
    }

    /// A Mac's `/var` is a link to `/private/var`: what's held in it is held
    /// by either name, though it isn't there yet.
    #[test]
    fn a_folder_reached_through_a_link_is_held_by_both_names() {
        let temp = link_test_kit::TempDir::new("unwritten-names");
        let root = temp.canonicalize().unwrap();
        std::fs::create_dir_all(root.join("private/var")).unwrap();
        std::os::unix::fs::symlink("private/var", root.join("var")).unwrap();
        let unwritten = Unwritten::of(
            both_names([root.join("var/lib/docker")].iter()),
            both_names([root.join("var")].iter()),
            Mounts::default(),
        );
        for var in ["var", "private/var"].map(|var| root.join(var)) {
            assert!(unwritten.holds(&var), "{}", var.display());
            assert!(unwritten.holds(&var.join("lib/docker/app")), "{var:?}");
            assert!(!unwritten.holds(&var.join("www/site")), "{var:?}");
        }
    }

    /// The system's other folders, and what it keeps in those it shares
    /// that runs or is read outside every sandbox.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_systems_other_folders_are_never_written() {
        let unwritten = Unwritten::here().unwrap();
        let written: Vec<_> = [
            "/run",
            "/run/systemd/system",
            "/efi",
            "/libx32",
            "/var/lib/dkms",
            "/var/lib/cloud",
            "/var/lib/docker",
            "/var/lib/containerd",
            "/var/lib/containers",
            "/var/lib/polkit-1",
            "/var/lib/snapd",
            "/var/lib/flatpak",
            "/var/spool/incron",
            "/var/spool/fcron",
        ]
        .into_iter()
        .filter(|folder| !unwritten.holds(&resolve(Path::new(folder))))
        .collect();
        assert!(written.is_empty(), "given to a sandbox: {written:?}");
        // A disk you plugged in is yours to give, and Link's own runtime
        // folder holds what a sandbox is given.
        let runtime = link_files::layout::Root::Runtime.path().join("sandbox");
        for folder in [Path::new("/run/media/me/disk"), &runtime] {
            assert!(!unwritten.holds(folder), "{}", folder.display());
        }
    }

    /// A sandbox writes the folder of its sockets, in Link's runtime folder:
    /// a link root's may have made there is no one's to follow. Nothing else
    /// of `/run` is written.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_folder_in_links_runtime_folder_is_written_and_nothing_else_of_run() {
        let unwritten = Unwritten::beside("/run/user/0/lnk".into()).unwrap();
        for folder in ["/run/user/0/lnk/sandbox", "/run/user/0/lnk/sandbox/in"] {
            assert!(!unwritten.holds(Path::new(folder)), "{folder}");
        }
        for folder in [
            "/run",
            "/run/lnk/agent",
            "/run/user",
            "/run/user/0",
            "/run/user/0/bus",
            "/run/user/0/lnk",
            "/run/user/0/lnk-other",
            "/run/systemd/system",
        ] {
            assert!(unwritten.holds(Path::new(folder)), "{folder}");
        }
    }

    /// Anyone's project beside the system's folders is told from what the
    /// system or a package manager keeps there, and from the folders
    /// themselves.
    #[test]
    fn a_project_beside_the_systems_folders_isnt_the_systems() {
        let systems = |folder: &str| systems(Path::new(folder)).unwrap();
        for project in [
            "/opt/app",
            "/usr/local/src/app",
            "/var/www",
            "/srv/app",
            "/var/tmp/app",
        ] {
            assert!(!systems(project), "{project}");
        }
        for held in [
            "/",
            "/opt",
            "/opt/homebrew/lib",
            "/usr/local/bin",
            "/usr/share/app",
            "/etc/app",
            "/var",
            "/var/lib/docker/app",
            // Every user's: what one leaves there another reads.
            "/tmp",
            "/var/tmp",
            "/dev/shm",
        ] {
            assert!(systems(held), "{held}");
        }
    }
}
