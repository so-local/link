//! The last good map, for a program that keeps running: a bridge, a
//! runner, a server. A command stops where the map can't be read; one of
//! these would end everything it carries, for a file that may be mended a
//! moment later, so it goes on with the map it last read.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use super::{Map, cached, load_cached};

/// Where this program says it goes on with an earlier map, once it asked
/// to ([`go_on`]).
static SAYS: OnceLock<fn(&str)> = OnceLock::new();

/// Each map last read well, by its path.
static LAST: Mutex<Vec<Last>> = Mutex::new(Vec::new());

struct Last {
    path: PathBuf,
    /// The home it was checked against, none for one read unchecked.
    checked: Option<PathBuf>,
    map: Map,
    /// Whether a file held it, not none there.
    found: bool,
    read: Instant,
    /// Whether it's gone on with now, which was said.
    said: bool,
}

/// This program keeps running: where the map can't be read, what takes no
/// error ([`crate::layout::Root::path`], a location's `path` and `at`) is
/// answered by the last one it read well, which `says` is told once. It
/// never answers the layout's defaults for one it can't read, or for one
/// that's gone since it was read, stops where
/// it never read a good one, and takes up a mended one at its next look.
/// What answers errors answers them all the same. Called at its start, and
/// reads the map then, so there's one to go on with.
pub fn go_on(says: fn(&str)) {
    if SAYS.set(says).is_err() {
        return; // Its parts may each ask: the first is told.
    }
    if let (Ok(user_home), Ok(hidden)) = (crate::try_home_dir(), crate::try_installation_dir()) {
        // One it can't read now is the error of whatever first needs it.
        if let Err(why) = standing_in(&user_home, &hidden) {
            says(&format!("starting with no map of Link's folders: {why:#}"));
        }
    }
}

/// An error, in a program that goes on, where the map it read at `path`
/// isn't there any more: none there says the usual places only where there
/// never was one.
pub(super) fn still_there(path: &Path) -> anyhow::Result<()> {
    if SAYS.get().is_none() || std::fs::symlink_metadata(path).is_ok() {
        return Ok(());
    }
    let last = LAST.lock().unwrap_or_else(|poison| poison.into_inner());
    let had = last.iter().any(|last| last.found && last.path == path);
    anyhow::ensure!(!had, "{} is gone since it was read", path.display());
    Ok(())
}

/// The map in `hidden`, as [`load_cached`] checks it for `user_home`, else
/// the last good one in a program that goes on.
pub(in crate::layout) fn standing(user_home: &Path, hidden: &Path) -> anyhow::Result<Map> {
    let now = load_cached(user_home, hidden);
    match SAYS.get() {
        Some(says) => last_good(now, Some(user_home), user_home, hidden, *says),
        None => now,
    }
}

/// The map in `hidden` for a location in it, which a command reads
/// unchecked ([`cached`]). A program that goes on takes the checked one
/// where it ever read one: one it never did has another home than the
/// map's, as a sandbox's proxy has its harness's, and reads it as a command
/// does, else the last it read so.
pub(in crate::layout) fn standing_in(user_home: &Path, hidden: &Path) -> anyhow::Result<Map> {
    let Some(says) = SAYS.get() else {
        return cached(hidden);
    };
    standing(user_home, hidden)
        .or_else(|_unchecked| last_good(cached(hidden), None, user_home, hidden, *says))
}

/// `now`, the map in `hidden` as read now, kept as the last good one, or
/// where it's an error the last good one read so, told to `says`.
fn last_good(
    now: anyhow::Result<Map>,
    checked: Option<&Path>,
    user_home: &Path,
    hidden: &Path,
    says: fn(&str),
) -> anyhow::Result<Map> {
    let path = super::Hidden::Map.at_default(hidden);
    let found = std::fs::symlink_metadata(&path).is_ok();
    let mut last = LAST.lock().unwrap_or_else(|poison| poison.into_inner());
    let known = last
        .iter()
        .position(|last| last.path == path && last.checked.as_deref() == checked);
    match (now, known) {
        (Ok(map), Some(known)) => {
            let known = &mut last[known];
            known.read = Instant::now();
            known.found = found;
            if known.map != map {
                known.map = map.clone();
            }
            if std::mem::take(&mut known.said) {
                says(&format!("{} is read again", path.display()));
            }
            Ok(map)
        }
        (Ok(map), None) => {
            last.push(Last {
                path,
                checked: checked.map(Path::to_path_buf),
                map: map.clone(),
                found,
                read: Instant::now(),
                said: false,
            });
            Ok(map)
        }
        (Err(why), Some(known)) => {
            let known = &mut last[known];
            if !std::mem::replace(&mut known.said, true) {
                says(&format!(
                    "{why:#}: going on with the one read {} s ago, whose Link folder is {}, \
                     until it can be read",
                    known.read.elapsed().as_secs(),
                    known.map.link_folder(user_home).display()
                ));
            }
            Ok(known.map.clone())
        }
        (Err(why), None) => Err(why),
    }
}
