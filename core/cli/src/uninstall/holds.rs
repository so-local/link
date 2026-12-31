//! Whether what a part keeps is anything a person could miss.
use std::path::Path;

use super::Kept;

impl Kept {
    /// Whether `part` holds anything a person could miss: a file or a key,
    /// not folders alone.
    pub(super) fn holds(&self, part: usize) -> bool {
        self.paths(part).iter().any(|path| holds_a_file(path))
            || !self.keys(part).is_empty()
            || !self.parts[part].held.is_empty()
    }
}

/// Whether `path` is a file or link, or a folder with one somewhere in
/// it. One that can't be read counts, so it's asked about.
pub(super) fn holds_a_file(path: &Path) -> bool {
    match path.symlink_metadata() {
        Ok(found) if found.is_dir() => match std::fs::read_dir(path) {
            Ok(entries) => entries
                .into_iter()
                .any(|entry| entry.map_or(true, |entry| holds_a_file(&entry.path()))),
            Err(_) => true, // errors: unread, so asked about
        },
        _ => true,
    }
}
