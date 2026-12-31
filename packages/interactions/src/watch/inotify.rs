//! Linux's notice of a folder's changes, inotify.

use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use super::Noted;

/// A name that comes, by a write, a link or a move, or goes, and the
/// folder itself going. The kernel doesn't say that a folder was removed
/// for as long as a program holds it open.
const NAMES: u32 = libc::IN_CREATE
    | libc::IN_MOVED_TO
    | libc::IN_MOVED_FROM
    | libc::IN_DELETE
    | libc::IN_DELETE_SELF
    | libc::IN_MOVE_SELF;

pub(super) struct Kernel {
    notices: OwnedFd,
}

impl Kernel {
    pub(super) fn new() -> io::Result<Self> {
        // SAFETY: no pointers; the flag is inotify's own.
        let notices = super::owned(unsafe { libc::inotify_init1(libc::IN_CLOEXEC) });
        Ok(Self {
            notices: notices.map_err(|err| match err.raw_os_error() {
                Some(libc::EMFILE) => io::Error::other(
                    "too many programs of yours watch folders \
                     (fs.inotify.max_user_instances), or this one has too many files open",
                ),
                _ => err,
            })?,
        })
    }

    /// Watches `dir`. The same folder has the same number.
    pub(super) fn add(&self, dir: &Path) -> io::Result<u64> {
        let path = CString::new(dir.as_os_str().as_bytes())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        let what = NAMES | libc::IN_ONLYDIR;
        // SAFETY: an open inotify descriptor and a C string, both held.
        match unsafe { libc::inotify_add_watch(self.notices.as_raw_fd(), path.as_ptr(), what) } {
            id @ 0.. => Ok(id as u64),
            _ => Err(match io::Error::last_os_error() {
                err if err.raw_os_error() == Some(libc::ENOSPC) => io::Error::other(
                    "the machine's limit on watched folders is reached \
                     (fs.inotify.max_user_watches)",
                ),
                err => err,
            }),
        }
    }

    pub(super) fn remove(&self, id: u64) {
        // SAFETY: an open inotify descriptor, and no pointers. The kernel
        // refuses one whose folder is gone, which it let go of.
        unsafe { libc::inotify_rm_watch(self.notices.as_raw_fd(), id as i32) };
    }

    /// Sleeps until something changes.
    pub(super) fn wait(&self) -> io::Result<Vec<Noted>> {
        let mut some = [0u8; 4096];
        // SAFETY: an open descriptor, and a buffer by its own length.
        let read = unsafe {
            libc::read(
                self.notices.as_raw_fd(),
                some.as_mut_ptr().cast(),
                some.len(),
            )
        };
        let Ok(read) = usize::try_from(read) else {
            let err = io::Error::last_os_error();
            return match err.kind() {
                io::ErrorKind::Interrupted => Ok(vec![]),
                _ => Err(err),
            };
        };
        Ok(noted(&some[..read]))
    }
}

/// The notices in `rest`. Each is its folder's number, what happened, a
/// number that pairs a move's two and its name's length, and then the name.
pub(super) fn noted(mut rest: &[u8]) -> Vec<Noted> {
    let mut noted = vec![];
    while let Some((head, after)) = rest.split_first_chunk::<16>() {
        let word =
            |at: usize| u32::from_ne_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        let (id, what, length) = (u64::from(word(0)), word(4), word(12) as usize);
        let went = libc::IN_DELETE_SELF | libc::IN_MOVE_SELF | libc::IN_IGNORED;
        noted.push(match what {
            _ if what & libc::IN_Q_OVERFLOW != 0 => Noted::Any,
            _ if what & went != 0 => Noted::Gone(id),
            _ => Noted::Changed(id),
        });
        rest = after.get(length..).unwrap_or(&[]);
    }
    noted
}
