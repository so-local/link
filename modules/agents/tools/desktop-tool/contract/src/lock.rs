//! The process holding an X display, as its lock in X's folder names it.
//! Any user of the machine writes there, so what's at the lock may be
//! anything: a pipe nobody writes to, a link, a file with no end.

use std::path::Path;

/// The most bytes of a display's lock read: X writes a process's number,
/// padded to ten characters, and a line's end.
const LOCK_BYTES: u64 = 64;

/// The process `lock` names, read without waiting and through no link.
/// None when there's no lock, or it's no short file naming a process: one
/// that's there still holds its display ([`there`]).
pub fn holder(lock: &Path) -> Option<i32> {
    let (dir, name) = (lock.parent()?, lock.file_name()?);
    let read = link_files::nofollow::Dir::open(dir).and_then(|dir| dir.read(name, LOCK_BYTES));
    // A lock that can't be read names no process, which is the answer.
    let text = String::from_utf8(read.ok()?).ok()?;
    text.trim().parse().ok().filter(|pid| *pid > 0)
}

/// Whether anything is at `path`, a display's lock or socket, a link that
/// leads nowhere among them: X makes neither where something is.
pub fn there(path: &Path) -> bool {
    !matches!(std::fs::symlink_metadata(path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}
