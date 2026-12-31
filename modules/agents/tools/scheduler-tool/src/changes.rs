//! What tells the runner that a file changed without reading it: the
//! kernel's notice of what's written into, moved into or taken out of a
//! folder. Asking costs one read of nothing, so an idle runner reads no
//! file to learn that none changed.

use std::path::Path;

/// The changes in some folders since they were last asked for.
///
/// A file is replaced by moving one over it, as Link writes every file, so
/// its folder is what's watched. Nothing here is a promise: a folder on a
/// network disk may change unseen, so whoever asks also looks for itself
/// now and then.
pub struct Changes {
    /// None where the folders can't be watched.
    watch: Option<system::Watch>,
}

impl Changes {
    /// Watches `folders` from now on.
    pub fn of<'a>(folders: impl IntoIterator<Item = &'a Path>) -> Self {
        let watch = match system::Watch::of(folders) {
            Ok(watch) => Some(watch),
            Err(err) => {
                crate::warn_why(
                    link_format::sentence!(
                        "The scheduler can't be told of changed files, so it looks for them."
                    ),
                    &err.into(),
                );
                None
            }
        };
        Self { watch }
    }

    /// Whether the folders are watched: without, [`Changes::seen`] never
    /// says so, and whoever asks looks for itself each time.
    pub fn watched(&self) -> bool {
        self.watch.is_some()
    }

    /// Whether anything changed since the last call. It never waits.
    pub fn seen(&self) -> bool {
        self.watch.as_ref().is_some_and(system::Watch::seen)
    }
}

/// `path` as the kernel takes it.
fn named(path: &Path) -> std::io::Result<std::ffi::CString> {
    use std::os::unix::ffi::OsStrExt;
    Ok(std::ffi::CString::new(path.as_os_str().as_bytes())?)
}

/// `fd`, just given by the kernel, owned; or why it gave none.
fn owned(fd: libc::c_int) -> std::io::Result<std::os::fd::OwnedFd> {
    use std::os::fd::FromRawFd;
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: a descriptor the kernel just gave, owned by nothing else.
    Ok(unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) })
}

#[cfg(target_os = "linux")]
mod system {
    use std::os::fd::{AsRawFd, OwnedFd};
    use std::path::Path;

    /// What's noticed: a file written whole, or moved in or out.
    const CHANGES: u32 =
        libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_MOVED_FROM | libc::IN_DELETE;

    pub struct Watch(OwnedFd);

    impl Watch {
        pub fn of<'a>(folders: impl IntoIterator<Item = &'a Path>) -> std::io::Result<Self> {
            // SAFETY: no pointers; the flags are inotify's own.
            let fd =
                super::owned(unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) })?;
            for folder in folders {
                let path = super::named(folder)?;
                // SAFETY: a descriptor this owns and a NUL-ended path.
                let added =
                    unsafe { libc::inotify_add_watch(fd.as_raw_fd(), path.as_ptr(), CHANGES) };
                if added < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(Self(fd))
        }

        pub fn seen(&self) -> bool {
            let mut events = [0u8; 4096];
            let mut any = false;
            // SAFETY: a descriptor this owns, and a buffer of the length said.
            while unsafe {
                libc::read(self.0.as_raw_fd(), events.as_mut_ptr().cast(), events.len())
            } > 0
            {
                any = true;
            }
            any
        }
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::os::fd::{AsRawFd, OwnedFd};
    use std::path::Path;

    pub struct Watch {
        queue: OwnedFd,
        /// Open while they're watched.
        _folders: Vec<OwnedFd>,
    }

    impl Watch {
        pub fn of<'a>(folders: impl IntoIterator<Item = &'a Path>) -> std::io::Result<Self> {
            // SAFETY: no arguments.
            let queue = super::owned(unsafe { libc::kqueue() })?;
            let mut open = Vec::new();
            for folder in folders {
                let path = super::named(folder)?;
                // SAFETY: a NUL-ended path.
                let fd = super::owned(unsafe {
                    libc::open(path.as_ptr(), libc::O_EVTONLY | libc::O_CLOEXEC)
                })?;
                let change = libc::kevent {
                    ident: fd.as_raw_fd() as libc::uintptr_t,
                    filter: libc::EVFILT_VNODE,
                    flags: libc::EV_ADD | libc::EV_CLEAR,
                    fflags: libc::NOTE_WRITE | libc::NOTE_DELETE | libc::NOTE_RENAME,
                    data: 0,
                    udata: std::ptr::null_mut(),
                };
                // SAFETY: a queue this owns, one change and no room for events.
                let added = unsafe {
                    libc::kevent(
                        queue.as_raw_fd(),
                        &change,
                        1,
                        std::ptr::null_mut(),
                        0,
                        std::ptr::null(),
                    )
                };
                if added < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                open.push(fd);
            }
            Ok(Self {
                queue,
                _folders: open,
            })
        }

        pub fn seen(&self) -> bool {
            let now = libc::timespec {
                tv_sec: 0,
                tv_nsec: 0,
            };
            // SAFETY: a zeroed event is a valid one.
            let mut events: [libc::kevent; 16] = unsafe { std::mem::zeroed() };
            let mut any = false;
            // SAFETY: a queue this owns, and room for the events said.
            while unsafe {
                libc::kevent(
                    self.queue.as_raw_fd(),
                    std::ptr::null(),
                    0,
                    events.as_mut_ptr(),
                    events.len() as libc::c_int,
                    &now,
                )
            } > 0
            {
                any = true;
            }
            any
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file moved over another is seen once, reading one isn't a change,
    /// and a folder that isn't there can't be watched.
    #[test]
    fn a_replaced_file_is_seen_once() {
        let dir = link_test_kit::TempDir::new("changes");
        let file = dir.join("agents.json");
        link_files::write_private(&file, b"one").unwrap();
        let changes = Changes::of([dir.path()]);
        assert!(changes.watched() && !changes.seen());
        assert_eq!(std::fs::read(&file).unwrap(), b"one");
        assert!(!changes.seen());
        link_files::write_private(&file, b"two").unwrap();
        assert!(changes.seen());
        assert!(!changes.seen());
        assert!(!Changes::of([dir.join("none").as_path()]).watched());
    }
}
