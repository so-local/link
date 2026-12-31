//! What an upgrade puts back when a step after the person's yes fails:
//! each file the plan changes and each program the release replaces,
//! kept as it was before anything changed, so a failed upgrade leaves
//! the older release and every file as they were. What can't be put back
//! keeps its copy, by a path the person is told.
//!
//! An agent may write the folders of its state, so each file there is
//! read, and put back, through a handle on its folder that followed no
//! link on the way.

use std::ffi::OsStr;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Instant;

use link_files::nofollow::{Dir, Kind};
use link_files::upgrade::{Change, STATE_BYTES};

use super::*;

/// No limit on a copy's length: each was made here.
const WHOLE: u64 = i64::MAX as u64;

/// Where in the upgrades' folder each upgrade keeps its copies, in a
/// folder of its own: in the safe, as some are of files only it holds.
const KEPT: &str = "kept";

/// Where a copy is made, beside them all: it moves to its file's path once
/// it's whole.
const COPYING: &str = ".copying";

/// What the upgrade stopped, a line each, beside its copies: one killed
/// says it to nobody, so the next does.
const STOPPED: &str = ".stopped";

/// What the name of a change another program saved while the upgrade ran
/// ends with, beside the copy of its file.
const SINCE: &str = ".since";

/// The folder an upgrade can't keep its copies in, so it changes nothing.
#[derive(Debug)]
pub(super) struct Unwritable {
    pub(super) folder: PathBuf,
    /// How its person lets themselves write there, where its mode or owner
    /// is what refused; anything else says itself.
    pub(super) fix: Option<Fix>,
}

/// What puts a denied folder right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Fix {
    /// Theirs: its mode.
    Mode,
    /// Another's, as an earlier `sudo` leaves root's: its owner.
    Owner,
}

impl Fix {
    fn of(owner: u32, me: u32) -> Fix {
        match owner == me {
            true => Fix::Mode,
            false => Fix::Owner,
        }
    }
}

impl std::fmt::Display for Unwritable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Link can't write in {}, where it keeps a copy of each file before changing it",
            self.folder.display()
        )
    }
}

/// Paths kept as they were, their copies in a folder of the safe. It stays
/// until it's no longer needed ([`Before::forget`]), so an upgrade killed
/// partway leaves them.
pub(super) struct Before {
    folder: PathBuf,
    kept: Vec<Kept>,
}

struct Kept {
    path: PathBuf,
    holds: Holds,
    was: Was,
    /// What the upgrade left there ([`Before::converted`]).
    left: Option<Now>,
}

/// What a file of state is at one moment: its text's SHA-256, or that
/// there's none.
#[derive(PartialEq)]
enum Now {
    Nothing,
    Text(String),
}

/// What a kept path is, which says how its folder is reached.
#[derive(Clone, Copy, PartialEq)]
enum Holds {
    /// A file of Link's, in a folder an agent may write.
    State,
    /// A program, in a folder only its installer writes.
    Program,
}

#[derive(Clone)]
enum Was {
    Nothing,
    /// A file, copied to its own path under the folder of copies.
    File,
    /// A link, to this.
    Link(PathBuf),
}

impl Before {
    /// Nothing kept yet, for an upgrade about to stop what runs.
    pub(super) fn begin() -> anyhow::Result<Before> {
        Before::new(&copies()?)
    }

    /// Nothing kept yet, a new folder in `at` made for the copies. An
    /// [`Unwritable`] where one can't be.
    pub(super) fn new(at: &Path) -> anyhow::Result<Before> {
        Before::made(at).map_err(|err| {
            // The nearest folder there is, which is what refused it.
            let there = at.ancestors().find(|folder| folder.is_dir());
            let folder = there.unwrap_or(at).to_path_buf();
            let denied = err.chain().any(|cause| {
                cause
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|io| io.kind() == std::io::ErrorKind::PermissionDenied)
            });
            let me = link_machine::machine::user_id();
            let owner = std::fs::metadata(&folder).map(|meta| meta.uid());
            let fix = match owner {
                Ok(owner) if denied => Some(Fix::of(owner, me)),
                _ => None,
            };
            err.context(Unwritable { folder, fix })
        })
    }

    fn made(at: &Path) -> anyhow::Result<Before> {
        link_files::create_private_dir(at).within(format!("making {}", at.display()))?;
        let folder = (1..u32::MAX)
            .map(|number| at.join(number.to_string()))
            .find_map(|folder| match changing::private_dir(&folder) {
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => None,
                made => Some(made.map(|()| folder)),
            })
            .context("no number is left to name a folder")?
            .within(format!("making a folder in {}", at.display()))?;
        Ok(Before {
            folder,
            kept: Vec::new(),
        })
    }

    /// Keeps the list of what the upgrade `stops`, a line each, before the
    /// first does.
    pub(super) fn stopping(&self, stops: &[String]) -> anyhow::Result<()> {
        if stops.is_empty() {
            return Ok(());
        }
        let lines: String = stops
            .iter()
            .map(|said| format!("{}\n", link_format::clean(said).replace('\n', " ")))
            .collect();
        let list = self.folder.join(STOPPED);
        link_files::write_private(&list, lines.as_bytes())
            .within(format!("writing {}", list.display()))?;
        Ok(())
    }

    /// Removes the copies: nothing needs them anymore.
    pub(super) fn forget(self) {
        link_format::aside_unless_missing(&self.folder, std::fs::remove_dir_all(&self.folder));
    }

    /// Keeps the file of state at `path`, whose text no upgrade reads past
    /// [`STATE_BYTES`]. False when no upgrade writes what's there: not a
    /// file, or one that can't be read.
    pub(super) fn state(&mut self, path: &Path) -> anyhow::Result<bool> {
        if self.has(path) {
            return Ok(true);
        }
        let was = match link_files::fs::control_folder(path) {
            Err(_) => return Ok(false), // a folder no upgrade writes through, which its release names
            Ok(None) => Was::Nothing,
            Ok(Some(folder)) => {
                let name = name(path)?;
                match file(&folder, name) {
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => Was::Nothing,
                    Err(_) => return Ok(false), // no file, or none this user reads, which its release names
                    Ok(file) if file.metadata()?.len() > STATE_BYTES => return Ok(false),
                    Ok(file) => self.copy(path, file)?,
                }
            }
        };
        self.push(path, Holds::State, was);
        Ok(true)
    }

    /// Keeps the program at `path`, or the link there.
    pub(super) fn program(&mut self, path: &Path) -> anyhow::Result<()> {
        if self.has(path) {
            return Ok(());
        }
        let keeping = || format!("keeping {}", path.display());
        let (name, folder) = (name(path)?, Dir::open(parent(path)?).within(keeping())?);
        let was = match folder.kind(name) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Was::Nothing,
            Err(err) => return Err(err).within(keeping()),
            Ok(Kind::Link) => Was::Link(folder.read_link(name).within(keeping())?),
            Ok(_) => {
                let file = file(&folder, name).within(keeping())?;
                self.copy(path, file)?
            }
        };
        self.push(path, Holds::Program, was);
        Ok(())
    }

    fn has(&self, path: &Path) -> bool {
        self.kept.iter().any(|kept| kept.path == path)
    }

    fn push(&mut self, path: &Path, holds: Holds, was: Was) {
        self.kept.push(Kept {
            path: path.to_path_buf(),
            holds,
            was,
            left: None,
        });
    }

    /// Notes what the upgrade's changes left in each file of state, once
    /// they're made: anything else there later is what another program
    /// saved. One that can't be read is put back as any other.
    pub(super) fn converted(&mut self) {
        for kept in &mut self.kept {
            if kept.holds == Holds::State {
                match now(&kept.path) {
                    Ok(now) => kept.left = Some(now),
                    Err(err) => {
                        let what = format!("read {} once it was changed", kept.path.display());
                        link_format::aside_failed(&what, &err);
                    }
                }
            }
        }
    }

    /// `file`, what's at `path`, copied with its permissions.
    fn copy(&self, path: &Path, file: std::fs::File) -> anyhow::Result<Was> {
        self.copy_to(&self.copied(path), path, file)?;
        Ok(Was::File)
    }

    /// `file`, what's at `path`, copied with its permissions to `copy`.
    fn copy_to(&self, copy: &Path, path: &Path, file: std::fs::File) -> anyhow::Result<()> {
        let keeping = || format!("keeping {}", path.display());
        let mut folders = std::fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(folders.recursive(true), 0o700)
            .create(parent(copy)?)
            .within(keeping())?;
        let making = self.folder.join(COPYING);
        let mut kept = std::fs::File::create(&making).within(keeping())?;
        // As long as it was opened, whatever is still added to it.
        let was = file.metadata().within(keeping())?;
        let mut whole = std::io::Read::take(file, was.len());
        std::io::copy(&mut whole, &mut kept).within(keeping())?;
        kept.set_permissions(was.permissions())
            .and_then(|()| kept.sync_all())
            .and_then(|()| std::fs::rename(&making, copy))
            .within(keeping())
    }

    /// Where the copy of `path` is: at its own path under the folder of
    /// copies, which says what it's a copy of.
    fn copied(&self, path: &Path) -> PathBuf {
        self.folder.join(path.strip_prefix("/").unwrap_or(path))
    }

    /// Puts each path back as it was, in the order they were kept
    /// ([`order`]), waiting for the files' other writers until `until`.
    /// Each is tried. The copies of those that couldn't be stay, and each
    /// is said: its path, its copy's where it has one, and why. What
    /// another program saved in one meanwhile is kept, and named in `out`.
    pub(super) fn restore(self, out: &mut Out, until: Instant) -> Vec<String> {
        let mut left = Vec::new();
        let mut copies = false;
        for kept in &self.kept {
            match self.back(kept, until) {
                Ok(None) => {}
                Ok(Some(since)) => {
                    copies = true;
                    out.block(
                        Report::warning(sentence!(
                            "{} is as it was before the upgrade.",
                            Shown::new(&kept.path)
                        ))
                        .why(prose!(
                            "Another program saved a change in it while the upgrade ran. What it saved is in {}.",
                            Shown::new(&since)
                        )),
                    );
                }
                Err(err) => {
                    copies |= matches!(kept.was, Was::File);
                    left.push((kept.path.clone(), kept.was.clone(), err));
                }
            }
        }
        let left = left
            .into_iter()
            .map(|(path, was, err)| {
                let (at, copy) = (path.display(), self.copied(&path));
                match was {
                    Was::Nothing => format!("{at}, which wasn't there before: {err:#}"),
                    Was::Link(to) => format!("{at}, a link to {}: {err:#}", to.display()),
                    Was::File => format!("{at}, kept in {}: {err:#}", copy.display()),
                }
            })
            .collect();
        if !copies {
            self.forget();
        }
        left
    }

    /// What another program saved in `kept`'s file since the upgrade's
    /// changes, copied beside the file's own copy.
    fn since(&self, kept: &Kept) -> anyhow::Result<Option<PathBuf>> {
        let Some(left) = &kept.left else {
            return Ok(None);
        };
        let Some(file) = open(&kept.path)? else {
            return Ok(None);
        };
        if Now::Text(link_digest::sha256_of(&file)?) == *left {
            return Ok(None);
        }
        let mut copy = self.copied(&kept.path).into_os_string();
        copy.push(SINCE);
        let copy = PathBuf::from(copy);
        let file = open(&kept.path)?.context("it went as it was read")?;
        self.copy_to(&copy, &kept.path, file)?;
        Ok(Some(copy))
    }

    /// Puts one path back. One no step changed is left as it is. A file of
    /// state goes back under its writers' lock; where what another program
    /// saved in it meanwhile is kept, when it saved anything.
    fn back(&self, kept: &Kept, until: Instant) -> anyhow::Result<Option<PathBuf>> {
        let name = name(&kept.path)?;
        let folder = match kept.holds {
            Holds::State => link_files::fs::control_folder(&kept.path)?,
            Holds::Program => Some(Dir::open(parent(&kept.path)?)?),
        };
        let Some(folder) = folder else {
            return match kept.was {
                Was::Nothing => Ok(None),
                _ => bail!("its folder is gone"),
            };
        };
        if matches!(kept.was, Was::File) {
            let copies = Dir::open(parent(&self.copied(&kept.path))?)?;
            if same(&copies, &folder, name) {
                copies.remove_file(name)?;
                return Ok(None);
            }
        }
        let (_held, since) = match kept.holds {
            Holds::State => {
                let held = link_files::saved::lock_until(&kept.path, until)?
                    .context("another program is still writing it")?;
                (Some(held), self.since(kept)?)
            }
            Holds::Program => (None, None),
        };
        match &kept.was {
            Was::Nothing => match folder.remove_file(name) {
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                removed => removed?,
            },
            Was::Link(to) => {
                if folder.read_link(name).is_ok_and(|now| now == *to) {
                    return Ok(since);
                }
                match folder.remove_file(name) {
                    Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                        return Err(err.into());
                    }
                    _ => {} // gone, as it must be for the link
                }
                std::os::unix::fs::symlink(to, &kept.path)?;
            }
            Was::File => {
                let copies = Dir::open(parent(&self.copied(&kept.path))?)?;
                match copies.rename_to(name, &folder, name) {
                    // The programs may be on another disk than the safe.
                    Err(err) if err.kind() == std::io::ErrorKind::CrossesDevices => {
                        let mode = copies.stat(name)?.mode & 0o7777;
                        folder.write_whole(name, &copies.read(name, WHOLE)?, mode)?;
                        copies.remove_file(name)?;
                    }
                    moved => moved?,
                }
                folder.sync_all()?;
            }
        }
        Ok(since)
    }
}

/// The file of state at `path`, to read through a handle on its folder that
/// followed no link: none where there's none.
fn open(path: &Path) -> anyhow::Result<Option<std::fs::File>> {
    let Some(folder) = link_files::fs::control_folder(path)? else {
        return Ok(None);
    };
    match file(&folder, name(path)?) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        opened => Ok(Some(opened?)),
    }
}

/// What's in the file of state at `path` now.
fn now(path: &Path) -> anyhow::Result<Now> {
    Ok(match open(path)? {
        None => Now::Nothing,
        Some(file) => Now::Text(link_digest::sha256_of(file)?),
    })
}

/// The file `name` in `folder`, to read: a link, a pipe or a folder there
/// is refused at once.
fn file(folder: &Dir, name: &OsStr) -> std::io::Result<std::fs::File> {
    let file = folder.open_entry(name)?;
    match file.metadata()?.is_file() {
        true => Ok(file),
        false => Err(std::io::Error::other("it isn't a file")),
    }
}

fn name(path: &Path) -> anyhow::Result<&OsStr> {
    path.file_name()
        .with_context(|| format!("{} names no file", path.display()))
}

fn parent(path: &Path) -> anyhow::Result<&Path> {
    path.parent()
        .with_context(|| format!("{} is in no folder", path.display()))
}

/// Whether `name` in `folder` holds what its copy in `copies` does, its
/// permissions too.
fn same(copies: &Dir, folder: &Dir, name: &OsStr) -> bool {
    let whole = |dir: &Dir| -> std::io::Result<(u32, u64)> {
        let stat = dir.stat(name)?;
        Ok((stat.mode, stat.size))
    };
    matches!((whole(copies), whole(folder)), (Ok(a), Ok(b)) if a == b)
        && matches!(
            (copies.read(name, WHOLE), folder.read(name, WHOLE)),
            (Ok(a), Ok(b)) if a == b
        )
}

/// The files `plan` writes, in the order they're kept and put back: each
/// file records move into after every file they move from. A record is
/// then always in one of its two files, wherever putting them back stops.
pub(super) fn order(plan: &[Change]) -> Vec<&Path> {
    let mut left: Vec<&Path> = Vec::new();
    for path in plan.iter().flat_map(written) {
        if !left.contains(&path) {
            left.push(path);
        }
    }
    let waits = |path: &Path, left: &[&Path]| {
        plan.iter().any(|change| {
            matches!(change, Change::Transfer { source, into, .. }
                if into == path && source != path && left.contains(&source.as_path()))
        })
    };
    let mut ordered = Vec::new();
    while !left.is_empty() {
        // Two that give to each other have no better order than the plan's.
        let next = left.iter().position(|path| !waits(path, &left));
        ordered.push(left.remove(next.unwrap_or(0)));
    }
    ordered
}

/// Whether the upgrade whose folder is `folder` was killed before it
/// kept a copy: it holds at most the list of what that one stopped.
pub(super) fn holds_no_copy(folder: &Path) -> anyhow::Result<bool> {
    let listing = || format!("listing {}", folder.display());
    for entry in std::fs::read_dir(folder).within(listing())? {
        if entry.within(listing())?.file_name() != STOPPED {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Every file `change` writes.
pub(super) fn written(change: &Change) -> Vec<&Path> {
    match change {
        Change::Convert { file, .. } => vec![file],
        Change::Transfer { source, into, .. } => vec![source, into],
        Change::Kept { .. } | Change::Unread { .. } | Change::Offer { .. } => Vec::new(),
    }
}

/// Where every upgrade's copies are, whichever release wrote the map.
fn copies() -> anyhow::Result<PathBuf> {
    let journal = link_files::upgrade::journal(&link_files::upgrade::roots()?)?;
    Ok(parent(&journal)?.join(KEPT))
}

/// What the upgrade whose copies are in `folder` stopped, as each module
/// said it: nothing where an earlier release kept no such list.
pub(super) fn stopped(folder: &Path) -> anyhow::Result<Vec<String>> {
    let list = folder.join(STOPPED);
    match std::fs::read_to_string(&list) {
        Ok(said) => Ok(said.lines().map(str::to_string).collect()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(err).within(format!("reading {}", list.display())),
    }
}

/// Each folder of copies an upgrade that failed or was killed left.
pub(super) fn earlier() -> anyhow::Result<Vec<PathBuf>> {
    let at = copies()?;
    let entries = match std::fs::read_dir(&at) {
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries.within(format!("listing {}", at.display()))?,
    };
    let mut found = entries
        .map(|entry| Ok(entry?.path()))
        .collect::<std::io::Result<Vec<PathBuf>>>()?;
    found.sort();
    Ok(found)
}

/// Keeps what an upgrade may write as it is ([`Before`]): every
/// file `plan` changes, those this lnk writes itself, and every program
/// the release replaces or removes. With it, `plan` without each change
/// of a file no upgrade can write: its release names that file, unmade.
pub(super) fn keep(
    before: &mut Before,
    fetched: &Fetched,
    plan: &[Change],
    exe: &Path,
    dir: &Path,
) -> anyhow::Result<Vec<Change>> {
    // The journal first, to go back first: a transfer it has under way is
    // finished by taking its records from their source, which goes back
    // with them there.
    let journal = link_files::upgrade::journal(&link_files::upgrade::roots()?)?;
    before.state(&journal)?;
    let mut unkept = Vec::new();
    for file in order(plan) {
        if !before.state(file)? {
            unkept.push(file);
        }
    }
    let kept = |change: &&Change| {
        let files = written(change);
        !files.iter().any(|file| unkept.contains(file))
    };
    let agreed = plan.iter().filter(kept).cloned().collect();
    let own = || -> anyhow::Result<Vec<PathBuf>> {
        let mut files = link_settings::folders::Settings::files()?;
        files.push(link_core::update::file()?);
        Ok(files)
    };
    match own() {
        Ok(files) => {
            for file in &files {
                before.state(file)?;
            }
        }
        // A map a newer release wrote: this lnk writes none of them.
        Err(err) if link_files::schema::is_newer(&err) => {}
        Err(err) => return Err(err),
    }
    let program = |module: &String| dir.join(&fetched.incoming[module].component.program);
    let renamed = fetched.renamed.iter().map(|(program, _)| program);
    let removed = fetched.removed.iter().map(|(program, _)| program);
    for path in std::iter::once(exe.to_path_buf())
        .chain(fetched.selected.iter().map(program))
        .chain(renamed.chain(removed).map(|program| dir.join(program)))
    {
        before.program(&path)?;
    }
    Ok(agreed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file records move into goes back after the files they came from,
    /// whatever order the plan has them in.
    #[test]
    fn what_a_record_left_goes_back_before_what_it_went_to() {
        let moves = |source: &str, into: &str| Change::Transfer {
            source: source.into(),
            from: "one".into(),
            into: into.into(),
            kind: "other".into(),
            paths: vec!["record".into()],
        };
        let ordered = |plan: &[Change]| -> Vec<String> {
            order(plan)
                .iter()
                .map(|path| path.display().to_string())
                .collect()
        };
        assert_eq!(
            ordered(&[moves("/b", "/c"), moves("/a", "/b")]),
            ["/a", "/b", "/c"]
        );
        assert_eq!(ordered(&[moves("/a", "/b"), moves("/b", "/a")]).len(), 2);
    }

    /// A copy is at its file's path only once it's whole, so what an upgrade
    /// killed partway left there is never less than the file.
    #[test]
    fn a_copy_cut_short_is_never_at_its_files_path() {
        let dir = link_test_kit::TempDir::new("upgrade-cut-short");
        let path = dir.join("state.json");
        std::fs::write(&path, "whole").unwrap();
        let before = Before::new(&dir.join("copies")).unwrap();
        // One that can't be read, as a disk that fails partway.
        let unread = std::fs::File::options().write(true).open(&path).unwrap();
        assert!(before.copy(&path, unread).is_err());
        assert!(!before.copied(&path).exists());
        before
            .copy(&path, std::fs::File::open(&path).unwrap())
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(before.copied(&path)).unwrap(),
            "whole"
        );
    }

    /// A state file whose folder became a link is not put back through it,
    /// and keeps its copy, while the rest go back; a link where a file of
    /// state should be isn't read.
    #[test]
    fn nothing_is_kept_or_put_back_through_a_link() {
        use std::os::unix::fs::symlink;
        let dir = link_test_kit::TempDir::new("upgrade-before");
        let write = |path: &Path, text: &str| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        let read = |path: &Path| std::fs::read_to_string(path).unwrap();
        let secret = dir.join("elsewhere/state.json");
        write(&secret, "a secret");
        let (file, new) = (dir.join("agent/state.json"), dir.join("agent/new.json"));
        write(&file, "old");
        let linked = dir.join("agent/linked.json");
        symlink(&secret, &linked).unwrap();
        let (program, link) = (dir.join("bin/lnk"), dir.join("bin/lnk-tool"));
        write(&program, "old lnk");
        symlink("/opt/lnk-tool", &link).unwrap();

        let mut before = Before::new(&dir.join("copies")).unwrap();
        assert!(before.state(&file).unwrap());
        assert!(before.state(&new).unwrap());
        assert!(!before.state(&linked).unwrap(), "a link's file was kept");
        before.program(&program).unwrap();
        before.program(&link).unwrap();
        for path in [&program, &link] {
            std::fs::remove_file(path).unwrap();
            write(path, "new");
        }
        std::fs::rename(dir.join("agent"), dir.join("moved")).unwrap();
        symlink(dir.join("elsewhere"), dir.join("agent")).unwrap();

        let (mut out, _) = Out::capture(false, &["lnk", "upgrade"]);
        let left = before.restore(&mut out, Instant::now());
        assert_eq!(read(&secret), "a secret", "written through the link");
        assert_eq!(read(&program), "old lnk");
        assert_eq!(
            std::fs::read_link(&link).unwrap(),
            Path::new("/opt/lnk-tool")
        );
        let copy = dir.join("copies/1").join(file.strip_prefix("/").unwrap());
        assert_eq!(read(&copy), "old");
        assert!(
            left.iter()
                .any(|said| said.contains(copy.to_str().unwrap())),
            "{left:?}"
        );
    }

    /// A change another program saved once the upgrade had written the file
    /// is never lost: the file goes back as it was, and what was saved is
    /// kept, and said. One nobody else wrote is only put back.
    #[test]
    fn a_change_saved_while_it_ran_is_kept_when_files_go_back() {
        let dir = link_test_kit::TempDir::new("upgrade-saved-since");
        let read = |path: &Path| std::fs::read_to_string(path).unwrap();
        let [saved, quiet, made] = ["saved.json", "quiet.json", "made.json"].map(|f| dir.join(f));
        let mut before = Before::new(&dir.join("copies")).unwrap();
        for (path, was) in [(&saved, Some("old")), (&quiet, Some("old")), (&made, None)] {
            if let Some(was) = was {
                std::fs::write(path, was).unwrap();
            }
            assert!(before.state(path).unwrap());
            std::fs::write(path, "converted").unwrap();
        }
        before.converted();
        std::fs::write(&saved, "a person's change").unwrap();
        std::fs::write(&made, "one more").unwrap();
        let (mut out, captured) = Out::capture(false, &["lnk", "upgrade"]);
        assert!(before.restore(&mut out, Instant::now()).is_empty());
        assert_eq!((read(&saved), read(&quiet)), ("old".into(), "old".into()));
        assert!(!made.exists());
        out.finish(Ok(Done::success(sentence!("Put back."))));
        let said = format!("{}{}", captured.stdout(), captured.stderr());
        let said = said.replace(char::is_whitespace, "");
        for (path, change) in [(&saved, "a person's change"), (&made, "one more")] {
            let copies = dir.join("copies/1").join(path.strip_prefix("/").unwrap());
            let kept = PathBuf::from(format!("{}{SINCE}", copies.display()));
            assert_eq!(read(&kept), change);
            assert!(
                said.contains(path.file_name().unwrap().to_str().unwrap()),
                "{said}"
            );
        }
        assert!(!said.contains("quiet.json"), "{said}");
    }

    /// A file another program is writing isn't put back under it: it's
    /// named, with its copy.
    #[test]
    fn a_file_being_written_is_never_put_back_under_its_writer() {
        let dir = link_test_kit::TempDir::new("upgrade-back-held");
        let file = dir.join("state.json");
        std::fs::write(&file, "old").unwrap();
        let mut before = Before::new(&dir.join("copies")).unwrap();
        assert!(before.state(&file).unwrap());
        std::fs::write(&file, "converted").unwrap();
        before.converted();
        let held = link_files::saved::lock(&file).unwrap();
        let (mut out, _) = Out::capture(false, &["lnk", "upgrade"]);
        let left = before.restore(&mut out, Instant::now());
        drop(held);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "converted");
        assert!(left[0].contains("copies/1"), "{left:?}");
    }
}

#[cfg(test)]
mod fix_tests {
    use super::Fix;

    /// A folder of one's own takes a chmod; root's, left by a `sudo`,
    /// would refuse it and takes its owner back.
    #[test]
    fn a_denied_folder_is_put_right_by_what_refused_it() {
        assert_eq!(Fix::of(1000, 1000), Fix::Mode);
        assert_eq!(Fix::of(0, 1000), Fix::Owner);
    }
}
