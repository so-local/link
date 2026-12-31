//! Writing an archive: a gzip-compressed tar file with `archive.toml`
//! first, then each folder's plain files and folders, in order, with no
//! owner, time or mode of this machine's, so the same state writes the
//! same archive anywhere.

use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use anyhow::{Context, bail, ensure};
use link_files::nofollow::{Dir, Kind, Stat};

use crate::{Replaced, limits};

/// An archive being written.
pub struct Writer<W: Write> {
    builder: tar::Builder<flate2::write::GzEncoder<W>>,
    entries: u64,
    bytes: u64,
    /// The files written from what goes in their place.
    carried: std::collections::BTreeSet<std::path::PathBuf>,
    /// Each file written, by its path in the archive.
    files: Vec<String>,
    /// What was here and left out.
    left: std::collections::BTreeSet<std::path::PathBuf>,
}

/// The mode of each file and folder written: no machine's own.
const FILE_MODE: u32 = 0o644;
const DIR_MODE: u32 = 0o755;

impl<W: Write> Writer<W> {
    pub fn new(out: W) -> Self {
        let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(
            out,
            flate2::Compression::default(),
        ));
        builder.follow_symlinks(false);
        Self {
            builder,
            entries: 0,
            bytes: 0,
            carried: Default::default(),
            files: Vec::new(),
            left: Default::default(),
        }
    }

    /// Each file written so far, by its path in the archive.
    pub(crate) fn files(&self) -> &[String] {
        &self.files
    }

    /// Refuses a path of `asked` to leave out that was never come to,
    /// itself or a folder above it: a disk may find a name the walk
    /// spells otherwise, and what's listed as left out must be.
    pub(crate) fn ensure_left_out(&self, asked: &[std::path::PathBuf]) -> anyhow::Result<()> {
        for path in asked {
            ensure!(
                path.ancestors().any(|above| self.left.contains(above)),
                "{} couldn't be left out: give its name as the disk spells it",
                path.display()
            );
        }
        Ok(())
    }

    /// A file at `path` holding `bytes`.
    pub fn file(&mut self, path: &str, bytes: &[u8]) -> anyhow::Result<()> {
        self.files.push(path.to_string());
        let mut header = header(tar::EntryType::Regular, FILE_MODE, bytes.len() as u64);
        self.builder
            .append_data(&mut header, path, bytes)
            .with_context(|| format!("writing {path} into the archive"))
    }

    /// A folder at `path`.
    pub fn dir(&mut self, path: &str) -> anyhow::Result<()> {
        let mut header = header(tar::EntryType::Directory, DIR_MODE, 0);
        self.builder
            .append_data(&mut header, format!("{path}/"), std::io::empty())
            .with_context(|| format!("writing {path} into the archive"))
    }

    /// Folder `from` whole, at `at`: its plain files and folders, by name,
    /// each opened by its folder's handle, never through a link, so one
    /// swapped in while it's read isn't followed. A socket or a named pipe
    /// is left out, as it holds nothing. A link, a device, a file with a
    /// second name (a hard link) or anything else in it is refused,
    /// naming it, as is a path or a size the reader wouldn't admit.
    /// Returns the bytes of its files.
    pub fn tree(&mut self, at: &str, from: &Path) -> anyhow::Result<u64> {
        self.tree_replacing(at, from, &[])
    }

    /// [`Self::tree`], each file of `replaced` written from what goes in
    /// its place, read the same way, or left out: one the folder doesn't
    /// have is written where it would be, and one that can't go there (a
    /// folder is at its path, or a pipe) is refused, naming it.
    pub fn tree_replacing(
        &mut self,
        at: &str,
        from: &Path,
        replaced: &[Replaced],
    ) -> anyhow::Result<u64> {
        let dir = Dir::open_unlinked(from)
            .with_context(|| format!("reading {}, which must be a folder", from.display()))?;
        let bytes = self.tree_in(at, Some(&dir), from, replaced)?;
        for r in replaced.iter().filter(|r| r.with.is_some()) {
            ensure!(
                !r.file.starts_with(from) || self.carried.contains(&r.file),
                "{} can't be carried: what's at that path isn't a file, or isn't in a folder. Move \
                 it out, then export again",
                r.file.display()
            );
        }
        Ok(bytes)
    }

    fn tree_in(
        &mut self,
        at: &str,
        dir: Option<&Dir>,
        shown: &Path,
        replaced: &[Replaced],
    ) -> anyhow::Result<u64> {
        self.entry(at)?;
        self.dir(at)?;
        let mut bytes = 0;
        let mut names: std::collections::BTreeSet<std::ffi::OsString> = match dir {
            Some(dir) => dir
                .names()
                .with_context(|| format!("reading {}", shown.display()))?
                .into_iter()
                .collect(),
            None => Default::default(),
        };
        let own = names.clone();
        // What's carried where the thing has nothing.
        for r in replaced.iter().filter(|r| r.with.is_some()) {
            if let Some(name) = r
                .file
                .strip_prefix(shown)
                .ok()
                .and_then(|p| p.iter().next())
            {
                names.insert(name.into());
            }
        }
        for name in names {
            let path = shown.join(&name);
            let Some(text) = name.to_str() else {
                bail!(
                    "{} has a name that isn't UTF-8, which an archive can't carry",
                    path.display()
                );
            };
            let swap = replaced.iter().find(|r| r.file == path);
            let dir = dir.filter(|_| own.contains(&name));
            let Some(dir) = dir else {
                let child = format!("{at}/{text}");
                self.entry(&child)
                    .with_context(|| format!("{} can't be carried", path.display()))?;
                bytes += match swap.and_then(|r| r.with.as_deref()) {
                    Some(with) => {
                        let file = open_unlinked_file(with)
                            .with_context(|| format!("reading {}", with.display()))?;
                        self.carried.insert(path.clone());
                        self.plain(&child, file, with)?
                    }
                    None => self.tree_in(&child, None, &path, replaced)?,
                };
                continue;
            };
            if swap.is_some_and(|r| r.with.is_none()) {
                self.left.insert(path.clone());
            }
            let stat = dir.stat(&name)?;
            if meeting_point(&stat) {
                continue;
            }
            let kind = stat.kind;
            if swap.is_some_and(|r| r.with.is_none()) {
                // A folder left out may have others carried in its place.
                let carries = |r: &Replaced| r.with.is_some() && r.file.starts_with(&path);
                if kind == Kind::Folder && replaced.iter().any(carries) {
                    bytes += self.tree_in(&format!("{at}/{text}"), None, &path, replaced)?;
                }
                continue;
            }
            let child = format!("{at}/{text}");
            self.entry(&child)
                .with_context(|| format!("{} can't be carried", path.display()))?;
            match kind {
                Kind::Folder => {
                    let folder = dir
                        .folder(&name)
                        .with_context(|| format!("reading {}", path.display()))?;
                    bytes += self.tree_in(&child, Some(&folder), &path, replaced)?;
                }
                Kind::File => {
                    let (file, read) = match swap.and_then(|r| r.with.as_deref()) {
                        Some(with) => {
                            self.carried.insert(path.clone());
                            (open_unlinked_file(with), with)
                        }
                        None => (dir.open_entry(&name), path.as_path()),
                    };
                    let file = file.with_context(|| format!("reading {}", read.display()))?;
                    bytes += self.plain(&child, file, read)?;
                }
                Kind::Link | Kind::Other => bail!(
                    "{} is a link or a device, which an archive doesn't carry: move it out, then \
                     export again",
                    path.display()
                ),
            }
        }
        Ok(bytes)
    }

    /// Thing file `from`, at `at`: the one file a thing is where its kind
    /// keeps it as one, or what `replaced` carries in its place, never
    /// read through a link. Returns its bytes.
    pub fn file_replacing(
        &mut self,
        at: &str,
        from: &Path,
        replaced: &[Replaced],
    ) -> anyhow::Result<u64> {
        self.entry(at)?;
        let read = replaced
            .iter()
            .find(|r| r.file == from)
            .and_then(|r| r.with.as_deref())
            .unwrap_or(from);
        let file =
            open_unlinked_file(read).with_context(|| format!("reading {}", read.display()))?;
        self.plain(at, file, read)
    }

    /// Plain file `file`, read from `shown`, at `child`: refused when it
    /// has a second name (a hard link) or isn't a plain file, or past
    /// the archive's size. Returns its bytes.
    fn plain(&mut self, child: &str, file: std::fs::File, shown: &Path) -> anyhow::Result<u64> {
        let meta = file.metadata()?;
        if !meta.is_file() || meta.nlink() > 1 {
            bail!(
                "{} is a file with another name too (a hard link), or not a plain file, which an \
                 archive doesn't carry: copy it, then export again",
                shown.display()
            );
        }
        let size = meta.len();
        self.files.push(child.to_string());
        self.bytes = self.bytes.saturating_add(size);
        ensure!(
            self.bytes <= limits().max_bytes,
            "it holds more than {} bytes, the most an archive may",
            limits().max_bytes
        );
        let mut header = header(tar::EntryType::Regular, FILE_MODE, size);
        self.builder
            .append_data(&mut header, child, file.take(size))
            .with_context(|| format!("writing {} into the archive", shown.display()))?;
        Ok(size)
    }

    /// One more entry at `path`, as the reader would admit it.
    fn entry(&mut self, path: &str) -> anyhow::Result<()> {
        crate::reading::check_path(path)?;
        self.entries += 1;
        ensure!(
            self.entries < limits().max_entries,
            "it holds more than {} entries, the most an archive may",
            limits().max_entries
        );
        Ok(())
    }

    /// The archive, written whole.
    pub fn finish(self) -> anyhow::Result<W> {
        let gz = self.builder.into_inner().context("finishing the archive")?;
        gz.finish().context("finishing the archive")
    }
}

/// The file at `path`, never through a link.
pub(crate) fn open_unlinked_file(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
}

fn header(kind: tar::EntryType, mode: u32, size: u64) -> tar::Header {
    let mut header = tar::Header::new_gnu();
    header.set_entry_type(kind);
    header.set_mode(mode);
    header.set_size(size);
    header.set_mtime(0);
    header.set_uid(0);
    header.set_gid(0);
    header
}

/// Whether `stat` is a socket or a named pipe: where a running program is
/// reached, as a harness's store is, which holds nothing to carry and is
/// made again when the program starts.
#[allow(
    clippy::unnecessary_cast,
    reason = "mode_t is u32 on Linux and u16 on macOS: a cast that's a no-op on one widens on the other"
)]
pub(crate) fn meeting_point(stat: &Stat) -> bool {
    let kind = stat.mode & libc::S_IFMT as u32;
    kind == libc::S_IFSOCK as u32 || kind == libc::S_IFIFO as u32
}
