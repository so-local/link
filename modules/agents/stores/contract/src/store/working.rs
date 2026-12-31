//! Whether a driver is at work in an agent's folder. A driver goes on with
//! the call it has when what runs it is killed, so an agent that stopped
//! may be written to for as long as a call takes.

use super::*;
use std::os::fd::AsRawFd;

/// Held while a call is answered in folder `dir`, by the driver itself and
/// by the bridge that has it waiting: none where there's no such folder,
/// so nothing kept in it.
pub(super) fn working(dir: &Path) -> anyhow::Result<Option<std::fs::File>> {
    let Some(folder) = opened(dir)? else {
        return Ok(None);
    };
    link_files::nofollow::lock_fd(folder.as_raw_fd(), libc::LOCK_SH)
        .with_context(|| format!("holding {}", dir.display()))?;
    Ok(Some(folder))
}

fn opened(dir: &Path) -> anyhow::Result<Option<std::fs::File>> {
    match std::fs::File::open(dir) {
        Ok(folder) => Ok(Some(folder)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).with_context(|| format!("opening {}", dir.display())),
    }
}

/// Waits until no call is being answered in folder `dir`, which nothing
/// makes more of by now: an error once `within` has passed.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a lock, which has no wait with an end"
)]
pub fn settled(dir: &Path, within: Duration) -> anyhow::Result<()> {
    let Some(folder) = opened(dir)? else {
        return Ok(());
    };
    let started = std::time::Instant::now();
    while !link_files::fs::try_lock(&folder)
        .with_context(|| format!("holding {}", dir.display()))?
    {
        anyhow::ensure!(
            started.elapsed() < within,
            "something is still at work in {}",
            dir.display()
        );
        std::thread::sleep(SETTLED_EVERY);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Calls are answered side by side, and a wait for them ends only
    /// once each has.
    #[test]
    fn a_wait_lasts_as_long_as_a_call() {
        let dir = link_test_kit::TempDir::new("store-working");
        let first = working(&dir).unwrap();
        let second = working(&dir).unwrap();
        assert!(settled(&dir, Duration::ZERO).is_err());
        drop(first);
        assert!(settled(&dir, Duration::ZERO).is_err());
        drop(second);
        settled(&dir, Duration::ZERO).unwrap();
        assert!(working(&dir.join("none")).unwrap().is_none());
        settled(&dir.join("none"), Duration::ZERO).unwrap();
    }
}
