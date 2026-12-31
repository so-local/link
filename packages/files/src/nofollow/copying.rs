//! A folder's contents copied into another, through both folders' handles.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
use std::{
    ffi::{OsStr, OsString},
    os::fd::AsRawFd,
};

use super::{DEEPEST, Dir, Kind};
#[cfg(target_os = "macos")]
use super::{c_name, check};

/// What's done with a link in what's copied ([`Dir::copy_into`]) or
/// unpacked: made again as the same link, left out, or refused, nothing
/// of it written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Links {
    Keep,
    LeaveOut,
    Refuse,
}

/// How [`Dir::copy_into`] copies.
pub struct Copying<'a> {
    /// Whether a path in what's copied is left out, unsaid (a skill's
    /// `.git`).
    pub skip: &'a dyn Fn(&Path) -> bool,
    pub links: Links,
    /// At most so many files, bytes and folders, and folders so deep,
    /// else an error; none, no limit but [`DEEPEST`] folders deep.
    pub limit: Option<Limit<'a>>,
    /// Folders made `0o700` and files `0o600`, the user's alone; else
    /// folders `0o755`, and files their permissions, but anyone's but
    /// the user's write, and the user's read and write. Each such file
    /// also keeps when it was last changed, which Python tells its
    /// compiled code by.
    pub private: bool,
}

impl Copying<'_> {
    /// Every file and folder, the user's alone, links as `links` says.
    pub fn private(links: Links) -> Copying<'static> {
        Copying {
            skip: &|_| false,
            links,
            limit: None,
            private: true,
        }
    }

    fn folder_mode(&self) -> u32 {
        match self.private {
            true => 0o700,
            false => 0o755,
        }
    }

    fn file_mode(&self, mode: u32) -> u32 {
        match self.private {
            true => 0o600,
            false => (mode & 0o755) | 0o600,
        }
    }
}

/// The most [`Dir::copy_into`] copies, and what's said of it past that
/// (`the skill`).
pub struct Limit<'a> {
    pub files: usize,
    pub bytes: u64,
    /// Folders in all, and how deep in it one may be: a tree very wide or
    /// very deep, of folders alone, costs a walk and handles all the same.
    pub folders: usize,
    pub depth: usize,
    pub what: &'a str,
}

/// What [`Dir::copy_into`] copied: so many files, bytes and folders, and what it
/// left out by its path in the copy (a link, a pipe).
#[derive(Debug, Default)]
pub struct Copied {
    pub files: usize,
    pub folders: usize,
    pub bytes: u64,
    pub left_out: Vec<PathBuf>,
}

impl Dir {
    /// What this folder holds, copied into folder `to`, as `copying`
    /// says: each name opened from its folder's handle and never through
    /// a link, on either side (one swapped in meanwhile is refused), and
    /// each file a copy of its own, never a hard link that a later write
    /// to either would change in both. On a Mac, a copy that isn't
    /// [`Copying::private`] shares its blocks on disk until one is written. Files and folders
    /// are copied, links as [`Copying::links`] says, anything else (a pipe, a device)
    /// left out. An error past [`Copying::limit`].
    pub fn copy_into(&self, to: &Dir, copying: &Copying) -> anyhow::Result<Copied> {
        use anyhow::Context;
        let mut copied = Copied::default();
        // Folders made and not yet filled: each reached again from the two
        // tops when its turn comes, so a deep tree holds no more handles
        // than a flat one.
        let mut waiting = vec![PathBuf::new()];
        while let Some(under) = waiting.pop() {
            let reading = || format!("opening {}", under.display());
            let from = self.below(&under).with_context(reading)?;
            let to = to.below(&under).with_context(reading)?;
            from.copy_folder(&to, &under, copying, &mut copied, &mut waiting)?;
        }
        Ok(copied)
    }

    /// [`Dir::copy_into`]'s one folder, `under` the tops: its files and
    /// links copied, its folders made and left `waiting`.
    fn copy_folder(
        &self,
        to: &Dir,
        under: &Path,
        copying: &Copying,
        copied: &mut Copied,
        waiting: &mut Vec<PathBuf>,
    ) -> anyhow::Result<()> {
        use anyhow::Context;
        use std::io::Read;
        use std::os::unix::fs::PermissionsExt;
        let names = self
            .names()
            .with_context(|| format!("reading {}", under.display()))?;
        for name in names {
            let inside = under.join(&name);
            if (copying.skip)(&inside) {
                continue;
            }
            let kind = self
                .kind(&name)
                .with_context(|| format!("reading {}", inside.display()))?;
            match kind {
                Kind::Folder => {
                    copied.folders += 1;
                    // However it's limited, never deeper than a walk goes.
                    anyhow::ensure!(
                        inside.components().count() <= DEEPEST,
                        "{} is more than {DEEPEST} folders deep: not copied",
                        inside.display()
                    );
                    if let Some(limit) = &copying.limit {
                        anyhow::ensure!(
                            copied.folders <= limit.folders,
                            "{} holds more than {} folders",
                            limit.what,
                            limit.folders
                        );
                        anyhow::ensure!(
                            inside.components().count() <= limit.depth,
                            "{} holds folders more than {} deep",
                            limit.what,
                            limit.depth
                        );
                    }
                    to.create_new_folder(&name, copying.folder_mode())
                        .with_context(|| format!("creating {}", inside.display()))?;
                    waiting.push(inside);
                }
                Kind::File => {
                    let mut source = self
                        .open_entry(&name)
                        .with_context(|| format!("opening {}", inside.display()))?;
                    let meta = source.metadata()?;
                    anyhow::ensure!(
                        meta.is_file(),
                        "{} changed as it was read",
                        inside.display()
                    );
                    copied.files += 1;
                    copied.bytes += meta.len();
                    if let Some(limit) = &copying.limit {
                        anyhow::ensure!(
                            copied.files <= limit.files,
                            "{} holds more than {} files",
                            limit.what,
                            limit.files
                        );
                        anyhow::ensure!(
                            copied.bytes <= limit.bytes,
                            "{} holds more than {} MB",
                            limit.what,
                            limit.bytes >> 20
                        );
                    }
                    let mode = copying.file_mode(meta.permissions().mode());
                    // Sharing its blocks takes no room and no time.
                    #[cfg(target_os = "macos")]
                    let shared = match copying.private {
                        true => None,
                        false => to
                            .clone_file(&source, &name, mode)
                            .with_context(|| format!("writing {}", inside.display()))?,
                    };
                    #[cfg(not(target_os = "macos"))]
                    let shared: Option<File> = None;
                    let (copy, done) = match shared {
                        Some(copy) => {
                            let length = copy.metadata()?.len();
                            (copy, length)
                        }
                        None => {
                            let mut copy = to
                                .create_new(&name, mode)
                                .with_context(|| format!("writing {}", inside.display()))?;
                            let done = io::copy(&mut (&mut source).take(meta.len()), &mut copy)
                                .with_context(|| format!("copying {}", inside.display()))?;
                            (copy, done)
                        }
                    };
                    anyhow::ensure!(
                        done == meta.len(),
                        "{} changed as it was read",
                        inside.display()
                    );
                    if !copying.private {
                        copy.set_modified(meta.modified()?)
                            .with_context(|| format!("writing {}", inside.display()))?;
                    }
                }
                Kind::Link => match copying.links {
                    Links::Keep => {
                        let target = self
                            .read_link(&name)
                            .with_context(|| format!("reading {}", inside.display()))?;
                        to.symlink(&target, &name)
                            .with_context(|| format!("writing {}", inside.display()))?;
                    }
                    Links::LeaveOut => copied.left_out.push(inside),
                    Links::Refuse => anyhow::bail!("{} is a link", inside.display()),
                },
                Kind::Other => copied.left_out.push(inside),
            }
        }
        Ok(())
    }

    /// `source` as the new file `name` in this folder, with `mode`, sharing
    /// its blocks on disk until either is written, as APFS does. None where
    /// it can't be, for a plain copy to make: another disk, or a file with
    /// attributes of its own, which a clone would carry along.
    #[cfg(target_os = "macos")]
    fn clone_file(&self, source: &File, name: &OsStr, mode: u32) -> io::Result<Option<File>> {
        if !only_provenance(source)? {
            return Ok(None);
        }
        // The system's clone follows a link at its new name. So it's made
        // under a random one, where none can be planted, and put at `name`
        // only if nothing is there.
        let made = OsString::from(crate::layout::temporary_name());
        let c = c_name(&made)?;
        // SAFETY: an open file, a valid folder handle and C string.
        let cloned =
            check(unsafe { libc::fclonefileat(source.as_raw_fd(), self.fd(), c.as_ptr(), 0) });
        if let Err(err) = cloned {
            return match err.raw_os_error() {
                Some(libc::EXDEV | libc::ENOTSUP) => Ok(None),
                _ => Err(err),
            };
        }
        let placed = (|| {
            let copy = File::from(
                self.open_at(&made, libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC)?,
            );
            // A clone of a locked file is locked, and takes no other change.
            // SAFETY: an open file.
            check(unsafe { libc::fchflags(copy.as_raw_fd(), 0) })?;
            // SAFETY: an open file.
            check(unsafe { libc::fchmod(copy.as_raw_fd(), mode as libc::mode_t) })?;
            self.rename_new_to(&made, self, name)?;
            Ok(copy)
        })();
        placed
            .map(Some)
            .map_err(|err: io::Error| match self.remove_file(&made) {
                Ok(()) => err,
                Err(left) => io::Error::new(
                    err.kind(),
                    format!("{err}, and {} stays there: {left}", made.display()),
                ),
            })
    }
}

/// Whether `file` has no extended attribute but macOS's own record of which
/// app wrote it, which every file has and no one can take off.
#[cfg(target_os = "macos")]
fn only_provenance(file: &File) -> io::Result<bool> {
    let mut names = [0u8; 256];
    // SAFETY: an open file and a buffer of the length given.
    let length =
        unsafe { libc::flistxattr(file.as_raw_fd(), names.as_mut_ptr().cast(), names.len(), 0) };
    match usize::try_from(length) {
        Ok(length) => Ok(names[..length]
            .split(|byte| *byte == 0)
            .all(|name| name.is_empty() || name == b"com.apple.provenance")),
        Err(_) => match io::Error::last_os_error() {
            // More names than fit are more than that one; a disk that keeps
            // no attributes shares no blocks either.
            err if matches!(err.raw_os_error(), Some(libc::ERANGE | libc::ENOTSUP)) => Ok(false),
            err => Err(err),
        },
    }
}
