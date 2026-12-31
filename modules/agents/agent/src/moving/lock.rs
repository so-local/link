//! An agent's lock: a move, a migration, a deletion and a start of it each
//! hold it, one at a time but for starts, which share it.

use anyhow::anyhow;
use link_format::WithinExt;

/// The lock of agent `id`'s (`name`'s) move from this computer, held
/// while it lives: `~/.lnk/safe/agents/transfers/moving/<id>.lock`. Refused while
/// another move of it holds it, or a restore of it hasn't finished.
pub(crate) fn moving_lock(id: &str, name: &str) -> anyhow::Result<MovingLock> {
    let lock = try_moving_lock(id)?.ok_or_else(|| being_moved(name))?;
    super::journal::check_whole(id, name)?;
    Ok(lock)
}

/// Why nothing else is done with agent `name` while a move, a migration, a
/// deletion or a start holds it.
pub(crate) fn being_moved(name: &str) -> anyhow::Error {
    link_format::refused(anyhow!(
        "{name} is being moved already, or started or deleted, by another lnk: try again once \
         that's over"
    ))
}

/// [`moving_lock`], none while another move of it holds it.
pub(crate) fn try_moving_lock(id: &str) -> anyhow::Result<Option<MovingLock>> {
    let lock = try_lock_in(&link_files::layout::Hidden::Moving.path(), id)?;
    if let Some(lock) = &lock {
        lock.0.set_len(0).within("taking the agent's lock")?;
    }
    Ok(lock)
}

/// [`try_moving_lock`] for a start, which other starts of it may share.
pub(crate) fn try_starting_lock(id: &str) -> anyhow::Result<Option<MovingLock>> {
    let dir = link_files::layout::Hidden::Moving.path();
    try_lock_as(&dir, id, std::fs::File::try_lock_shared)
}

/// [`try_moving_lock`] of `<dir>/<id>.lock`: a whole team's move's, by
/// its team's ID, in its own folder.
pub(crate) fn try_lock_in(dir: &std::path::Path, id: &str) -> anyhow::Result<Option<MovingLock>> {
    try_lock_as(dir, id, std::fs::File::try_lock)
}

fn try_lock_as(
    dir: &std::path::Path,
    id: &str,
    held: fn(&std::fs::File) -> Result<(), std::fs::TryLockError>,
) -> anyhow::Result<Option<MovingLock>> {
    std::os::unix::fs::DirBuilderExt::mode(std::fs::DirBuilder::new().recursive(true), 0o700)
        .create(dir)?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(format!("{id}.lock")))?;
    match held(&lock) {
        Ok(()) => Ok(Some(MovingLock(lock))),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(err)) => Err(err.into()),
    }
}

/// A move's lock, let go of by name as it ends, never only closed: a
/// lock is its open file's, which a child this process forks shares
/// until it runs its program (the file is close-on-exec, so no longer),
/// and a closed one could be held that while yet.
pub(crate) struct MovingLock(std::fs::File);

/// What a lock's file holds while the agent mustn't wake, as it's deleted
/// or migrated: a move that only copies it lets it answer.
const ASLEEP: &[u8] = b"asleep";

impl MovingLock {
    /// The agent doesn't wake while this is held.
    pub(crate) fn keep_asleep(self) -> anyhow::Result<Self> {
        std::os::unix::fs::FileExt::write_all_at(&self.0, ASLEEP, 0)
            .within("noting that it mustn't wake")?;
        Ok(self)
    }
}

/// Whether whatever holds agent `id`'s lock keeps it from waking
/// ([`MovingLock::keep_asleep`]).
pub(crate) fn kept_asleep(id: &str) -> anyhow::Result<bool> {
    let lock = link_files::layout::Hidden::Moving
        .path()
        .join(format!("{id}.lock"));
    Ok(std::fs::read(&lock).within(format!("reading {}", lock.display()))? == ASLEEP)
}

impl Drop for MovingLock {
    fn drop(&mut self) {
        link_format::Reported::reported(self.0.unlock(), "release the move's lock");
    }
}
