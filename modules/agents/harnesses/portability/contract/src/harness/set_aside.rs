//! What stays in a harness's home as its agent leaves Link's sandbox
//! (`lnk agent start --no-sandbox`), and what goes. In the sandbox the agent
//! could write all of its home, and without one what its harness reads there
//! would run as the person. No list of what a program may run is complete,
//! so each adapter says what is data ([`Declared::data`]), which stays, and
//! everything else goes, whole and unread: settings, which Link writes
//! again, and whatever a later release of the harness adds.
//!
//! The agent's files folder may be one a person chose, a project of theirs
//! say, so nothing there goes but what an adapter names
//! ([`Declared::files`]), and only as its person says.
//!
//! This finds and moves ([`Declared::undeclared`], [`Declared::named`],
//! [`take`]). `lnk-agent` decides, and tells the person.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fmt::Write;
use std::io::{Error, ErrorKind};
use std::path::{Component, Path, PathBuf};

use link_files::nofollow::{Copying, Dir, Kind, Links};
use link_files::state::Area;
use link_format::WithinExt;
use serde::{Deserialize, Serialize};

/// What one harness's adapter says of the folders its agent writes (its
/// `set_aside.toml`, in its contract). `*` in a name is any text.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Declared {
    /// What of its home is data, by path from `~/`: conversations, memory,
    /// instructions, skills, and what the agent made. A folder is, with all
    /// in it but links, `.git` and `.envrc`.
    #[serde(default)]
    pub data: Vec<String>,
    /// What in those folders isn't, since the harness would run or trust it
    /// there by itself. A `**/` is any folders, or none.
    #[serde(default)]
    pub apart: Vec<String>,
    /// Where it keeps instructions and skills of its own, each a file or
    /// folder by path from `~/`. The owner is told what changes there.
    #[serde(default)]
    pub instructions: Vec<String>,
    /// What it reads from the agent's files folder that can run a program
    /// or loosen its own sandbox.
    #[serde(default)]
    pub files: Vec<Named>,
}

/// Files and folders of one kind in the agent's files folder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Named {
    /// What they are, for the person who may put one back.
    pub what: String,
    /// Where each is, by path from `./`. A `**/` is any folders, or none.
    pub paths: Vec<String>,
}

/// One thing that goes: a file, a link or a whole folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// What it is, where an adapter named it.
    pub what: Option<String>,
    /// Where it is in the folder looked in.
    pub path: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Limits {
    unchanged: Unchanged,
}

/// How much of one thing is read for its [`digest`].
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct Unchanged {
    /// Files and folders.
    entries: usize,
    /// In bytes, of all its files.
    bytes: u64,
}

static LIMITS: std::sync::LazyLock<Limits> = std::sync::LazyLock::new(|| {
    toml::from_str(include_str!("set_aside.toml")).expect("set_aside.toml reads")
});

/// What Git, and a shell with direnv, run a program from in any folder they
/// are used in, so it's data nowhere: a repository's settings and hooks.
const RUN_ANYWHERE: [&str; 2] = [".git", ".envrc"];

/// What Link keeps in any harness's home that is data.
const LINKS: [Area; 2] = [Area::Context, Area::Measures];

impl Declared {
    /// What an adapter's own `set_aside.toml` says.
    pub fn read(text: &str) -> anyhow::Result<Self> {
        toml::from_str(text).within("reading the adapter's set_aside.toml")
    }

    /// Whether it says nothing.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// What home `home` holds that is no data of the harness's, of Link's or
    /// in `also` (paths from `~/`), sorted. Nothing is changed.
    pub fn undeclared(&self, home: &Path, also: &[String]) -> anyhow::Result<Vec<Found>> {
        let mut data: Vec<PathBuf> = LINKS
            .iter()
            .map(|area| link_files::state::path(Path::new(""), *area))
            .collect();
        for path in self.data.iter().chain(also) {
            data.push(below("~/", path)?);
        }
        let mut found = Vec::new();
        let Some(dir) = opened(home)? else {
            return Ok(found);
        };
        let reading = || format!("reading {}", home.display());
        for path in &self.apart {
            let pattern = below("~/", path)?;
            named(&dir, Path::new(""), &pattern, "", &mut found).within(reading())?;
        }
        for apart in &mut found {
            apart.what = None;
        }
        let apart = found.iter().map(|found| found.path.clone()).collect();
        undeclared(&dir, Path::new(""), &data, &apart, &mut found).within(reading())?;
        found.sort_by(|a, b| a.path.cmp(&b.path));
        // What goes, goes whole: nothing in it goes again.
        found.dedup_by(|below, above| below.path.starts_with(&above.path));
        Ok(found)
    }

    /// What files folder `files` holds of what [`Self::files`] names.
    /// Nothing is changed.
    pub fn named(&self, files: &Path) -> anyhow::Result<Vec<Found>> {
        let mut found = Vec::new();
        let Some(dir) = opened(files)? else {
            return Ok(found);
        };
        for kind in &self.files {
            for path in &kind.paths {
                let pattern = below("./", path)?;
                named(&dir, Path::new(""), &pattern, &kind.what, &mut found)
                    .within(format!("reading {}", files.join(&pattern).display()))?;
            }
        }
        Ok(found)
    }
}

/// Folder `path`, through any link: the caller's own. None when there's none.
fn opened(path: &Path) -> std::io::Result<Option<Dir>> {
    match Dir::open(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        dir => dir.map(Some),
    }
}

/// Folder `name` of `dir`, at `path`, which an error names.
fn inside(dir: &Dir, name: &OsStr, path: &Path) -> std::io::Result<Dir> {
    dir.folder(name)
        .map_err(|err| Error::new(err.kind(), format!("{}: {err}", path.display())))
}

/// `path` without its `prefix`, in the folder that stands for.
fn below(prefix: &str, path: &str) -> anyhow::Result<PathBuf> {
    path.strip_prefix(prefix)
        .map(PathBuf::from)
        .filter(|path| {
            path.file_name().is_some()
                && path.components().all(|c| matches!(c, Component::Normal(_)))
        })
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "it names nothing in its folder"))
        .within(format!("reading {path} (from {prefix})"))
}

/// How `path` is to what `pattern` names.
#[derive(PartialEq)]
enum Fits {
    It,
    /// A folder on the way to it.
    Above,
    Not,
}

fn fits(pattern: &Path, path: &Path) -> Fits {
    let mut names = pattern.iter();
    for name in path {
        if !names.next().is_some_and(|pattern| matches(pattern, name)) {
            return Fits::Not;
        }
    }
    match names.next() {
        None => Fits::It,
        Some(_) => Fits::Above,
    }
}

/// Which of `names`, all that `dir` holds, `pattern` names there. A disk may
/// take more than one spelling of a name, whatever its case or how its
/// letters are written, so what it opens by `pattern` is asked of it.
fn spelled(dir: &Dir, pattern: &OsStr, names: &[OsString]) -> std::io::Result<Vec<OsString>> {
    if pattern.to_str().is_some_and(|text| text.contains('*')) {
        let lower = |name: &OsStr| OsString::from(name.to_string_lossy().to_lowercase());
        let pattern = lower(pattern);
        let named = names.iter().filter(|name| matches(&pattern, &lower(name)));
        return Ok(named.cloned().collect());
    }
    if names.iter().any(|name| name == pattern) {
        return Ok(vec![pattern.to_owned()]);
    }
    let opened = match dir.stat(pattern) {
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        opened => opened?,
    };
    let mut same = Vec::new();
    for name in names {
        let stat = dir.stat(name)?;
        if (stat.dev, stat.ino) == (opened.dev, opened.ino) {
            same.push(name.clone());
        }
    }
    Ok(same)
}

/// Whether `name` is what `pattern` says, one `*` in it any text.
fn matches(pattern: &OsStr, name: &OsStr) -> bool {
    match pattern.to_str().and_then(|text| text.split_once('*')) {
        None => pattern == name,
        Some((before, after)) => name.to_str().is_some_and(|name| {
            name.len() >= before.len() + after.len()
                && name.starts_with(before)
                && name.ends_with(after)
        }),
    }
}

/// Adds what `dir`, at `at`, holds that is no `data`, but `apart`, which is
/// found already. A folder on the way to
/// some is gone through, and one that isn't goes whole. A link is never
/// data: a harness would read, and write, what it leads to.
fn undeclared(
    dir: &Dir,
    at: &Path,
    data: &[PathBuf],
    apart: &BTreeSet<PathBuf>,
    found: &mut Vec<Found>,
) -> std::io::Result<()> {
    let mut names = dir.names()?;
    names.sort();
    for name in names {
        let path = at.join(&name);
        if apart.contains(&path) {
            continue;
        }
        let fits: Vec<Fits> = data.iter().map(|data| fits(data, &path)).collect();
        match dir.kind(&name)? {
            Kind::File if fits.contains(&Fits::It) => {}
            Kind::Folder if fits.contains(&Fits::It) => {
                no_file(&inside(dir, &name, &path)?, &path, apart, found)?;
            }
            Kind::Folder if fits.contains(&Fits::Above) => {
                undeclared(&inside(dir, &name, &path)?, &path, data, apart, found)?;
            }
            // Nothing in it, as Link leaves a new home's.
            Kind::Folder if inside(dir, &name, &path)?.names()?.is_empty() => {}
            _ => found.push(Found { what: None, path }),
        }
    }
    Ok(())
}

/// Adds what data folder `dir`, at `at`, holds that is neither a file nor a
/// folder, or is [`RUN_ANYWHERE`], but `apart`, which is found already.
fn no_file(
    dir: &Dir,
    at: &Path,
    apart: &BTreeSet<PathBuf>,
    found: &mut Vec<Found>,
) -> std::io::Result<()> {
    for name in dir.names()? {
        let path = at.join(&name);
        if apart.contains(&path) {
            continue;
        }
        // A disk may open a name by another case.
        let runs = |run: &str| name.eq_ignore_ascii_case(run);
        match dir.kind(&name)? {
            _ if RUN_ANYWHERE.iter().any(|run| runs(run)) => {
                found.push(Found { what: None, path });
            }
            Kind::File => {}
            Kind::Folder => no_file(&inside(dir, &name, &path)?, &path, apart, found)?,
            Kind::Link | Kind::Other => found.push(Found { what: None, path }),
        }
    }
    Ok(())
}

/// [`named`], in folder `dir` and every folder below it. One this account
/// can't open its harness can't either, so it's said and passed by.
fn at_any_depth(
    dir: &Dir,
    at: &Path,
    pattern: &Path,
    what: &str,
    found: &mut Vec<Found>,
) -> std::io::Result<()> {
    named(dir, at, pattern, what, found)?;
    let mut names = dir.names()?;
    names.sort();
    for name in names {
        let path = at.join(&name);
        // What goes, goes whole.
        if found.iter().any(|found| found.path == path) || dir.kind(&name)? != Kind::Folder {
            continue;
        }
        match inside(dir, &name, &path) {
            Err(err) if err.kind() == ErrorKind::PermissionDenied => {
                link_format::aside_failed("look for what a harness would load", &err);
            }
            below => at_any_depth(&below?, &path, pattern, what, found)?,
        }
    }
    Ok(())
}

/// Adds what `dir`, at `at`, holds of `pattern`, which is `what`. A link on
/// the way is itself that, since what it leads to is what the harness would
/// read. Any other file there leads nowhere.
fn named(
    dir: &Dir,
    at: &Path,
    pattern: &Path,
    what: &str,
    found: &mut Vec<Found>,
) -> std::io::Result<()> {
    let mut parts = pattern.iter();
    let Some(part) = parts.next() else {
        return Ok(());
    };
    let rest = parts.as_path();
    if part == "**" {
        return at_any_depth(dir, at, rest, what, found);
    }
    let above = rest.file_name().is_some();
    let mut names = dir.names()?;
    names.sort();
    for name in spelled(dir, part, &names)? {
        let path = at.join(&name);
        // What goes, goes whole.
        if found.iter().any(|found| found.path == path) {
            continue;
        }
        let kind = dir.kind(&name)?;
        if above && kind == Kind::Folder {
            named(&inside(dir, &name, &path)?, &path, rest, what, found)?;
        } else if !above || kind == Kind::Link {
            let what = match (above, kind) {
                (true, _) => format!("{what}, through a link"),
                (_, Kind::Link) => format!("{what}, as a link"),
                _ => what.to_string(),
            };
            let what = Some(what);
            found.push(Found { what, path });
        }
    }
    Ok(())
}

/// The folder of `root` that holds `path`, through no link, and its name.
fn holding<'p>(root: &Path, path: &'p Path) -> std::io::Result<(Dir, &'p OsStr)> {
    let name = path
        .file_name()
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "it names no file"))?;
    let mut dir = Dir::open(root)?;
    for part in path.parent().unwrap_or(Path::new("")) {
        dir = dir.folder(part)?;
    }
    Ok((dir, name))
}

/// Moves `path` of folder `root`, as [`Declared`] found it, to the same place
/// in folder `into`, made when it isn't there: a link goes, never what it
/// names. Where it is now.
pub fn take(root: &Path, path: &Path, into: &Path) -> anyhow::Result<PathBuf> {
    let moved = || -> anyhow::Result<()> {
        let (dir, name) = holding(root, path)?;
        link_files::create_private_dir(into)?;
        let mut kept = Dir::open(into)?;
        for part in path.parent().unwrap_or(Path::new("")) {
            kept = kept.create_folder(part, 0o700)?;
        }
        match dir.rename_new_to(name, &kept, name) {
            Err(err) if err.kind() == ErrorKind::CrossesDevices => across(&dir, name, &kept),
            moved => Ok(moved?),
        }
    };
    moved().within(format!("setting aside {}", root.join(path).display()))?;
    Ok(into.join(path))
}

/// Moves all that folder `from` holds, as [`take`] put it there, back to its
/// place in folder `root`. What's at its place since goes, but a folder holds
/// both. A link is never followed, and carried on where one was cut.
pub fn put_back(from: &Path, root: &Path) -> anyhow::Result<()> {
    let back = || -> anyhow::Result<()> { all_back(&Dir::open(from)?, &Dir::open(root)?) };
    back().within(format!(
        "putting what's in {} back in {}",
        from.display(),
        root.display()
    ))
}

fn all_back(from: &Dir, to: &Dir) -> anyhow::Result<()> {
    for name in from.names()? {
        let there = match to.kind(&name) {
            Err(err) if err.kind() == ErrorKind::NotFound => None,
            kind => Some(kind?),
        };
        match (from.kind(&name)?, there) {
            (Kind::Folder, Some(Kind::Folder)) => {
                all_back(&from.folder(&name)?, &to.folder(&name)?)?;
                // Empty now.
                from.remove_folder(&name)?;
                continue;
            }
            (_, Some(Kind::Folder)) => to.remove_all(&name)?,
            (_, Some(_)) => to.remove_file(&name)?,
            (_, None) => {}
        }
        match from.rename_new_to(&name, to, &name) {
            Err(err) if err.kind() == ErrorKind::CrossesDevices => across(from, &name, to)?,
            moved => moved?,
        }
    }
    Ok(())
}

/// `name` of `dir` moved into `kept` on another file system: copied whole
/// first, and gone from `dir` only then.
fn across(dir: &Dir, name: &OsStr, kept: &Dir) -> anyhow::Result<()> {
    match dir.kind(name)? {
        Kind::Folder => {
            let copy = kept.create_new_folder(name, 0o700)?;
            dir.folder(name)?
                .copy_into(&copy, &Copying::private(Links::Keep))?;
            dir.remove_all(name)?;
        }
        Kind::File => {
            let mut from = dir.open_entry(name)?;
            std::io::copy(&mut from, &mut kept.create_new(name, 0o600)?)?;
            dir.remove_file(name)?;
        }
        Kind::Link => {
            kept.symlink(&dir.read_link(name)?, name)?;
            dir.remove_file(name)?;
        }
        // A pipe or a socket holds nothing to keep.
        Kind::Other => dir.remove_file(name)?,
    }
    Ok(())
}

/// The SHA-256 of `path` in folder `root`, whole: each name in it, whether it
/// runs, and what it holds. None where that can't be told: a link, whose end
/// may change while it doesn't, or more than is read for it.
pub fn digest(root: &Path, path: &Path) -> Option<String> {
    let mut said = String::new();
    let mut left = LIMITS.unchanged;
    let told = holding(root, path)
        .and_then(|(dir, name)| added(&dir, name, Path::new(name), &mut left, &mut said));
    match told {
        Ok(true) => Some(link_digest::sha256(said.as_bytes())),
        // One that can't be read isn't known to be as it was, so it goes.
        Ok(false) | Err(_) => None,
    }
}

/// Adds `name` in `dir`, at `at`, and all in it to `said`: whether all of it
/// could be told, within `left`.
fn added(
    dir: &Dir,
    name: &OsStr,
    at: &Path,
    left: &mut Unchanged,
    said: &mut String,
) -> std::io::Result<bool> {
    let stat = dir.stat(name)?;
    if left.entries == 0 {
        return Ok(false);
    }
    left.entries -= 1;
    let runs = stat.mode & 0o111 != 0;
    match stat.kind {
        Kind::Folder => {
            writeln!(said, "folder {at:?}").map_err(Error::other)?;
            let folder = dir.folder(name)?;
            let mut names = folder.names()?;
            names.sort();
            for name in names {
                if !added(&folder, &name, &at.join(&name), left, said)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        Kind::File if stat.size <= left.bytes => {
            // No more is read than was counted: one that grew meanwhile
            // isn't as it was.
            let read = dir.read(name, stat.size)?;
            left.bytes -= read.len() as u64;
            let sum = link_digest::sha256(&read);
            writeln!(said, "file {at:?} {runs} {sum}").map_err(Error::other)?;
            Ok(true)
        }
        Kind::File | Kind::Link | Kind::Other => Ok(false),
    }
}

#[cfg(test)]
mod tests;
