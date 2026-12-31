//! A damaged map moved away. Nothing says then which folders the person
//! had moved, and the usual places would be taken for them: an agent's
//! settings made again with the defaults, an uninstall leaving a folder
//! behind. So until the person has set each and deleted the damaged copy,
//! no map there and one there are both unread, by all but what sets them.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether this program is the one that sets where folders are.
static PLACING: AtomicBool = AtomicBool::new(false);

/// This program lists or sets where Link's folders are (`lnk location`),
/// so it reads the map while a damaged one is set aside.
pub fn placing() {
    PLACING.store(true, Ordering::Relaxed);
}

/// Where the refusal of a damaged map at `path` has it moved.
pub fn aside(path: &Path) -> PathBuf {
    path.with_extension("toml.damaged")
}

/// The damaged map at this path was moved away, and is still there.
#[derive(Debug)]
pub struct SetAside(pub PathBuf);

impl std::fmt::Display for SetAside {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the damaged map.toml was moved to {}: set each folder you moved with \
             lnk location set, then delete that copy",
            self.0.display()
        )
    }
}

impl std::error::Error for SetAside {}

/// An error where the damaged map of `path` is set aside.
pub(super) fn settled(path: &Path) -> anyhow::Result<()> {
    let aside = aside(path);
    // One that can't be looked at is in a folder the map can't be read in.
    let there = aside.symlink_metadata().is_ok();
    match there && !PLACING.load(Ordering::Relaxed) {
        true => Err(SetAside(aside).into()),
        false => Ok(()),
    }
}
