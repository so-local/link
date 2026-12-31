//! Unix sockets at a path another may write, reached without following a
//! link.

#[cfg(target_os = "linux")]
use std::ffi::CString;
#[cfg(target_os = "linux")]
use std::fs::File;
use std::io;
#[cfg(target_os = "linux")]
use std::os::fd::{AsRawFd, FromRawFd};
#[cfg(target_os = "linux")]
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// `path` opened with `O_PATH` and `flags`: a handle on it, read by no
/// one. Not through `OpenOptions::custom_flags`, which masks out
/// `O_ACCMODE`, and musl's (the Linux release's) includes `O_PATH`: the
/// file would be opened for reading instead, and a socket not at all.
#[cfg(target_os = "linux")]
pub fn open_path(path: &Path, flags: libc::c_int) -> io::Result<File> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: a NUL-terminated path, and flags that need no mode.
    let fd = unsafe { libc::open(path.as_ptr(), libc::O_PATH | libc::O_CLOEXEC | flags) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a file descriptor just opened, owned by nothing else.
    Ok(unsafe { File::from_raw_fd(fd) })
}

/// A unix socket at `path`, checked the one safe way for a path a sandbox
/// or another agent may write: never through a link (`O_PATH |
/// O_NOFOLLOW`), and only a socket whose owner `owned` takes, so a
/// program that swapped it for a link or another user's socket can't
/// redirect a connection. Connect to [`Socket::at`] while it's held: on
/// Linux that's the opened handle (`/proc/self/fd/<n>`), so nothing
/// swapped between the check and the connect is reached; elsewhere,
/// where a socket has no `O_PATH`, the path it named. Every connect to
/// such a path, blocking or async, is checked here.
pub fn socket(path: &Path, owned: impl Fn(u32) -> bool) -> io::Result<Socket> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let not_its = || {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "{} isn't a unix socket of an owner it may be",
                path.display()
            ),
        )
    };
    #[cfg(target_os = "linux")]
    {
        let file = open_path(path, libc::O_NOFOLLOW)?;
        let meta = file.metadata()?;
        if !meta.file_type().is_socket() || !owned(meta.uid()) {
            return Err(not_its());
        }
        let at = PathBuf::from(format!("/proc/self/fd/{}", file.as_raw_fd()));
        Ok(Socket { _held: file, at })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let meta = std::fs::symlink_metadata(path)?;
        if !meta.file_type().is_socket() || !owned(meta.uid()) {
            return Err(not_its());
        }
        Ok(Socket {
            at: path.to_path_buf(),
        })
    }
}

/// A socket [`socket`] checked: what to connect to while it's held.
pub struct Socket {
    #[cfg(target_os = "linux")]
    _held: File,
    /// Where to connect.
    pub at: PathBuf,
}

/// A connection to the unix socket at `path`, a socket this user owns,
/// reached as [`socket`] checks it. A raw
/// [`std::os::unix::net::UnixStream::connect`] of such a path would follow
/// a planted link.
pub fn connect(path: &Path) -> io::Result<std::os::unix::net::UnixStream> {
    // SAFETY: geteuid has no preconditions.
    let me = unsafe { libc::geteuid() };
    let socket = socket(path, |uid| uid == me)?;
    std::os::unix::net::UnixStream::connect(&socket.at)
}
