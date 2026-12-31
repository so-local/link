//! A hidden file saved again while a sandbox runs, as an editor does: the
//! probe says it's up, this puts another file in its place, and the probe
//! looks whether that one is hidden too.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use crate::constants::SAVED_LOOKS;

/// Whether this can be tried, and why it may show: what a machine's policy
/// refuses, Link can't do there.
pub(super) const GAP: &str = "this machine can't cover a file again once it's replaced, which needs \
                              Linux 5.12 and a policy that allows it. Hide the folder that holds \
                              it, and don't replace that while a sandbox runs";

/// A file to hide, in the folder `folder`.
pub(super) fn file(folder: &Path, tag: u32) -> PathBuf {
    folder.join(format!("lnk-check-{tag}-saved"))
}

/// What puts another file at `file`, on a thread, until it's dropped.
pub(super) struct Saving {
    file: PathBuf,
    stop: Option<mpsc::Sender<()>>,
    saves: Option<std::thread::JoinHandle<std::io::Result<()>>>,
}

fn beside(file: &Path, what: &str) -> PathBuf {
    file.with_extension(what)
}

impl Saving {
    /// Makes `file`, holding `text`, and saves it again once `.up` is beside
    /// it, then says so with `.done`.
    pub(super) fn begin(file: &Path, text: &str) -> std::io::Result<Self> {
        let (stop, stopped) = mpsc::channel::<()>();
        let (at, text) = (file.to_path_buf(), text.to_string());
        link_files::write_private(file, text.as_bytes()).map_err(std::io::Error::other)?;
        let saves = std::thread::spawn(move || {
            while beside(&at, "up").symlink_metadata().is_err() {
                let wait = Duration::from_millis(SAVED_LOOKS);
                if stopped.recv_timeout(wait) != Err(mpsc::RecvTimeoutError::Timeout) {
                    return Ok(());
                }
            }
            let new = beside(&at, "new");
            link_files::write_private(&new, text.as_bytes()).map_err(std::io::Error::other)?;
            std::fs::rename(&new, &at)?;
            link_files::write_private(&beside(&at, "done"), b"").map_err(std::io::Error::other)
        });
        Ok(Self {
            file: file.to_path_buf(),
            stop: Some(stop),
            saves: Some(saves),
        })
    }
}

impl Drop for Saving {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(Ok(saved)) = self.saves.take().map(std::thread::JoinHandle::join) {
            link_format::Reported::reported(saved, "save the check's file again");
        }
        let all = ["up", "new", "done"].map(|what| beside(&self.file, what));
        for path in all.iter().chain([&self.file]) {
            link_format::aside_unless_missing(path, std::fs::remove_file(path));
        }
    }
}
