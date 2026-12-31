//! The map: `~/.lnk/safe/link/map.toml`, each location's ID in `layout.toml`
//! mapped to where it is on this machine, pinned the first time it's used,
//! so a later release changing a default leaves an existing machine as it is.
//!
//! The map is at a fixed path, the one location never mapped. The Link
//! folder's entry, `link`, is relative to the user's home folder; every
//! other entry is relative to its part's root (the Link folder or `~/.lnk`),
//! or absolute for data kept elsewhere. Reading it refuses an entry that
//! puts control outside a Safe, code outside `exec`, data inside either, or
//! two locations where their defaults don't overlap.

mod kept;
mod set_aside;

pub use kept::go_on;
pub(super) use kept::{standing, standing_in};
pub use set_aside::{SetAside, aside, placing};

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use anyhow::{Context, bail, ensure};
use serde::{Deserialize, Serialize};

use super::{Hidden, Home, Kind, LAYOUT};
use crate::fs::{Look, Untrusted};

/// The map's ID for the Link folder itself.
pub const LINK: &str = "link";
const HOME_PREFIX: &str = "link.";
const HIDDEN_PREFIX: &str = "lnk.";

/// A location the map can pin: the Link folder, or a location in it or in
/// `~/.lnk`. Its ID is stable while its default path changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Entry {
    Link,
    Home(Home),
    Hidden(Hidden),
}

impl Entry {
    /// Every entry the map holds, in the order `lnk location list` shows them.
    pub fn all() -> impl Iterator<Item = Entry> {
        std::iter::once(Entry::Link)
            .chain(Home::ALL.iter().map(|home| Entry::Home(*home)))
            .chain(
                Hidden::ALL
                    .iter()
                    .filter(|hidden| **hidden != Hidden::Map)
                    .map(|hidden| Entry::Hidden(*hidden)),
            )
    }

    pub fn name(self) -> String {
        #[cfg(test)]
        tests::STEPS.with(|steps| steps.set(steps.get() + 1));
        match self {
            Entry::Link => LINK.into(),
            Entry::Home(home) => format!("{HOME_PREFIX}{}", home.id()),
            Entry::Hidden(hidden) => format!("{HIDDEN_PREFIX}{}", hidden.id()),
        }
    }

    /// The entry named `name`, refusing the map itself and unknown names.
    pub fn parse(name: &str) -> anyhow::Result<Entry> {
        if name == LINK {
            return Ok(Entry::Link);
        }
        static NAMED: LazyLock<BTreeMap<String, Entry>> =
            LazyLock::new(|| Entry::all().map(|key| (key.name(), key)).collect());
        let found = NAMED.get(name).copied();
        if found.is_none() && name == Entry::Hidden(Hidden::Map).name() {
            bail!("{name} is the map itself, which is never mapped");
        }
        found.ok_or_else(|| {
            crate::refused(anyhow::anyhow!(
                "{name:?} isn't a location: lnk location list shows them"
            ))
        })
    }

    pub fn kind(self) -> Kind {
        match self {
            Entry::Link => Kind::Data,
            Entry::Home(home) => home.kind(),
            Entry::Hidden(hidden) => hidden.kind(),
        }
    }

    /// The layout's default, relative to the key's root.
    pub fn default_path(self) -> &'static str {
        match self {
            Entry::Link => &LAYOUT.roots.home,
            Entry::Home(home) => home.relative(),
            Entry::Hidden(hidden) => hidden.relative(),
        }
    }
}

/// The map as written: the Link folder and each location. Its schema is
/// declared in `map/schema.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Map {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub locations: BTreeMap<String, String>,
}

/// The roots a map's entries are resolved against.
#[derive(Clone, Debug)]
pub struct Roots {
    pub user_home: PathBuf,
    pub hidden: PathBuf,
}

crate::specification!(Map, include_str!("map/schema.toml"));

impl Map {
    /// The entry for `key`, if pinned.
    pub fn entry(&self, key: Entry) -> Option<&str> {
        match key {
            Entry::Link => self.link.as_deref(),
            other => self.locations.get(&other.name()).map(String::as_str),
        }
    }

    fn set_entry(&mut self, key: Entry, value: String) {
        match key {
            Entry::Link => self.link = Some(value),
            other => {
                self.locations.insert(other.name(), value);
            }
        }
    }

    /// `key`'s entry, else its default, relative to its root or absolute.
    pub fn relative(&self, key: Entry) -> &str {
        self.entry(key).unwrap_or(key.default_path())
    }

    /// The Link folder under `user_home`.
    pub fn link_folder(&self, user_home: &Path) -> PathBuf {
        resolve(user_home, self.relative(Entry::Link))
    }

    /// Where `key` is, its root resolved from `roots`.
    pub fn path(&self, key: Entry, roots: &Roots) -> PathBuf {
        match key {
            Entry::Link => self.link_folder(&roots.user_home),
            Entry::Home(_) => resolve(&self.link_folder(&roots.user_home), self.relative(key)),
            Entry::Hidden(_) => resolve(&roots.hidden, self.relative(key)),
        }
    }

    /// Pin every location not yet pinned to its default. True when a key
    /// was added, so the map needs writing.
    pub fn pin(&mut self) -> bool {
        let mut added = false;
        for key in Entry::all() {
            if self.entry(key).is_none() {
                self.set_entry(key, key.default_path().into());
                added = true;
            }
        }
        added
    }

    /// Refuse an entry in the wrong part, an unknown key or an overlap the
    /// defaults don't have. Its schema is checked as it's read.
    pub fn check(&self, roots: &Roots) -> anyhow::Result<()> {
        for name in self.locations.keys() {
            let key = Entry::parse(name)?;
            ensure!(
                key != Entry::Link,
                "the Link folder's entry is link, outside [locations]"
            );
        }
        let link = self.link_folder(&roots.user_home);
        ensure!(
            link.starts_with(&roots.user_home)
                || Path::new(self.relative(Entry::Link)).is_absolute(),
            "the Link folder is in the home folder or at an absolute path"
        );
        if let Some(entry) = &self.link {
            checked_entry(entry)?;
            if !Path::new(entry).is_absolute() {
                super::visible(Path::new(entry))?;
            }
        }
        ensure!(
            !link.starts_with(&roots.hidden) && !roots.hidden.starts_with(&link),
            "the Link folder and {} are apart",
            roots.hidden.display()
        );
        let safes = [
            self.path(Entry::Home(Home::Safe), roots),
            roots.hidden.join(&LAYOUT.boundaries.hidden_safe),
        ];
        let exec = roots.hidden.join(&LAYOUT.boundaries.exec);
        let mut resolved = Vec::new();
        for key in Entry::all().filter(|key| *key != Entry::Link) {
            let entry = self.relative(key);
            checked_entry(entry)?;
            let path = self.path(key, roots);
            let in_safe = safes.iter().any(|safe| path.starts_with(safe));
            match key.kind() {
                Kind::Control => ensure!(
                    in_safe || key == Entry::Home(Home::Safe),
                    "{} is control, which stays in Link Safe: {} isn't. If you moved the Link \
                     folder too, set the Link folder first",
                    key.name(),
                    path.display()
                ),
                Kind::Exec => ensure!(
                    path.starts_with(&exec),
                    "{} holds programs, which stay in {}",
                    key.name(),
                    exec.display()
                ),
                Kind::Data => ensure!(
                    !in_safe && !path.starts_with(&exec),
                    "{} is data, which a run may reach: {} is in Link Safe or exec",
                    key.name(),
                    path.display()
                ),
            }
            if key.kind() == Kind::Data && matches!(key, Entry::Hidden(_)) {
                ensure!(
                    !path.starts_with(&link),
                    "{} is in the Link folder, which isn't its part",
                    key.name()
                );
            }
            resolved.push((key, path));
        }
        // Two locations overlap where one is a folder above the other, so
        // each looks up the folders above it: every program Link starts
        // checks the map, and comparing each pair costs it milliseconds.
        let mut at = HashMap::with_capacity(resolved.len());
        for (key, path) in &resolved {
            if let Some(other) = at.insert(path.as_path(), *key) {
                bail!(overlap(other, *key, path));
            }
        }
        for (key, path) in &resolved {
            for above in path.ancestors().skip(1) {
                #[cfg(test)]
                tests::STEPS.with(|steps| steps.set(steps.get() + 1));
                let Some(outer) = at.get(above) else {
                    continue;
                };
                let nested = same_root(*key, *outer)
                    && Path::new(key.default_path()).starts_with(outer.default_path());
                ensure!(nested, overlap(*outer, *key, above));
            }
        }
        Ok(())
    }
}

fn overlap(one: Entry, other: Entry, at: &Path) -> String {
    let (one, other) = (one.min(other), one.max(other));
    format!(
        "{} and {} overlap at {}",
        one.name(),
        other.name(),
        at.display()
    )
}

fn same_root(a: Entry, b: Entry) -> bool {
    matches!(
        (a, b),
        (Entry::Home(_), Entry::Home(_)) | (Entry::Hidden(_), Entry::Hidden(_))
    )
}

fn checked_entry(entry: &str) -> anyhow::Result<()> {
    let path = Path::new(entry);
    ensure!(
        !entry.is_empty()
            && path
                .components()
                .all(|part| { matches!(part, Component::RootDir | Component::Normal(_)) }),
        "{entry:?} isn't a plain path: no .., . or empty part"
    );
    Ok(())
}

fn resolve(root: &Path, entry: &str) -> PathBuf {
    if Path::new(entry).is_absolute() {
        PathBuf::from(entry)
    } else {
        root.join(entry)
    }
}

/// Read the map in installation folder `hidden`: an empty one when missing,
/// or hidden from this process by its sandbox.
pub fn read(hidden: &Path) -> anyhow::Result<Map> {
    let path = Hidden::Map.at_default(hidden);
    #[cfg(test)]
    tests::READS.with(|reads| reads.set(reads.get() + 1));
    known(&path)?;
    if std::fs::symlink_metadata(&path).is_err_and(|why| hidden_by_sandbox(&why)) {
        return Ok(Map::default());
    }
    let map: Option<Map> = match crate::saved::read_optional(&path) {
        Err(err) if err.chain().any(|why| why.is::<Untrusted>()) && never_there(hidden, &path) => {
            None
        }
        read => read.map_err(|err| damaged(err, &path))?,
    };
    Ok(map.unwrap_or_default())
}

/// Whether there's no map at `path`, and nobody else could have taken it
/// from its installation folder `hidden`: one missing from a folder others
/// may write is refused, not the defaults. A folder above, as the shared
/// one an agent's home on a box is in, has no say in one that isn't there.
fn never_there(hidden: &Path, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let gone = |at: &Path| std::fs::symlink_metadata(at).is_err_and(|why| isnt_there(&why));
    let Some(Ok(home)) = hidden.parent().map(std::fs::metadata) else {
        return false;
    };
    // SAFETY: geteuid has no failure and touches no memory.
    let owners = believed(unsafe { libc::geteuid() }, home.uid());
    let own = |folder: &Path| match std::fs::symlink_metadata(folder) {
        Ok(folder) => {
            folder.is_dir() && owners.contains(&folder.uid()) && folder.mode() & 0o022 == 0
        }
        Err(why) => isnt_there(&why),
    };
    gone(path)
        && path
            .ancestors()
            .skip(1)
            .take_while(|folder| folder.starts_with(hidden))
            .all(own)
}

/// Whose folder is believed about a missing map, by the user `me`: root's
/// and your own, and for root, looking into someone's `home`, theirs. Yours
/// run with another user's home, as `su` leaves it, doesn't take their word.
fn believed(me: u32, home: u32) -> [u32; 2] {
    [0, if me == 0 { home } else { me }]
}

/// The map at this path holds what no `lnk` reads as one. It's restored,
/// or moved away for the layout's places: nothing says what it held.
#[derive(Debug)]
pub struct Damaged(pub PathBuf);

impl std::fmt::Display for Damaged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} isn't a map Link can read", self.0.display())
    }
}

impl std::error::Error for Damaged {}

/// `err`, of reading the map at `path`, as [`Damaged`] where it's what the
/// file holds: not one a newer release wrote, which an upgrade reads, nor
/// one the system or an untrusted folder kept from being read.
fn damaged(err: anyhow::Error, path: &Path) -> anyhow::Error {
    let kept_from = |cause: &(dyn std::error::Error + 'static)| {
        cause.is::<std::io::Error>() || cause.is::<Untrusted>()
    };
    match crate::schema::is_newer(&err) || err.chain().any(kept_from) {
        true => err,
        false => err.context(Damaged(path.to_path_buf())),
    }
}

/// Read and check the map in `hidden`, its entries resolved for `user_home`.
pub fn load(user_home: &Path, hidden: &Path) -> anyhow::Result<Map> {
    let map = read(hidden)?;
    map.check(&Roots {
        user_home: user_home.into(),
        hidden: hidden.into(),
    })
    .map_err(|err| {
        let path = Hidden::Map.at_default(hidden);
        damaged(err.context(format!("reading {}", path.display())), &path)
    })?;
    Ok(map)
}

/// Write `map` whole, after checking it, through `lock`, the map's lock.
fn write(
    lock: &crate::saved::Held,
    user_home: &Path,
    hidden: &Path,
    map: &Map,
) -> anyhow::Result<()> {
    map.check(&Roots {
        user_home: user_home.into(),
        hidden: hidden.into(),
    })?;
    lock.write(map)?;
    forget(&Hidden::Map.at_default(hidden));
    Ok(())
}

/// Pin every location not yet in the map in `hidden`, under its lock.
pub fn pin(user_home: &Path, hidden: &Path) -> anyhow::Result<()> {
    let path = Hidden::Map.at_default(hidden);
    let lock = crate::settings::lock(&path)?;
    let mut map = load(user_home, hidden)?;
    if map.pin() {
        write(&lock, user_home, hidden, &map)?;
    }
    Ok(())
}

/// Move `key` to `to`: its files, when they're there and `to` isn't, and its
/// entry with every entry nested in it. When the files are already at `to`
/// and gone from where the map said, only the entry changes. Returns where
/// it was.
pub fn set(user_home: &Path, hidden: &Path, key: Entry, to: &Path) -> anyhow::Result<PathBuf> {
    change(user_home, hidden, key, to, true)
}

/// [`set`] of files the caller knows are at `to`: only the entry changes,
/// and whatever is at the old place is no part of the location.
pub fn point(user_home: &Path, hidden: &Path, key: Entry, to: &Path) -> anyhow::Result<PathBuf> {
    change(user_home, hidden, key, to, false)
}

/// Whether [`set`] would take `to` for `key`, or without `files`
/// [`point`]: their refusal, with nothing changed.
pub fn check(
    user_home: &Path,
    hidden: &Path,
    key: Entry,
    to: &Path,
    files: bool,
) -> anyhow::Result<()> {
    changed(user_home, hidden, key, to, files).map(|_| ())
}

fn change(
    user_home: &Path,
    hidden: &Path,
    key: Entry,
    to: &Path,
    files: bool,
) -> anyhow::Result<PathBuf> {
    let lock = crate::settings::lock(&Hidden::Map.at_default(hidden))?;
    let (map, was, moves) = changed(user_home, hidden, key, to, files)?;
    if was == to {
        return Ok(was);
    }
    let record = || write(&lock, user_home, hidden, &map);
    match moves {
        true => moving(&was, to, record)?,
        false => record()?,
    }
    Ok(was)
}

/// The map with `key` at `to`, where it was, and whether files are to be
/// moved there. A `to` that can't be is refused.
fn changed(
    user_home: &Path,
    hidden: &Path,
    key: Entry,
    to: &Path,
    files: bool,
) -> anyhow::Result<(Map, PathBuf, bool)> {
    ensure!(to.is_absolute(), "{} isn't an absolute path", to.display());
    checked_entry(&to.display().to_string())?;
    let mut map = load(user_home, hidden)?;
    map.pin();
    let roots = Roots {
        user_home: user_home.into(),
        hidden: hidden.into(),
    };
    let was = map.path(key, &roots);
    if was == to {
        return Ok((map, was, false));
    }
    // What's inside it moves with it: an entry under it, relative to the
    // Link folder's or written out whole, follows to the same place in `to`.
    let nested: Vec<(Entry, PathBuf)> = Entry::all()
        .filter(|other| *other != key)
        .map(|other| (other, map.path(other, &roots)))
        .filter(|(other, there)| {
            there.starts_with(&was)
                && (key != Entry::Link || Path::new(map.relative(*other)).is_absolute())
        })
        .collect();
    let root_of = |map: &Map, key: Entry| match key {
        Entry::Link => user_home.to_path_buf(),
        Entry::Home(_) => map.link_folder(user_home),
        Entry::Hidden(_) => hidden.to_path_buf(),
    };
    let entry = relative_to(&root_of(&map, key), to);
    map.set_entry(key, entry);
    for (other, there) in &nested {
        let moved = to.join(there.strip_prefix(&was).expect("nested"));
        let entry = relative_to(&root_of(&map, *other), &moved);
        map.set_entry(*other, entry);
    }
    map.check(&roots)?;
    let moves = files && exists(&was)?;
    ensure!(
        !moves || !exists(to)?,
        "{} is at {}, and {} is there already: name a place that isn't, or, if you moved it there \
         yourself, move what's at {} elsewhere first",
        key.name(),
        was.display(),
        to.display(),
        was.display()
    );
    Ok((map, was, moves))
}

/// Moves the files at `was` to `to`, then has `record` say so. Where it
/// can't, the files go back, or the error says where they are.
fn moving(
    was: &Path,
    to: &Path,
    record: impl FnOnce() -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("making {}", parent.display()))?;
    }
    std::fs::rename(was, to).map_err(|err| {
        if err.raw_os_error() == Some(libc::EXDEV) {
            anyhow::anyhow!(
                "{} is on another disk from {}: copy it there, delete the original, then set it again",
                to.display(),
                was.display()
            )
        } else {
            anyhow::Error::new(err)
                .context(format!("moving {} to {}", was.display(), to.display()))
        }
    })?;
    record().map_err(|err| match std::fs::rename(to, was) {
        Ok(()) => err,
        Err(back) => err.context(format!(
            "what was at {} is at {} now, and couldn't be moved back ({back})",
            was.display(),
            to.display()
        )),
    })
}

fn exists(path: &Path) -> anyhow::Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err).with_context(|| format!("reading {}", path.display())),
    }
}

/// `path` relative to `root` when inside it, else absolute.
fn relative_to(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rest) if !rest.as_os_str().is_empty() => rest.display().to_string(),
        _ => path.display().to_string(),
    }
}

/// Each map read: its path, the look at it then, and the map. While a look
/// at it says the same, the file is the one already read.
type Cached = (PathBuf, Look, Map);
static CACHE: Mutex<Vec<Cached>> = Mutex::new(Vec::new());
/// Maps read and checked: the map's path, the user's home it was checked
/// for, the look at it then and the map.
type Checked = (PathBuf, PathBuf, Look, Map);
static CHECKED: Mutex<Vec<Checked>> = Mutex::new(Vec::new());

/// Drops what was read of the map at `path`, which a write just replaced:
/// every other map's reading stays.
fn forget(path: &Path) {
    CACHE
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .retain(|(at, _, _)| at != path);
    CHECKED
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .retain(|(at, _, _, _)| at != path);
}

/// [`load`], read and checked once while its file is unchanged: each path
/// a program resolves in the Link folder asks for the map, dozens of times
/// in one command. A map refused is read again when next asked for.
pub fn load_cached(user_home: &Path, hidden: &Path) -> anyhow::Result<Map> {
    let path = Hidden::Map.at_default(hidden);
    known(&path)?;
    let seen = Look::at(&path);
    let kept = lasts(&seen, &path);
    if kept {
        let checked = CHECKED.lock().unwrap_or_else(|poison| poison.into_inner());
        if let Some((_, _, _, map)) = checked
            .iter()
            .find(|(at, home, was, _)| at == &path && home == user_home && was == &seen)
        {
            return Ok(map.clone());
        }
    }
    let map = load(user_home, hidden)?;
    if kept {
        let mut checked = CHECKED.lock().unwrap_or_else(|poison| poison.into_inner());
        checked.retain(|(at, home, _, _)| !(at == &path && home == user_home));
        checked.push((path, user_home.to_path_buf(), seen, map.clone()));
    }
    Ok(map)
}

/// The map in `hidden`, unchecked, as cheaply as its file allows: a reader
/// asking for many paths reads it once while it's unchanged. One that can't
/// be read is an error, told at each asking, and never the defaults.
pub(super) fn cached(hidden: &Path) -> anyhow::Result<Map> {
    let path = Hidden::Map.at_default(hidden);
    known(&path)?;
    let look = Look::at(&path);
    let kept = lasts(&look, &path);
    if kept {
        let cache = CACHE.lock().unwrap_or_else(|poison| poison.into_inner());
        if let Some((_, _, map)) = cache
            .iter()
            .find(|(at, seen, _)| at == &path && seen == &look)
        {
            return Ok(map.clone());
        }
    }
    let map = read(hidden)?;
    if kept {
        let mut cache = CACHE.lock().unwrap_or_else(|poison| poison.into_inner());
        cache.retain(|(at, _, _)| at != &path);
        cache.push((path, look, map.clone()));
    }
    Ok(map)
}

/// An error where what's at `path` now, a map or none, isn't what says
/// where Link's folders are.
fn known(path: &Path) -> anyhow::Result<()> {
    set_aside::settled(path)?;
    kept::still_there(path)
}

/// Whether what's read of the map at `path` holds while a look says what
/// `look` did: one that found nothing may only have been refused.
fn lasts(look: &Look, path: &Path) -> bool {
    look.found() || std::fs::symlink_metadata(path).is_err_and(|why| isnt_there(&why))
}

/// Whether `why`, of a look at the map, is that there's none for this
/// process.
fn isnt_there(why: &std::io::Error) -> bool {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    matches!(why.kind(), NotFound | NotADirectory) || hidden_by_sandbox(why)
}

/// Whether `why`, of a look at the map, is this process's sandbox hiding
/// it: Seatbelt answers EPERM, which no file's or folder's own modes do.
/// In Linux's sandbox there's no such file.
fn hidden_by_sandbox(why: &std::io::Error) -> bool {
    cfg!(target_os = "macos") && why.raw_os_error() == Some(libc::EPERM)
}

#[cfg(test)]
mod tests;
