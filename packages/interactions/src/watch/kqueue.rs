//! A Mac's notice of a folder's changes, kqueue. It says that a name came
//! or went, and never that a file in the folder was written.

use std::collections::HashMap;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::sync::Mutex;

use super::{Noted, lock};

pub(super) struct Kernel {
    queue: OwnedFd,
    given: Mutex<Given>,
}

#[derive(Default)]
struct Given {
    last: u64,
    /// Each folder, by its number, held open for as long as it's watched.
    folders: HashMap<u64, std::fs::File>,
}

impl Kernel {
    pub(super) fn new() -> io::Result<Self> {
        // SAFETY: no pointers.
        let queue = super::owned(unsafe { libc::kqueue() })?;
        // SAFETY: a descriptor this holds, and no pointers.
        if unsafe { libc::fcntl(queue.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            queue,
            given: Mutex::default(),
        })
    }

    /// Watches `dir`. The same folder has the same number.
    pub(super) fn add(&self, dir: &Path) -> io::Result<u64> {
        let folder = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_EVTONLY | libc::O_DIRECTORY | libc::O_CLOEXEC)
            .open(dir)?;
        let is = |file: &std::fs::File| file.metadata().map(|of| (of.dev(), of.ino()));
        let this = is(&folder)?;
        let mut given = lock(&self.given);
        for (id, one) in &given.folders {
            if is(one)? == this {
                return Ok(*id);
            }
        }
        given.last += 1;
        let id = given.last;
        let change = libc::kevent {
            ident: folder.as_raw_fd() as libc::uintptr_t,
            filter: libc::EVFILT_VNODE,
            flags: libc::EV_ADD | libc::EV_CLEAR,
            fflags: libc::NOTE_WRITE | libc::NOTE_DELETE | libc::NOTE_RENAME | libc::NOTE_REVOKE,
            data: 0,
            // The folder's number, which the kernel gives back.
            udata: std::ptr::without_provenance_mut(id as usize),
        };
        // SAFETY: an open queue and one change, held through the call.
        let added = unsafe {
            libc::kevent(
                self.queue.as_raw_fd(),
                &change,
                1,
                std::ptr::null_mut(),
                0,
                std::ptr::null(),
            )
        };
        if added < 0 {
            return Err(io::Error::last_os_error());
        }
        given.folders.insert(id, folder);
        Ok(id)
    }

    /// Closing the folder ends its watch.
    pub(super) fn remove(&self, id: u64) {
        lock(&self.given).folders.remove(&id);
    }

    /// Sleeps until something changes.
    pub(super) fn wait(&self) -> io::Result<Vec<Noted>> {
        // SAFETY: all zeroes is a kevent, which the call fills in.
        let mut noted: [libc::kevent; 16] = unsafe { std::mem::zeroed() };
        // SAFETY: an open queue, and room for as many events as it's told
        // of, held through the call.
        let took = unsafe {
            libc::kevent(
                self.queue.as_raw_fd(),
                std::ptr::null(),
                0,
                noted.as_mut_ptr(),
                noted.len() as libc::c_int,
                std::ptr::null(),
            )
        };
        let Ok(took) = usize::try_from(took) else {
            let err = io::Error::last_os_error();
            return match err.kind() {
                io::ErrorKind::Interrupted => Ok(vec![]),
                _ => Err(err),
            };
        };
        const WENT: u32 = libc::NOTE_DELETE | libc::NOTE_RENAME | libc::NOTE_REVOKE;
        let each = noted[..took].iter().map(|one| {
            let id = one.udata.addr() as u64;
            match one.fflags & WENT != 0 {
                true => Noted::Gone(id),
                false => Noted::Changed(id),
            }
        });
        Ok(each.collect())
    }
}
