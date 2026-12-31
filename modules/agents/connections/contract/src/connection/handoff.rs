//! What a message waits for while `lnk agent harness set` takes an agent
//! from one harness to another: first until what the old one holds is
//! whole ([`leaving`]), then until the new one took it in ([`arriving`]).

use link_format::WithinExt;
use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Where `lnk agent harness set` marks that conversations from elsewhere are on
/// their way into agent `agent`'s new harness
/// (`~/.lnk/safe/agents/<agent>/arriving`): a message waits while it's there
/// ([`after_switch`]), so it lands after them, in the thread they hold.
pub fn arriving(agent: &str) -> PathBuf {
    link_files::layout::Hidden::Agents
        .path()
        .join(agent)
        .join("arriving")
}

/// Held while a switch takes an agent off the harness it had: a message to
/// it waits, so none reaches that harness after what it holds was read. A
/// lock, so it's let go however the switch ends, killed too.
pub struct Leaving {
    _lock: File,
}

/// Where [`Leaving`] of agent `agent` is locked, in the runtime folder.
fn leaving_lock(agent: &str) -> anyhow::Result<PathBuf> {
    let folder = link_files::layout::Hidden::Agents.try_path()?;
    link_files::lock_path(&folder.join(agent).join("leaving"))
}

/// Has messages to agent `agent` wait from here on, until it's dropped:
/// refused while another switch has them wait.
pub fn leaving(agent: &str) -> anyhow::Result<Leaving> {
    held(&leaving_lock(agent)?, crate::constants::LEAVING)
}

/// The lock at `path`, opened, made where it isn't there yet.
fn opened(path: &Path) -> anyhow::Result<File> {
    if let Some(dir) = path.parent() {
        link_files::create_private_dir(dir)?;
    }
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .within(format!("opening {}", path.display()))
}

/// [`leaving`] by the lock at `path`, once the messages already on their
/// way are the harness's ([`Delivering`]), waited for `most` at most.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a lock other processes let go of, which nothing announces"
)]
fn held(path: &Path, most: Duration) -> anyhow::Result<Leaving> {
    let lock = opened(path)?;
    let started = std::time::Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(Leaving { _lock: lock }),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(err)) => {
                return Err(err).within(format!("locking {}", path.display()));
            }
        }
        // Shared by messages alone, or another switch's.
        anyhow::ensure!(
            shared(&opened(path)?, path)?,
            "another switch of its harness is under way: try again once it ends"
        );
        anyhow::ensure!(
            started.elapsed() < most,
            "a message is still on its way to its harness: try again in a moment"
        );
        std::thread::sleep(crate::constants::LEAVING_LOOK);
    }
}

/// Whether `lock`, at `path`, is now shared with every message on its way:
/// not while a switch holds it.
fn shared(lock: &File, path: &Path) -> anyhow::Result<bool> {
    match lock.try_lock_shared() {
        Ok(()) => Ok(true),
        Err(TryLockError::WouldBlock) => Ok(false),
        Err(TryLockError::Error(err)) => Err(err).within(format!("locking {}", path.display())),
    }
}

/// Held by a message until it's handed to the harness, so a switch reads
/// what that harness holds only after.
pub(crate) struct Delivering {
    _lock: File,
}

/// Waits while a switch takes agent `agent` to another harness: until it
/// left the old one, then until its conversations are in the new one, at
/// most [`crate::constants::ARRIVING`] each. Past that, or where a mark
/// can't be read, its delivery is refused, saying what lets it go.
pub(crate) async fn after_switch(agent: &str) -> anyhow::Result<Delivering> {
    let (lock, mark) = (leaving_lock(agent)?, arriving(agent));
    loop {
        let delivering = while_leaving(&lock, crate::constants::ARRIVING).await?;
        if !marked(&mark)? {
            return Ok(delivering);
        }
        // Not held meanwhile: another switch may be what ends it.
        drop(delivering);
        while_marked(&mark, agent).await?;
    }
}

/// Waits while a switch holds the lock at `path`, `most` at most.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a lock another process lets go of, which nothing announces"
)]
async fn while_leaving(path: &Path, most: Duration) -> anyhow::Result<Delivering> {
    let lock = opened(path)?;
    let started = tokio::time::Instant::now();
    while !shared(&lock, path)? {
        anyhow::ensure!(
            started.elapsed() < most,
            "a switch of the agent's harness is still under way: send it again once that ends"
        );
        tokio::time::sleep(crate::constants::ARRIVING_LOOK).await;
    }
    Ok(Delivering { _lock: lock })
}

/// Whether anything is at `mark`.
fn marked(mark: &Path) -> anyhow::Result<bool> {
    match std::fs::symlink_metadata(mark) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err).within(format!("reading {}", mark.display())),
    }
}

/// Waits while `mark`, of agent `agent`, is there and younger than
/// [`crate::constants::ARRIVING`].
#[expect(
    clippy::disallowed_methods,
    reason = "polls a mark another process removes, which nothing announces"
)]
async fn while_marked(mark: &Path, agent: &str) -> anyhow::Result<()> {
    let started = tokio::time::Instant::now();
    loop {
        let meta = match std::fs::symlink_metadata(mark) {
            Ok(meta) => meta,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        anyhow::ensure!(
            meta.is_file(),
            "conversation handoff marker is not a regular file"
        );
        let made = meta.modified()?;
        if made.elapsed().unwrap_or_default() >= crate::constants::ARRIVING
            || started.elapsed() >= crate::constants::ARRIVING
        {
            return Err(link_format::refused(anyhow::anyhow!(
                "a switch of the agent's harness didn't finish, so messages to it are refused; \
                 nothing of its conversations is lost, and switching again takes them in: \
                 lnk agent harness set <harness> --agent {agent}"
            )));
        }
        tokio::time::sleep(crate::constants::ARRIVING_LOOK).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A message waits while conversations are arriving, goes once
    /// they're in, and never waits on a mark past the time they may take:
    /// then it's refused with the command that ends the switch.
    #[tokio::test]
    async fn a_message_waits_while_conversations_arrive() {
        let dir = link_test_kit::TempDir::new("arriving");
        let mark = dir.join("arriving");
        std::fs::write(&mark, b"").unwrap();
        let look = crate::constants::ARRIVING_LOOK * 2;
        let waits = tokio::time::timeout(look, while_marked(&mark, "main")).await;
        assert!(waits.is_err(), "it went while they were arriving");
        std::fs::remove_file(&mark).unwrap();
        while_marked(&mark, "main").await.unwrap();
        let old = std::time::SystemTime::now() - crate::constants::ARRIVING;
        File::create(&mark).unwrap().set_modified(old).unwrap();
        let refused = while_marked(&mark, "main").await.unwrap_err().to_string();
        assert!(
            refused.contains("lnk agent harness set <harness> --agent main"),
            "an expired handoff must never authorize an empty continuation: {refused}"
        );
    }

    /// A message waits while a switch leaves the old harness, one switch at
    /// a time, and goes once that switch lets go; a switch waits for one
    /// already on its way.
    #[tokio::test]
    async fn a_message_waits_while_a_switch_leaves_a_harness() {
        let dir = link_test_kit::TempDir::new("leaving");
        let path = dir.join("locks/leaving");
        let most = Duration::from_secs(60);
        let going = while_leaving(&path, most).await.unwrap();
        let early = held(&path, Duration::ZERO).err().unwrap().to_string();
        assert!(early.contains("a message is still on its way"), "{early}");
        drop(going);
        let switch = held(&path, most).unwrap();
        let look = crate::constants::ARRIVING_LOOK * 2;
        let waits = tokio::time::timeout(look, while_leaving(&path, most)).await;
        assert!(waits.is_err(), "it went to the harness being left");
        assert!(while_leaving(&path, Duration::ZERO).await.is_err());
        let second = held(&path, most).err().unwrap().to_string();
        assert!(second.contains("another switch"), "{second}");
        drop(switch);
        while_leaving(&path, most).await.unwrap();
    }
}
