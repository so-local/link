//! A file a message brings, saved in the agent's `work` folder. It's a
//! stranger's data: its name keeps only letters, digits, `.`, `-` and `_`
//! after a random start, so it never leaves the folder, overwrites
//! anything or passes for a file a tool runs, and no link is followed.
//! It's written under a `.part-` name, locked while it is, and takes its
//! own once whole. Nothing is saved that would leave the disk short of
//! [`DISK_RESERVE`](crate::constants::DISK_RESERVE).

use std::ffi::OsStr;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use link_files::nofollow::Dir;

use crate::constants::SAVED_NAME_MAX;

/// The folder of the agent's files folder that's its own to work in, and
/// the one in it where a chat's files are saved.
const WORK: &str = "work";
const RECEIVED: &str = "received";

/// What the name of a file still being written starts with. A sender's
/// never starts with `.` ([`safe_name`]).
const PART: &str = ".part-";

/// Where a connection writes a file as it downloads it, held to the most
/// it may be.
pub struct Download {
    to: To,
    most: u64,
    wrote: u64,
    /// The folder a file is written in, and the bytes of its disk that
    /// stay free.
    keeps: Option<(PathBuf, u64)>,
}

enum To {
    Memory(Vec<u8>),
    File(std::fs::File),
}

/// A download past the most its file may be.
#[derive(Debug)]
pub struct TooLarge;

/// Why a platform gave no file, in words for its sender.
#[derive(Debug)]
pub struct NoFile(pub String);

/// The disk has no room for a file beside what it keeps free.
#[derive(Debug)]
pub struct Full;

impl std::fmt::Display for Full {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the disk is short of room")
    }
}

impl std::error::Error for Full {}

impl std::fmt::Display for TooLarge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("it's larger than a file may be here")
    }
}

impl std::fmt::Display for NoFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TooLarge {}
impl std::error::Error for NoFile {}

impl Download {
    /// One held in memory, at most `most` bytes.
    pub fn memory(most: u64) -> Self {
        Self {
            to: To::Memory(Vec::new()),
            most,
            wrote: 0,
            keeps: None,
        }
    }

    /// The most bytes it takes.
    pub fn most(&self) -> u64 {
        self.most
    }

    /// The next bytes of the file.
    pub fn write(&mut self, chunk: &[u8]) -> anyhow::Result<()> {
        self.wrote += chunk.len() as u64;
        if self.wrote > self.most {
            return Err(TooLarge.into());
        }
        if let Some((folder, keeps)) = &self.keeps {
            room(folder, *keeps, chunk.len() as u64)?;
        }
        match &mut self.to {
            To::Memory(bytes) => bytes.extend_from_slice(chunk),
            To::File(file) => file.write_all(chunk)?,
        }
        Ok(())
    }

    /// How many bytes were written.
    pub(super) fn wrote(&self) -> u64 {
        self.wrote
    }

    /// What was written to memory; none for one written to a file.
    pub(super) fn into_memory(self) -> Option<Vec<u8>> {
        match self.to {
            To::Memory(bytes) => Some(bytes),
            To::File(_) => None,
        }
    }
}

/// Fails with [`Full`] where `bytes` more in `folder` would leave its
/// disk less than `keeps` free.
fn room(folder: &Path, keeps: u64, bytes: u64) -> anyhow::Result<()> {
    let free = link_files::fs::free_bytes(folder)?;
    match free >= keeps.saturating_add(bytes) {
        true => Ok(()),
        false => Err(Full.into()),
    }
}

/// A file being saved, or saved. Dropped before it's whole, it's removed.
pub(super) struct Saving {
    folder: Dir,
    name: String,
    whole: bool,
    /// Its full path once whole, as the agent is told it.
    pub path: PathBuf,
}

impl Saving {
    /// A new file for one called `name`, of media type `media`, in
    /// `files`' `work` folder, and the download that fills it, at most
    /// `most` bytes, leaving the disk `keeps` free. `size` is its size,
    /// when its connection says.
    pub fn new(
        files: &Path,
        name: Option<&str>,
        media: &str,
        size: Option<u64>,
        most: u64,
        keeps: u64,
    ) -> anyhow::Result<(Self, Download)> {
        room(files, keeps, size.unwrap_or(0))?;
        let folder = Dir::open(files)?
            .create_folder(OsStr::new(WORK), 0o700)?
            .create_folder(OsStr::new(RECEIVED), 0o700)?;
        let token = link_files::random_token()?;
        let name = format!(
            "{}-{}",
            &token[..8],
            safe_name(name.unwrap_or(&unnamed(media)))
        );
        let part = format!("{PART}{name}");
        let file = folder.create_new(OsStr::new(&part), 0o600)?;
        file.try_lock()?;
        let received = files.join(WORK).join(RECEIVED);
        let download = Download {
            to: To::File(file),
            most,
            wrote: 0,
            keeps: Some((received.clone(), keeps)),
        };
        let path = received.join(&name);
        let saving = Self {
            folder,
            name,
            whole: false,
            path,
        };
        Ok((saving, download))
    }

    /// Gives it its name, now that it's whole.
    pub fn keep(&mut self) -> io::Result<()> {
        let part = format!("{PART}{}", self.name);
        self.folder
            .rename_new_to(OsStr::new(&part), &self.folder, OsStr::new(&self.name))?;
        self.whole = true;
        Ok(())
    }

    /// Its bytes, read back, at most `most`.
    pub fn read(&self, most: u64) -> io::Result<Vec<u8>> {
        self.folder.read(OsStr::new(&self.name), most)
    }
}

impl Drop for Saving {
    fn drop(&mut self) {
        if self.whole {
            return;
        }
        let part = format!("{PART}{}", self.name);
        if let Err(err) = self.folder.remove_file(OsStr::new(&part))
            && err.kind() != io::ErrorKind::NotFound
        {
            super::warn(&format!("Removing {}: {err}", self.path.display()));
        }
    }
}

/// Removes what a bridge that ended mid-download left in `files`: each
/// `.part-` file that no download holds locked.
pub(super) fn clear_leftovers(files: &Path) -> io::Result<()> {
    let received = Dir::open(files)
        .and_then(|files| files.folder(OsStr::new(WORK)))
        .and_then(|work| work.folder(OsStr::new(RECEIVED)));
    let folder = match received {
        Ok(folder) => folder,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    for name in folder.names()? {
        if !name.as_encoded_bytes().starts_with(PART.as_bytes()) {
            continue;
        }
        if let Err(err) = clear(&folder, &name) {
            super::warn(&format!("Clearing {}: {err}", name.display()));
        }
    }
    Ok(())
}

/// Removes the `.part-` file `name` of `folder`, unless a download holds
/// it.
fn clear(folder: &Dir, name: &OsStr) -> io::Result<()> {
    // Never waited on, where the agent put a pipe there.
    let flags = libc::O_RDONLY | libc::O_NONBLOCK;
    let file = folder.open_file(name, flags, 0)?;
    match file.try_lock() {
        Ok(()) => folder.remove_file(name),
        Err(std::fs::TryLockError::WouldBlock) => Ok(()),
        Err(std::fs::TryLockError::Error(err)) => Err(err),
    }
}

/// What a file that came with no name is called (`image.jpeg`).
fn unnamed(media: &str) -> String {
    match media.split_once('/') {
        Some((kind @ ("image" | "audio"), format)) => format!("{kind}.{format}"),
        _ => "file".into(),
    }
}

/// `name`, as its sender chose it, as the end of a file's name.
fn safe_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let safe: String = base
        .chars()
        .map(
            |c| match c.is_alphanumeric() || matches!(c, '.' | '-' | '_') {
                true => c,
                false => '-',
            },
        )
        .collect();
    // Its end is kept, which says what it is.
    let skip = safe.chars().count().saturating_sub(SAVED_NAME_MAX);
    let mut safe: String = safe.chars().skip(skip).collect();
    // A file's name holds 255 bytes.
    while safe.len() > 200 {
        safe.remove(0);
    }
    let safe = safe.trim_start_matches(['.', '-']);
    match safe {
        "" => "file".into(),
        safe => safe.into(),
    }
}

/// The file at `path` a connection sends, open, with its name and size.
pub fn outgoing(path: &Path) -> io::Result<(std::fs::File, String, u64)> {
    let file = std::fs::File::open(path)?;
    let bytes = file.metadata()?.len();
    let name = path.file_name().unwrap_or_default();
    Ok((file, name.to_string_lossy().into_owned(), bytes))
}

/// `bytes` as a person reads it.
pub(super) fn about(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{} KB", bytes >> 10),
        _ => format!("{} MB", bytes >> 20),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bridge clears what one that was killed left half saved, and
    /// nothing a download still writes.
    #[test]
    fn only_a_part_nothing_writes_is_cleared() {
        let files = link_test_kit::TempDir::new("leftovers");
        clear_leftovers(&files).unwrap();
        let (mut saving, mut into) = Saving::new(&files, Some("a"), "x", None, 9, 0).unwrap();
        let received = files.join("work/received");
        std::fs::write(received.join(".part-killed"), "half").unwrap();
        // One it can't open, put there by the agent, stops no other.
        for at in ['a', 'z'] {
            std::os::unix::fs::symlink("/", received.join(format!(".part-{at}"))).unwrap();
        }
        std::fs::write(received.join(".part-other"), "half").unwrap();
        clear_leftovers(&files).unwrap();
        assert_eq!(std::fs::read_dir(&received).unwrap().count(), 3);
        into.write(b"whole").unwrap();
        saving.keep().unwrap();
        drop(saving);
        clear_leftovers(&files).unwrap();
        assert_eq!(std::fs::read_dir(&received).unwrap().count(), 3);
    }
}
