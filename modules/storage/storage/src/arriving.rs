//! The files a pull brings, downloaded where nothing but Link can write,
//! then each put in its place. Whoever may write in the folder they're for
//! (its owner, or an agent given a folder of yours) may do so as they
//! arrive: a folder swapped for a link after Link looked would lead the
//! engine, which opens each file by its path, outside. So the engine
//! writes here instead, and each file is moved through a handle on each
//! folder on its way, never a link.
//!
//! They come a part at a time, each put in place before the next, so what
//! a pull that's cut off brought is there for the next, and no more than a
//! part is ever on the disk twice.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::io::{self, ErrorKind};
use std::iter::Peekable;
use std::path::{Path, PathBuf};

use link_files::layout::temporary_name;
use link_files::moving::move_file;
use link_files::nofollow::{Dir, Kind, step_down};
use link_format::WithinExt;

use crate::constants::COPIED_MAX;
use crate::files;
use crate::gathered::{Swept, shown};
use crate::keeping::Keeping;

/// The folder files arrive in, removed as [`Swept`] is.
pub struct Arriving {
    folder: Swept,
    into: PathBuf,
    /// The most bytes of one part: a file larger is a part of its own.
    most: u64,
    /// How many bytes are free where the path is.
    free: fn(&Path) -> anyhow::Result<u64>,
}

/// The next files to download, and those there's no room for, with why.
#[derive(Debug, Default)]
pub struct Part {
    pub files: Vec<String>,
    pub too_large: Vec<(String, String)>,
}

impl Arriving {
    /// Files of `root` to arrive in `at`, a folder it makes.
    pub fn new(at: PathBuf, root: &Path) -> anyhow::Result<Self> {
        Self::with(at, root, COPIED_MAX)
    }

    pub(crate) fn with(at: PathBuf, root: &Path, most: u64) -> anyhow::Result<Self> {
        std::fs::create_dir_all(root).within(format!("making {}", root.display()))?;
        Ok(Self {
            folder: Swept::new(at)?,
            into: root.to_path_buf(),
            most,
            free: link_files::fs::free_bytes,
        })
    }

    /// The folder to download to: each file of the part at its own path.
    pub fn root(&self) -> PathBuf {
        self.folder.part_path()
    }

    /// The next of `files`, each with its size, to download to an empty
    /// folder in place of the part before: no more than fit on its disk.
    /// Two whose names this disk may take for one, as they differ only in
    /// case, or one's is a folder of the other's then, are never in one
    /// part.
    pub fn part<'a>(
        &mut self,
        files: &mut Peekable<impl Iterator<Item = (&'a str, u64)>>,
    ) -> anyhow::Result<Part> {
        self.folder.part()?;
        let free = (self.free)(&self.root())?;
        let most = self.most.min(free);
        let mut part = Part::default();
        let (mut names, mut folders) = (BTreeSet::new(), BTreeSet::new());
        let mut bytes = 0u64;
        while let Some((file, size)) = files.peek().copied() {
            if size > free {
                let why = format!(
                    "it arrives in {} first, whose disk has {} free, and takes {}: free {} more \
                     there, then pull again",
                    self.root().display(),
                    shown(free),
                    shown(size),
                    shown(size - free)
                );
                part.too_large.push((file.to_string(), why));
                files.next();
                continue;
            }
            bytes = bytes.saturating_add(size);
            let name = file.to_lowercase();
            let above: Vec<String> = name
                .match_indices('/')
                .map(|(at, _)| name[..at].to_string())
                .collect();
            let taken = names.contains(&name)
                || folders.contains(&name)
                || above.iter().any(|folder| names.contains(folder));
            if !part.files.is_empty() && bytes > most || taken {
                break;
            }
            names.insert(name);
            folders.extend(above);
            part.files.push(file.to_string());
            files.next();
        }
        Ok(part)
    }

    /// Puts `file` of the part in its place, over what's there only to
    /// `replace` it, and then as `keeping` says: false when it didn't
    /// arrive. What stays there is for the check after to say.
    pub fn place(&self, file: &str, replace: bool, keeping: &Keeping) -> anyhow::Result<bool> {
        let (within, name) = files::split(file);
        let from = match step_down(&self.root(), within, None) {
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(false),
            from => from?,
        };
        match from.kind(name) {
            Ok(Kind::File) => {}
            Err(err) if err.kind() != ErrorKind::NotFound => return Err(err.into()),
            _ => return Ok(false),
        }
        // As any program makes a folder: what's here isn't Link's alone.
        let into = step_down(&self.into, within, Some(0o777))?;
        let here = match into.kind(name) {
            Err(err) if err.kind() == ErrorKind::NotFound => None,
            here => Some(here?),
        };
        if here == Some(Kind::Folder) {
            anyhow::bail!("a folder is in its place: move that away, then pull again");
        }
        let written = |dir: &Dir| dir.open_entry(name)?.metadata()?.modified();
        if replace && keeping.newer && here == Some(Kind::File) && written(&into)? > written(&from)?
        {
            return Ok(true);
        }
        let moved = match here {
            Some(_) if replace && keeping.aside() => {
                self.move_with_old_kept(&from, name, &into, within, keeping)?
            }
            _ => move_file(&from, name, &into, name, replace),
        };
        match moved {
            Err(err) if err.kind() == ErrorKind::AlreadyExists => anyhow::bail!(
                "something else is in its place now, and stays: move it away, or pull with \
                 --replace"
            ),
            moved => Ok(moved.map(|()| true)?),
        }
    }

    /// Moves `name` to its place in `into`, `within` the folder pulled to,
    /// once what's there is where `keeping` has it kept: only when the new
    /// one is beside it, whole, as an older one kept there goes for good.
    /// What was there goes back when the new one can't take its place.
    fn move_with_old_kept(
        &self,
        from: &Dir,
        name: &OsStr,
        into: &Dir,
        within: &Path,
        keeping: &Keeping,
    ) -> anyhow::Result<io::Result<()>> {
        let text = name.to_str().within("its name isn't text")?;
        let old = keeping.named(text);
        let old = OsStr::new(&old);
        let keep = match &keeping.folder {
            Some(folder) => step_down(folder, within, Some(0o777)),
            None => into.try_clone(),
        }
        .within("making the folder the one here is kept in")?;
        let beside = OsString::from(temporary_name());
        if let Err(err) = move_file(from, name, into, &beside, false) {
            return Ok(Err(err));
        }
        // Where they can change places, a file is there throughout, and an
        // older one kept goes last.
        let swapped = into.exchange(&beside, name);
        if let Ok(true) = swapped {
            let Err(err) = move_file(into, &beside, &keep, old, true) else {
                return Ok(Ok(()));
            };
            let back = into.exchange(&beside, name).and_then(|back| match back {
                true => Ok(()),
                false => Err(ErrorKind::Unsupported.into()),
            });
            // Else it's the one that was here: it stays.
            back.within(format!(
                "{err}; and putting back the one that was here, which is {} now",
                self.into.join(within).join(&beside).display()
            ))?;
            self.discard(into, within, &beside);
            return Err(err).within("keeping the one here");
        }
        if let Err(err) = swapped {
            self.discard(into, within, &beside);
            return Ok(Err(err));
        }
        let placed = move_file(into, name, &keep, old, true)
            .within("keeping the one here")
            .and_then(|()| {
                let moved = into.rename_new_to(&beside, into, name);
                if let Err(err) = &moved {
                    let folder = keeping.folder.as_ref().unwrap_or(&self.into);
                    move_file(&keep, old, into, name, false).within(format!(
                        "{err}; and putting back the one that was here, which is {} now",
                        folder.join(within).join(old).display()
                    ))?;
                }
                Ok(moved)
            });
        if !matches!(placed, Ok(Ok(()))) {
            self.discard(into, within, &beside);
        }
        placed
    }

    /// Removes `beside`, a file that arrived `within` the folder and has no
    /// place. A failure is said, as the error that matters is another.
    fn discard(&self, into: &Dir, within: &Path, beside: &OsStr) {
        link_format::Reported::reported(
            into.remove_file(beside).within(format!(
                "removing {}",
                self.into.join(within).join(beside).display()
            )),
            "remove a file that arrived and has no place",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_test_kit::{TempDir, gate};

    /// Each file of a part goes to its own path, on this disk and another,
    /// never over a file here unless it's to replace it, and never through
    /// a link: the reason names the folder.
    #[test]
    fn files_are_put_in_place_and_never_through_a_link() {
        let here = TempDir::new("arriving");
        let elsewhere = TempDir::in_memory("arriving-elsewhere");
        for (runs, outside) in [(&here, "one"), (&elsewhere, "two")] {
            if runs.path() != here.path() && !gate::two_disks(here.path(), runs.path()) {
                continue;
            }
            let (root, outside) = (runs.join("root"), here.join(outside));
            std::fs::create_dir_all(&root).unwrap();
            std::fs::create_dir_all(&outside).unwrap();
            std::fs::write(root.join("kept"), "mine").unwrap();
            let at = here.join("runs/one.files");
            let mut arriving = Arriving::new(at.clone(), &root).unwrap();
            let files = ["a/b/c", "gone", "kept", "x/key"];
            let sized = files.into_iter().map(|file| (file, 1));
            assert_eq!(arriving.part(&mut sized.peekable()).unwrap().files, files);
            let write = |file: &str| {
                let at = arriving.root().join(file);
                std::fs::create_dir_all(at.parent().unwrap()).unwrap();
                std::fs::write(&at, "came").unwrap();
                std::fs::metadata(at).unwrap().modified().unwrap()
            };
            let keeping = Keeping::default();
            let written = write("a/b/c");
            write("kept");
            write("x/key");
            std::os::unix::fs::symlink(&outside, root.join("x")).unwrap();
            let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap();
            assert!(arriving.place("a/b/c", false, &keeping).unwrap());
            assert_eq!(read("a/b/c"), "came");
            let placed = std::fs::metadata(root.join("a/b/c")).unwrap();
            assert_eq!(placed.modified().unwrap(), written);
            assert!(!arriving.place("gone", true, &keeping).unwrap());
            let refused = arriving.place("kept", false, &keeping).unwrap_err();
            assert!(refused.to_string().contains("--replace"), "{refused}");
            assert_eq!(read("kept"), "mine");
            assert!(arriving.place("kept", true, &keeping).unwrap());
            assert_eq!(read("kept"), "came");
            let refused = arriving
                .place("x/key", true, &keeping)
                .unwrap_err()
                .to_string();
            assert!(refused.contains("x is a link"), "{refused}");
            assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
            // Nothing staged beside them is left.
            assert_eq!(std::fs::read_dir(&root).unwrap().count(), 3);
            drop(arriving);
            assert!(!at.exists());
        }
    }

    /// A file kept by an earlier pull stays until the new one is here: one
    /// that can't be read changes nothing.
    #[cfg(target_os = "linux")]
    #[test]
    fn one_that_cannot_come_costs_nothing_kept_before() {
        let here = TempDir::new("arriving-kept");
        let root = here.join("root");
        let arriving = Arriving::new(here.join("runs"), &root).unwrap();
        std::fs::write(root.join("mem"), "mine").unwrap();
        std::fs::write(root.join("mem.bak"), "kept before").unwrap();
        // A file on another disk whose first byte no one can read.
        let from = Dir::open(Path::new("/proc/self")).unwrap();
        let into = Dir::open(&root).unwrap();
        let keeping = Keeping {
            suffix: ".bak".into(),
            ..Keeping::default()
        };
        let moved =
            arriving.move_with_old_kept(&from, OsStr::new("mem"), &into, Path::new(""), &keeping);
        assert!(!matches!(moved, Ok(Ok(()))), "{moved:?}");
        let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap();
        assert_eq!(
            (read("mem"), read("mem.bak")),
            ("mine".into(), "kept before".into())
        );
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 2);
    }

    /// A file is there at every moment as another takes its place, and what
    /// can't be kept is put back.
    #[test]
    fn a_file_is_there_while_another_takes_its_place() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let here = TempDir::new("arriving-swapped");
        let (root, came) = (here.join("root"), here.join("came"));
        std::fs::create_dir_all(&came).unwrap();
        let arriving = Arriving::new(here.join("runs"), &root).unwrap();
        std::fs::write(root.join("x"), "0").unwrap();
        std::fs::write(root.join("y"), "0").unwrap();
        let (from, into) = (Dir::open(&came).unwrap(), Dir::open(&root).unwrap());
        let swaps = into.exchange(OsStr::new("x"), OsStr::new("y")).unwrap();
        let mut keeping = Keeping {
            suffix: ".bak".into(),
            ..Keeping::default()
        };
        let place = |keeping: &Keeping| {
            arriving.move_with_old_kept(&from, OsStr::new("x"), &into, Path::new(""), keeping)
        };
        let (done, looks, missing) = (
            AtomicBool::new(false),
            AtomicUsize::new(0),
            AtomicUsize::new(0),
        );
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !done.load(Ordering::Relaxed) {
                    let gone = usize::from(!root.join("x").exists());
                    missing.fetch_add(gone, Ordering::Relaxed);
                    looks.fetch_add(1, Ordering::Relaxed);
                }
            });
            for n in 1..=2000 {
                std::fs::write(came.join("x"), n.to_string()).unwrap();
                place(&keeping).unwrap().unwrap();
            }
            done.store(true, Ordering::Relaxed);
        });
        let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap();
        assert_eq!((read("x"), read("x.bak")), ("2000".into(), "1999".into()));
        assert!(looks.load(Ordering::Relaxed) > 0);
        if swaps {
            assert_eq!(missing.load(Ordering::Relaxed), 0);
        }
        // A folder is where it would be kept.
        keeping.suffix = ".old".into();
        std::fs::create_dir(root.join("x.old")).unwrap();
        std::fs::write(came.join("x"), "new").unwrap();
        assert!(!matches!(place(&keeping), Ok(Ok(()))));
        assert_eq!(read("x"), "2000");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 4);
    }

    #[test]
    fn a_part_holds_so_many_bytes_and_no_name_twice() {
        let here = TempDir::new("arriving-parts");
        let mut arriving = Arriving::with(here.join("runs"), &here, 10).unwrap();
        let files = [
            ("A", 1),
            ("a", 1),
            ("b", 8),
            ("c", 2),
            ("huge", 99),
            ("z", 1),
            ("Z/x", 1),
            ("z/y", 1),
            ("Z", 1),
        ];
        let mut files = files.into_iter().peekable();
        let mut parts = Vec::new();
        while files.peek().is_some() {
            parts.push(arriving.part(&mut files).unwrap().files.join(" "));
        }
        assert_eq!(parts, ["A", "a b", "c", "huge", "z", "Z/x z/y", "Z"]);
    }

    /// No part is larger than what's free, and a file that is itself is
    /// left out, saying where and how much is missing.
    #[test]
    fn a_part_fits_on_the_disk_it_arrives_on() {
        let here = TempDir::new("arriving-full");
        let mut arriving = Arriving::new(here.join("runs"), &here).unwrap();
        arriving.free = |_| Ok(20 << 20);
        let files = [("a", 15 << 20), ("large", 60 << 20), ("b", 15 << 20)];
        let mut files = files.into_iter().peekable();
        let first = arriving.part(&mut files).unwrap();
        assert_eq!(first.files, ["a"]);
        let [(name, why)] = first.too_large.as_slice() else {
            panic!("{first:?}");
        };
        assert_eq!(name, "large");
        assert!(
            why.contains("20 MiB free") && why.contains("free 40 MiB more"),
            "{why}"
        );
        assert_eq!(arriving.part(&mut files).unwrap().files, ["b"]);
    }
}
