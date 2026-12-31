//! Folders another may write (a harness's, an agent's Home, a skill's
//! download), walked by `lnk` outside the sandbox without following a
//! link. Each name is opened relative to its folder's handle
//! with `O_NOFOLLOW`, so a link swapped in after a check, for a file or a
//! folder on the way, is refused rather than followed; and a file is read
//! or written through the handle it was opened as.

use std::ffi::{CStr, CString, OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

mod copying;
mod remove;
mod renaming;
mod sockets;
pub use copying::{Copied, Copying, Limit, Links};
use renaming::rename_new;
#[cfg(target_os = "linux")]
pub use sockets::open_path;
pub use sockets::{Socket, connect, socket};

/// The deepest a walk goes:
/// [`Dir::copy_into`] refuses a folder past it, and [`Dir::remove_all`]
/// raises it to be removed from higher up.
pub const DEEPEST: usize = 100;

/// An open folder.
#[derive(Debug)]
pub struct Dir(File);

impl Dir {
    /// Reopen this same directory for listing and syncing, including when
    /// its existing handle was opened only for traversal. No path is resolved.
    pub fn readable(&self) -> io::Result<Dir> {
        // SAFETY: the held directory and literal current-directory name are valid.
        let fd = unsafe {
            libc::openat(
                self.fd(),
                c".".as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        owned(fd).map(File::from).map(Dir)
    }
    /// Flush changes to this directory's entries after an atomic rename.
    pub fn sync_all(&self) -> io::Result<()> {
        self.0.sync_all()
    }

    /// The folder at `path`, a folder of Link's own (a harness's home, the
    /// files folder): a link there is followed, once, here.
    pub fn open(path: &Path) -> io::Result<Dir> {
        let path = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: a valid C string; the result is checked.
        let fd = unsafe {
            libc::open(
                path.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            )
        };
        owned(fd).map(File::from).map(Dir)
    }

    /// The folder at `path`, a folder of Link's own (the files folder, an
    /// agent's own folder, a team's), opened only to pass through to what
    /// is in it, as [`Dir::passing`] is: a sandbox may grant a folder's
    /// children but not the folder itself (Seatbelt refuses reading an
    /// agent's `agent/` while granting its `skills/`). A link there is
    /// followed, once, here. Reopen it with [`Dir::readable`] to list it.
    pub fn open_passing(path: &Path) -> io::Result<Dir> {
        let path = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: a valid C string; the result is checked.
        let fd = unsafe { libc::open(path.as_ptr(), PASS | libc::O_DIRECTORY | libc::O_CLOEXEC) };
        owned(fd).map(File::from).map(Dir)
    }

    /// The folder at `path`, a folder of Link's own whose last part is
    /// never a link: one there is refused, never followed.
    pub fn open_unlinked(path: &Path) -> io::Result<Dir> {
        Self::unlinked_with(path, libc::O_RDONLY)
    }

    /// Opens a parent for operations relative to its handle, refusing a
    /// link at `path`. On macOS, `O_SEARCH` traverses the directory without
    /// asking Seatbelt for permission to read its entries. Open children
    /// separately when their entries must be listed.
    pub fn search_unlinked(path: &Path) -> io::Result<Dir> {
        #[cfg(target_os = "macos")]
        let access = libc::O_SEARCH;
        #[cfg(not(target_os = "macos"))]
        let access = libc::O_RDONLY;
        Self::unlinked_with(path, access)
    }

    fn unlinked_with(path: &Path, access: libc::c_int) -> io::Result<Dir> {
        let path = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: a valid C string; the result is checked.
        let fd = unsafe {
            libc::open(
                path.as_ptr(),
                access | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        owned(fd).map(File::from).map(Dir)
    }

    /// The folder `name` in this one; a link there is refused (`ELOOP`
    /// or `ENOTDIR`).
    pub fn folder(&self, name: &OsStr) -> io::Result<Dir> {
        self.open_at(
            name,
            libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
        .map(File::from)
        .map(Dir)
    }

    /// The folder at `path` below this one (this one for `""`), each step
    /// opened from the one before and never through a link, and none held
    /// but the last: a walk that reopens by it holds no handle per level.
    pub fn below(&self, path: &Path) -> io::Result<Dir> {
        // Opened anew, not shared: a listing moves its place.
        let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC;
        // SAFETY: a valid folder handle and C string; the result is checked.
        let here = owned(unsafe { libc::openat(self.fd(), c".".as_ptr(), flags) })?;
        path.components()
            .try_fold(Dir(File::from(here)), |at, part| {
                at.folder(part.as_os_str())
            })
    }

    /// The folder `name` in this one, a link there followed: only for a
    /// link the caller has checked is the system's own (root's), which no
    /// one else can make.
    pub fn folder_through_link(&self, name: &OsStr) -> io::Result<Dir> {
        self.open_at(name, libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC)
            .map(File::from)
            .map(Dir)
    }

    /// `/`, to pass through ([`Dir::passing`]) on the way to a folder.
    pub fn root_to_pass() -> io::Result<Dir> {
        Self::unlinked_with(Path::new("/"), PASS)
    }

    /// The folder `name` in this one, opened only to pass through to what
    /// is in it (`O_PATH` on Linux, `O_SEARCH` on macOS), made with `mode`
    /// first when `create` and it's missing; a link there is refused.
    /// Passing asks for no right to read the folder, which a sandbox may
    /// not grant above what it opens (Landlock, Seatbelt): its handle
    /// takes the `*at` calls, never a read, a lock or a sync.
    pub fn passing(&self, name: &OsStr, create: bool, mode: u32) -> io::Result<Dir> {
        if create {
            let c = c_name(name)?;
            // SAFETY: a valid folder handle and C string.
            let made = unsafe { libc::mkdirat(self.fd(), c.as_ptr(), mode as libc::mode_t) };
            if made != 0 {
                let err = io::Error::last_os_error();
                if err.raw_os_error() != Some(libc::EEXIST) {
                    return Err(err);
                }
            }
        }
        self.open_at(
            name,
            PASS | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
        .map(File::from)
        .map(Dir)
    }

    /// The folder `name` in this one, made with `mode` if it's missing; a
    /// link there is refused, never followed.
    pub fn create_folder(&self, name: &OsStr, mode: u32) -> io::Result<Dir> {
        let c = c_name(name)?;
        // SAFETY: a valid folder handle and C string.
        let made = unsafe { libc::mkdirat(self.fd(), c.as_ptr(), mode as libc::mode_t) };
        if made != 0 {
            let err = io::Error::last_os_error();
            if err.raw_os_error() != Some(libc::EEXIST) {
                return Err(err);
            }
        }
        self.folder(name)
    }

    /// A new folder `name` in this one, made with `mode`: refused if
    /// anything, a link included, is there already.
    pub fn create_new_folder(&self, name: &OsStr, mode: u32) -> io::Result<Dir> {
        let c = c_name(name)?;
        // SAFETY: a valid folder handle and C string.
        check(unsafe { libc::mkdirat(self.fd(), c.as_ptr(), mode as libc::mode_t) })?;
        self.folder(name)
    }

    /// Whatever `name` is in this one, opened for reading, unless it's a
    /// link (`ELOOP`). Non-blocking, so a pipe can't hold the caller: what
    /// it is, the caller asks the handle (`File::metadata`).
    pub fn open_entry(&self, name: &OsStr) -> io::Result<File> {
        self.open_at(
            name,
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
        )
        .map(File::from)
    }

    /// The regular file `name` in this one, opened with `flags` (and
    /// `mode`, made with `O_CREAT`): never through a link, and a pipe or a
    /// device refused without waiting on it. Opened to write, a file with
    /// another name too (a hard link) is refused: what's written here
    /// would be written there. `O_TRUNC` is refused: it would empty
    /// that other name before the refusal (truncate with `set_len` after).
    pub fn open_file(&self, name: &OsStr, flags: libc::c_int, mode: u32) -> io::Result<File> {
        if flags & libc::O_TRUNC != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "O_TRUNC: truncated before it's checked; set_len after instead",
            ));
        }
        let c = c_name(name)?;
        // SAFETY: a valid folder handle and C string; the result is checked.
        let fd = unsafe {
            libc::openat(
                self.fd(),
                c.as_ptr(),
                flags | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC,
                mode as libc::c_uint,
            )
        };
        let file = File::from(owned(fd)?);
        // Checked on the handle it's read from, so it can't change between.
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "not a regular file",
            ));
        }
        if flags & libc::O_ACCMODE != libc::O_RDONLY
            && std::os::unix::fs::MetadataExt::nlink(&meta) > 1
        {
            return Err(io::Error::other(
                "a file with another name too (a hard link): never written through",
            ));
        }
        Ok(file)
    }

    /// The regular file `name` in this one, whole: an error when it holds
    /// more than `max` bytes, however it grows meanwhile. Not a regular
    /// file, or too large, is an error of kind `InvalidData`.
    pub fn read(&self, name: &OsStr, max: u64) -> io::Result<Vec<u8>> {
        read_open(self.open_file(name, libc::O_RDONLY, 0)?, max)
    }

    /// A new file `name` in this one, with `mode`: refused if anything,
    /// a link included, is there.
    pub fn create_new(&self, name: &OsStr, mode: u32) -> io::Result<File> {
        let c = c_name(name)?;
        // SAFETY: a valid folder handle and C string; the result is checked.
        let fd = unsafe {
            libc::openat(
                self.fd(),
                c.as_ptr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC,
                mode as libc::c_uint,
            )
        };
        owned(fd).map(File::from)
    }

    /// The file `name` in this one written whole with `contents` and
    /// `mode`: staged beside it under a random name, then put in its place,
    /// whatever is there, a link included, replaced and never followed. A
    /// success is on disk. A failure leaves a whole file there: what was
    /// there, or the new one when only the folder's flush to disk failed.
    pub fn write_whole(&self, name: &OsStr, contents: &[u8], mode: u32) -> io::Result<()> {
        self.copy_whole(name, &mut &contents[..], mode)
    }

    /// [`Dir::write_whole`], of all `contents` reads, never held whole in
    /// memory.
    pub fn copy_whole(
        &self,
        name: &OsStr,
        contents: &mut dyn io::Read,
        mode: u32,
    ) -> io::Result<()> {
        let tmp = OsString::from(crate::layout::temporary_name());
        let written = (|| {
            let mut staged = self.create_new(&tmp, 0o600)?;
            // Lock this transaction, independently of any caller's directory lock.
            crate::fs::lock(&staged)?;
            io::copy(contents, &mut staged)?;
            if mode != 0o600 {
                staged.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(mode))?;
            }
            staged.sync_all()?;
            self.rename(&tmp, name)?;
            self.sync_all()
        })();
        match written {
            Err(error) => Err(match self.remove_file(&tmp) {
                Err(also) if also.kind() != io::ErrorKind::NotFound => io::Error::new(
                    error.kind(),
                    format!(
                        "{error}; and removing its staged file {} failed: {also}",
                        tmp.to_string_lossy()
                    ),
                ),
                _ => error,
            }),
            written => written,
        }
    }

    /// Renames `from` to `to`, both in this folder: whatever is at `to`, a
    /// link included, is replaced, never followed.
    pub fn rename(&self, from: &OsStr, to: &OsStr) -> io::Result<()> {
        let (from, to) = (c_name(from)?, c_name(to)?);
        // SAFETY: a valid folder handle and C strings.
        let done = unsafe { libc::renameat(self.fd(), from.as_ptr(), self.fd(), to.as_ptr()) };
        check(done)
    }

    /// Moves `from` in this folder to `to` in the folder `into`: whatever
    /// is at `to`, a link included, is replaced, never followed.
    pub fn rename_to(&self, from: &OsStr, into: &Dir, to: &OsStr) -> io::Result<()> {
        let (from, to) = (c_name(from)?, c_name(to)?);
        // SAFETY: valid folder handles and C strings.
        let done = unsafe { libc::renameat(self.fd(), from.as_ptr(), into.fd(), to.as_ptr()) };
        check(done)
    }

    /// [`Dir::rename_to`], refused (`AlreadyExists`) if anything, a link
    /// included, is at `to`. On a file system that can't rename so, `to`
    /// is checked first.
    pub fn rename_new_to(&self, from: &OsStr, into: &Dir, to: &OsStr) -> io::Result<()> {
        let done = {
            let (from, to) = (c_name(from)?, c_name(to)?);
            rename_new(self.fd(), &from, into.fd(), &to)
        };
        match done {
            Err(err)
                if matches!(
                    err.raw_os_error(),
                    Some(libc::ENOSYS | libc::EINVAL | libc::ENOTSUP)
                ) =>
            {
                match into.kind(to) {
                    Ok(_) => Err(io::Error::from(io::ErrorKind::AlreadyExists)),
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {
                        self.rename_to(from, into, to)
                    }
                    Err(err) => Err(err),
                }
            }
            done => done,
        }
    }

    /// Puts `one` and `other`, both in this folder, each in the other's
    /// place at once, a link itself: false where this file system can't.
    pub fn exchange(&self, one: &OsStr, other: &OsStr) -> io::Result<bool> {
        let (one, other) = (c_name(one)?, c_name(other)?);
        match renaming::exchange(self.fd(), &one, self.fd(), &other) {
            Err(err)
                if matches!(
                    err.raw_os_error(),
                    Some(libc::ENOSYS | libc::EINVAL | libc::ENOTSUP)
                ) =>
            {
                Ok(false)
            }
            done => done.map(|()| true),
        }
    }

    /// A second name `to` in this folder for the file `from`: refused
    /// (`AlreadyExists`) if anything is at `to`.
    pub fn link(&self, from: &OsStr, to: &OsStr) -> io::Result<()> {
        self.link_to(from, self, to)
    }

    /// A second name `to` in folder `into` for the file `from` in this
    /// one, as [`Dir::link`]: of a link, the link itself, never what it
    /// leads to.
    pub fn link_to(&self, from: &OsStr, into: &Dir, to: &OsStr) -> io::Result<()> {
        let (from, to) = (c_name(from)?, c_name(to)?);
        // SAFETY: valid folder handles and C strings.
        check(unsafe { libc::linkat(self.fd(), from.as_ptr(), into.fd(), to.as_ptr(), 0) })
    }

    /// This folder locked, `LOCK_EX` or `LOCK_SH`, waited for, until the
    /// guard is dropped. Through a handle of the guard's own, opened for
    /// it: a lock is its open file's, which a duplicate of this handle
    /// would share, so this one's lock would last as long as this handle,
    /// and another thread holding it would never wait on it.
    pub fn lock(&self, how: libc::c_int) -> io::Result<Locked> {
        // SAFETY: a valid folder handle and a constant C string; the
        // result is checked.
        let fd = unsafe {
            libc::openat(
                self.fd(),
                c".".as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            )
        };
        let held = Dir(owned(fd).map(File::from)?);
        lock_fd(held.fd(), how)?;
        Ok(Locked(held))
    }

    /// Removes the file or link `name` from this folder (never a link's
    /// target).
    pub fn remove_file(&self, name: &OsStr) -> io::Result<()> {
        let c = c_name(name)?;
        // SAFETY: a valid folder handle and C string.
        check(unsafe { libc::unlinkat(self.fd(), c.as_ptr(), 0) })
    }

    /// Removes the empty folder `name` from this one; a link there is
    /// refused (`ENOTDIR`), never followed.
    pub fn remove_folder(&self, name: &OsStr) -> io::Result<()> {
        let c = c_name(name)?;
        // SAFETY: a valid folder handle and C string.
        check(unsafe { libc::unlinkat(self.fd(), c.as_ptr(), libc::AT_REMOVEDIR) })
    }

    /// Sets this folder's permissions, on the handle (`fchmod`).
    pub fn set_mode(&self, mode: u32) -> io::Result<()> {
        // SAFETY: a valid folder handle.
        check(unsafe { libc::fchmod(self.fd(), mode as libc::mode_t) })
    }

    /// Another handle on the same folder.
    pub fn try_clone(&self) -> io::Result<Dir> {
        self.0.try_clone().map(Dir)
    }

    /// What `name` in this folder is, not following a link.
    pub fn kind(&self, name: &OsStr) -> io::Result<Kind> {
        self.stat(name).map(|stat| stat.kind)
    }

    /// `name` in this folder as it is (`fstatat`), not following a link.
    pub fn stat(&self, name: &OsStr) -> io::Result<Stat> {
        let c = c_name(name)?;
        // SAFETY: a zeroed stat is valid to write into.
        let mut stat: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: a valid folder handle, C string and stat buffer.
        check(unsafe {
            libc::fstatat(self.fd(), c.as_ptr(), &mut stat, libc::AT_SYMLINK_NOFOLLOW)
        })?;
        #[allow(
            clippy::unnecessary_cast,
            reason = "stat's field types differ between Linux and macOS: a cast that's a no-op on one widens on the other"
        )]
        Ok(Stat {
            kind: match stat.st_mode & libc::S_IFMT {
                libc::S_IFDIR => Kind::Folder,
                libc::S_IFREG => Kind::File,
                libc::S_IFLNK => Kind::Link,
                _ => Kind::Other,
            },
            mode: stat.st_mode as u32,
            uid: stat.st_uid as u64,
            gid: stat.st_gid as u64,
            dev: stat.st_dev as u64,
            ino: stat.st_ino as u64,
            size: stat.st_size.max(0) as u64,
            mtime: stat.st_mtime.max(0) as u64,
            modified_ns: (stat.st_mtime as i64)
                .saturating_mul(1_000_000_000)
                .saturating_add(stat.st_mtime_nsec as i64),
        })
    }

    /// The target of the link `name` in this folder.
    pub fn read_link(&self, name: &OsStr) -> io::Result<PathBuf> {
        let c = c_name(name)?;
        let mut buf = vec![0u8; libc::PATH_MAX as usize + 1];
        // SAFETY: a valid folder handle, C string and buffer of that size.
        let len =
            unsafe { libc::readlinkat(self.fd(), c.as_ptr(), buf.as_mut_ptr().cast(), buf.len()) };
        if len < 0 {
            return Err(io::Error::last_os_error());
        }
        buf.truncate(len as usize);
        Ok(PathBuf::from(OsString::from_vec(buf)))
    }

    /// The names in this folder, sorted, but `.` and `..`.
    pub fn names(&self) -> io::Result<Vec<OsString>> {
        // Through a handle of its own: a duplicate would share this one's
        // place in the folder, so two threads listing it at once would
        // each miss names.
        // SAFETY: fdopendir takes ownership of the new handle, closedir
        // closes it; readdir's entries are copied before the next call.
        let mut names = unsafe {
            let own = libc::openat(
                self.fd(),
                c".".as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC,
            );
            if own < 0 {
                return Err(io::Error::last_os_error());
            }
            let dir = libc::fdopendir(own);
            if dir.is_null() {
                let err = io::Error::last_os_error();
                libc::close(own);
                return Err(err);
            }
            let mut names = Vec::new();
            loop {
                // It gives nothing at the end and on an error, which only
                // the error's number tells apart.
                clear_errno();
                let entry = libc::readdir(dir);
                if entry.is_null() {
                    let err = io::Error::last_os_error();
                    if err.raw_os_error() != Some(0) {
                        libc::closedir(dir);
                        return Err(err);
                    }
                    break;
                }
                let name = CStr::from_ptr((*entry).d_name.as_ptr()).to_bytes();
                if name != b"." && name != b".." {
                    names.push(OsString::from_vec(name.to_vec()));
                }
            }
            libc::closedir(dir);
            names
        };
        names.sort();
        Ok(names)
    }

    /// A link `name` in this one, to `target`: refused if anything is
    /// there.
    pub fn symlink(&self, target: &Path, name: &OsStr) -> io::Result<()> {
        let (target, c) = (
            CString::new(target.as_os_str().as_bytes())
                .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?,
            c_name(name)?,
        );
        // SAFETY: a valid folder handle and C strings.
        check(unsafe { libc::symlinkat(target.as_ptr(), self.fd(), c.as_ptr()) })
    }

    /// Its metadata (`fstat`).
    pub fn metadata(&self) -> io::Result<std::fs::Metadata> {
        self.0.metadata()
    }

    fn fd(&self) -> libc::c_int {
        self.0.as_raw_fd()
    }

    fn open_at(&self, name: &OsStr, flags: libc::c_int) -> io::Result<OwnedFd> {
        let c = c_name(name)?;
        // SAFETY: a valid folder handle and C string; the result is checked.
        owned(unsafe { libc::openat(self.fd(), c.as_ptr(), flags) })
    }
}

/// Its descriptor, for a call that takes the folder itself, such as a
/// child's `fchdir` into it, so no path is resolved again.
impl std::os::fd::AsFd for Dir {
    fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
        std::os::fd::AsFd::as_fd(&self.0)
    }
}

/// A folder opened as a file ([`Dir::open_entry`]) that is one.
impl From<File> for Dir {
    fn from(file: File) -> Dir {
        Dir(file)
    }
}

/// A name in a folder, as it is.
#[derive(Clone, Copy, Debug)]
pub struct Stat {
    pub kind: Kind,
    /// Its type and permissions (`st_mode`).
    pub mode: u32,
    pub uid: u64,
    pub gid: u64,
    /// The device it's on (`st_dev`) and its number there (`st_ino`):
    /// together, the file whatever name reaches it.
    pub dev: u64,
    pub ino: u64,
    /// In bytes.
    pub size: u64,
    /// Seconds since 1970.
    pub mtime: u64,
    /// Nanoseconds since 1970.
    pub modified_ns: i64,
}

/// A folder's lock ([`Dir::lock`]), let go when dropped.
#[derive(Debug)]
pub struct Locked(
    #[expect(dead_code, reason = "held only so the lock lasts until it's dropped")] Dir,
);

/// Takes `how` of the file or folder `fd`, waiting for it.
pub fn lock_fd(fd: libc::c_int, how: libc::c_int) -> io::Result<()> {
    loop {
        // SAFETY: a descriptor the caller holds open.
        if unsafe { libc::flock(fd, how) } == 0 {
            return Ok(());
        }
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}

/// `file`, opened non-blocking ([`Dir::open_entry`]), set back to
/// blocking, as a reader that waits on it expects.
pub fn set_blocking(file: &File) -> io::Result<()> {
    // SAFETY: an open file's flags, read and set.
    let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: as above.
    check(unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFL, flags & !libc::O_NONBLOCK) })
}

/// `file`, whole: an error when it holds more than `max` bytes.
pub fn read_open(file: File, max: u64) -> io::Result<Vec<u8>> {
    use std::io::Read;
    let too_large = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("larger than {max} bytes"),
        )
    };
    if file.metadata()?.len() > max {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max {
        return Err(too_large());
    }
    Ok(bytes)
}

/// What a name in a folder is, as it is: a link is a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folder,
    File,
    Link,
    /// A pipe, a socket, a device.
    Other,
}

/// The folder `relative` in the folder at `top`, which another may write:
/// each on the way opened from the one holding it, made first with mode
/// `make` where that's given. Anything else in one's place is refused, a
/// link never followed, and the error names that one, by its path, never
/// what's past it: a person who removes what it names removes the link.
/// Its kind is its cause's: `NotFound` for a folder that isn't there. A
/// `relative` that leaves `top` (`..`, or an absolute path) is refused.
pub fn step_down(top: &Path, relative: &Path, make: Option<u32>) -> io::Result<Dir> {
    let opening = |at: &Path, err: io::Error| {
        io::Error::new(err.kind(), format!("opening {}: {err}", at.display()))
    };
    let mut at = top.to_path_buf();
    let mut dir = Dir::open(top).map_err(|err| opening(&at, err))?;
    for part in relative.components() {
        let name = part.as_os_str();
        at.push(name);
        let next = match make {
            Some(mode) => dir.create_folder(name, mode),
            None => dir.folder(name),
        };
        dir = next.map_err(|err| match dir.kind(name) {
            Ok(Kind::Link) => io::Error::new(
                err.kind(),
                format!(
                    "{} is a link: not following it (remove it to go on)",
                    at.display()
                ),
            ),
            Ok(Kind::File | Kind::Other) => io::Error::new(
                err.kind(),
                format!("{} isn't a folder: move it away to go on", at.display()),
            ),
            _ => opening(&at, err),
        })?;
    }
    Ok(dir)
}

/// Whether `err` is a link refused where a file or folder was
/// (`O_NOFOLLOW`: `ELOOP`, or `ENOTDIR` with `O_DIRECTORY` on some
/// systems).
pub fn is_link(err: &io::Error) -> bool {
    matches!(err.raw_os_error(), Some(libc::ELOOP | libc::EMLINK))
}

/// How [`Dir::passing`] opens a folder: to pass through, never to read.
#[cfg(target_os = "linux")]
const PASS: libc::c_int = libc::O_PATH;
#[cfg(target_os = "macos")]
const PASS: libc::c_int = libc::O_SEARCH;
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
const PASS: libc::c_int = libc::O_RDONLY;

/// `err`, a removal's, named by its path from `name` down.
fn left_at(name: &OsStr, err: io::Error) -> io::Error {
    io::Error::new(err.kind(), format!("{}: {err}", Path::new(name).display()))
}

fn clear_errno() {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    // SAFETY: this thread's own number, always there.
    unsafe {
        *libc::__error() = 0;
    }
    #[cfg(target_os = "android")]
    // SAFETY: as above.
    unsafe {
        *libc::__errno() = 0;
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "android")))]
    // SAFETY: as above.
    unsafe {
        *libc::__errno_location() = 0;
    }
}

/// `name` for the system, refused unless it's one name in a folder: not
/// empty, `.`, `..`, nor with a `/`.
fn c_name(name: &OsStr) -> io::Result<CString> {
    let bytes = name.as_bytes();
    if matches!(bytes, b"" | b"." | b"..") || bytes.contains(&b'/') {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    CString::new(bytes).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))
}

fn owned(fd: libc::c_int) -> io::Result<OwnedFd> {
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a new, open descriptor that nothing else owns.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

fn check(done: libc::c_int) -> io::Result<()> {
    match done {
        0 => Ok(()),
        _ => Err(io::Error::last_os_error()),
    }
}

/// A private file unlinked immediately after opening. It disappears on close.
/// Large transfers use it to hash and validate bytes before committing them.
pub fn temporary(spool: &std::path::Path) -> std::io::Result<std::fs::File> {
    crate::create_private_dir(spool).map_err(std::io::Error::other)?;
    let dir = Dir::open_unlinked(spool)?;
    let name = format!(
        "spool-{}",
        crate::random_token().map_err(std::io::Error::other)?
    );
    let file = dir.open_file(
        std::ffi::OsStr::new(&name),
        libc::O_RDWR | libc::O_CREAT | libc::O_EXCL,
        0o600,
    )?;
    dir.remove_file(std::ffi::OsStr::new(&name))?;
    Ok(file)
}

#[cfg(test)]
mod tests;
