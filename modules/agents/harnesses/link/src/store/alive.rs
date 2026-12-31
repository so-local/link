//! Whether the process a turn's lease names still lives: it holds a file
//! beside the lease locked for as long as the turn runs, which the kernel
//! lets go as it ends, however it does. A lease whose file nobody holds is
//! a crashed turn's at once, never after its lapse. One with no such file
//! (it couldn't be made) lapses by its last renewal alone.

use super::*;

/// The start of the locked file's name, before its lease's holder.
const LIVE: &str = "turn.live.";

/// The locked file's name for `holder`: none for one that names no file.
fn live(holder: &str) -> Option<String> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
    (!holder.is_empty() && holder.bytes().all(plain)).then(|| format!("{LIVE}{holder}"))
}

impl Files {
    fn lives(&self) -> std::sync::MutexGuard<'_, BTreeMap<PathBuf, std::fs::File>> {
        self.lives.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Holds `holder`'s file in `folder` locked until [`Self::over`], or
    /// this process ends: before its lease is written, so no lease is seen
    /// whose file isn't held.
    pub(super) fn live(&self, folder: &Held, holder: &str) {
        let Some(name) = live(holder) else { return };
        let at = folder.at(&name);
        if self.lives().contains_key(&at) {
            return;
        }
        let held = folder
            .open(&name, libc::O_RDWR | libc::O_CREAT | libc::O_CLOEXEC, 0o600)
            .and_then(|file| file.try_lock().map_err(std::io::Error::from).map(|()| file));
        match held {
            Ok(file) => drop(self.lives().insert(at, file)),
            Err(err) => {
                // Its lease is judged by its renewals alone.
                link_format::aside_failed("hold the turn's file", &err);
                link_format::aside_unless_missing(&at, folder.remove(&name));
            }
        }
    }

    /// Lets `holder`'s file in `folder` go, and removes it.
    pub(super) fn over(&self, folder: &Held, holder: &str) {
        let Some(name) = live(holder) else { return };
        let at = folder.at(&name);
        link_format::aside_unless_missing(&at, folder.remove(&name));
        self.lives().remove(&at);
    }

    /// Whether the process `lease` names is gone: its file is there, and
    /// nobody holds it.
    pub(super) fn died(&self, folder: &Held, lease: &Lease) -> bool {
        let Some(name) = live(&lease.holder) else {
            return false;
        };
        if self.lives().contains_key(&folder.at(&name)) {
            return false;
        }
        // Shared, so two that look at once never take each other for it.
        folder
            .open(&name, libc::O_RDONLY | libc::O_CLOEXEC, 0)
            .is_ok_and(|file| file.try_lock_shared().is_ok())
    }
}
