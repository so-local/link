//! A conversation's files: what its log is named, and erasing it.

use std::ffi::{OsStr, OsString};

use super::{Archive, Log, SETTINGS};

impl Archive {
    /// Erases `thread`'s log, and each damaged copy of it.
    pub fn erase(&self, thread: &str) -> anyhow::Result<()> {
        let conversation = self.made(thread)?;
        {
            let log = &mut crate::harness::lock(&conversation.log);
            let name = log_name(thread);
            let mut damaged = name.clone();
            damaged.push(&SETTINGS.damaged);
            for found in self.dir.names()? {
                let copy = found
                    .as_encoded_bytes()
                    .starts_with(damaged.as_encoded_bytes());
                if found == name || copy {
                    self.dir.remove_file(&found)?;
                }
            }
            self.dir.sync_all()?;
            conversation.stands(log, Log::Absent);
        }
        crate::harness::lock(&self.conversations).remove(thread);
        crate::harness::lock(&self.turns).remove(thread);
        self.let_go();
        Ok(())
    }
}

/// A thread's name may hold what a file's can't: its log is named by its SHA-256.
pub(super) fn log_name(thread: &str) -> OsString {
    format!(
        "{}.{}",
        link_digest::sha256(thread.as_bytes()),
        SETTINGS.extension
    )
    .into()
}

/// Whether `name` is one the hub gives a log: a digest, then the extension.
pub(super) fn is_log(name: &OsStr) -> bool {
    (name.to_str().and_then(|name| name.split_once('.'))).is_some_and(|(digest, extension)| {
        extension == SETTINGS.extension
            && digest.len() == 64
            && (digest.bytes()).all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}
