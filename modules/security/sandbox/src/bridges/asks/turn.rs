//! The line the questions of a sandbox's conversation wait in.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

/// A turn to ask: one question of a sandbox's conversation waits at a time.
/// Another conversation's is asked meanwhile, since the person at that one
/// sees nothing of this.
pub(super) struct Turn {
    /// The lock's file, removed as the turn ends: most runs have a name of
    /// their own, and each would leave one.
    lock: PathBuf,
    // Let go of in this order.
    _machine: std::fs::File,
    _here: tokio::sync::OwnedMutexGuard<()>,
}

impl Drop for Turn {
    fn drop(&mut self) {
        // While it's held, so whoever opened it before finds another there
        // ([`is_at`]), or none, and tries again.
        link_format::aside_unless_missing(&self.lock, std::fs::remove_file(&self.lock));
    }
}

/// Whether `held` is the file at `path` still.
fn is_at(held: &std::fs::File, path: &Path) -> anyhow::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let held = held.metadata()?;
    match std::fs::symlink_metadata(path) {
        Ok(there) => Ok((there.dev(), there.ino()) == (held.dev(), held.ino())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err.into()),
    }
}

/// The lines this process's calls wait in, each while one does.
static LINES: Mutex<BTreeMap<PathBuf, Weak<tokio::sync::Mutex<()>>>> = Mutex::new(BTreeMap::new());

/// What the lock of `sandbox`'s `conversation` is of, in the store at `dir`.
/// Calls that name no conversation share one.
pub(super) fn file(
    dir: &Path,
    sandbox: &str,
    conversation: Option<&str>,
) -> anyhow::Result<PathBuf> {
    // Source-scoped serialization, independent of the engine transaction lock.
    let source = serde_json::to_vec(&(sandbox, conversation))?;
    let name = format!("source-{}", link_digest::sha256(&source));
    Ok(super::approvals(dir)?.join(name))
}

impl Turn {
    /// The next turn of `sandbox`'s `conversation` in the store at `dir`: in the order they came
    /// among this process's calls, then between it and any other. A call
    /// waits for it on no thread, so however many do, none holds up
    /// another agent's.
    pub(super) async fn of(
        dir: &Path,
        sandbox: &str,
        conversation: Option<&str>,
    ) -> anyhow::Result<Self> {
        let path = file(dir, sandbox, conversation)?;
        let line = {
            let mut lines = LINES.lock().unwrap_or_else(|e| e.into_inner());
            lines.retain(|_, line| line.strong_count() > 0);
            match lines.get(&path).and_then(Weak::upgrade) {
                Some(line) => line,
                None => {
                    let line = Arc::default();
                    lines.insert(path.clone(), Arc::downgrade(&line));
                    line
                }
            }
        };
        let here = line.lock_owned().await;
        loop {
            if let Some(machine) = link_files::try_lock_of(&path)? {
                let lock = link_files::lock_path(&path)?;
                if !is_at(&machine, &lock)? {
                    // Its last holder removed it as this opened it.
                    continue;
                }
                return Ok(Self {
                    lock,
                    _machine: machine,
                    _here: here,
                });
            }
            #[expect(
                clippy::disallowed_methods,
                reason = "another process's lock tells nobody"
            )]
            tokio::time::sleep(super::POLL).await;
        }
    }
}
