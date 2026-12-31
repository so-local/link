//! What the helper that covers paths again asks of the kernel.

use std::ffi::{CStr, CString, OsStr};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;

use anyhow::Context;

use super::Gets;

/// A mount to put over a path that `gets` this: of `from`, or for a hidden
/// folder (`dir`) an empty one.
pub(super) fn over(from: &OwnedFd, gets: Gets, dir: bool) -> anyhow::Result<OwnedFd> {
    let empty = c"".as_ptr();
    let tree = if gets == Gets::Hidden && dir {
        // FSOPEN_CLOEXEC, FSCONFIG_CMD_CREATE and FSMOUNT_CLOEXEC.
        // SAFETY: a NUL-ended name, then a descriptor this holds.
        let made = unsafe { libc::syscall(libc::SYS_fsopen, c"tmpfs".as_ptr(), 1) };
        let made = owned(made).context("making an empty folder")?;
        let (fd, none) = (made.as_raw_fd(), std::ptr::null::<u8>());
        // SAFETY: as above, with no key or value.
        let done = unsafe { libc::syscall(libc::SYS_fsconfig, fd, 6, none, none, 0) };
        checked(done).context("making an empty folder")?;
        // SAFETY: as above.
        owned(unsafe { libc::syscall(libc::SYS_fsmount, fd, 1, 0) })
            .context("mounting an empty folder")?
    } else {
        // OPEN_TREE_CLONE.
        let flags = libc::AT_EMPTY_PATH | libc::AT_RECURSIVE | 1 | libc::O_CLOEXEC;
        // SAFETY: a descriptor this holds and an empty path.
        let tree = unsafe { libc::syscall(libc::SYS_open_tree, from.as_raw_fd(), empty, flags) };
        owned(tree).context("opening it to mount")?
    };
    if gets != Gets::Pinned {
        // MOUNT_ATTR_RDONLY, and for what's hidden MOUNT_ATTR_NODEV too.
        let set: u64 = if gets == Gets::Hidden { 0x1 | 0x4 } else { 0x1 };
        let attributes = [set, 0, 0, 0];
        // SAFETY: a mount this holds, and the four numbers of a mount_attr.
        let done = unsafe {
            libc::syscall(
                libc::SYS_mount_setattr,
                tree.as_raw_fd(),
                empty,
                libc::AT_EMPTY_PATH | libc::AT_RECURSIVE,
                attributes.as_ptr(),
                std::mem::size_of_val(&attributes),
            )
        };
        checked(done).context("making it read only (Linux 5.12 or newer can)")?;
    }
    Ok(tree)
}

/// Puts the mount `tree` over `there`: that file or folder, whatever has its
/// name by now.
pub(super) fn put(tree: &OwnedFd, there: &OwnedFd) -> std::io::Result<()> {
    // MOVE_MOUNT_F_EMPTY_PATH and MOVE_MOUNT_T_EMPTY_PATH.
    let both = 0x04 | 0x40;
    let empty = c"".as_ptr();
    let (tree, onto) = (tree.as_raw_fd(), there.as_raw_fd());
    // SAFETY: two descriptors this holds and empty paths.
    checked(unsafe { libc::syscall(libc::SYS_move_mount, tree, empty, onto, empty, both) })
}

/// `name` in the folder `at`, itself where it's a link, held and not opened.
pub(super) fn named(at: RawFd, name: &OsStr) -> std::io::Result<OwnedFd> {
    let name = CString::new(name.as_bytes())?;
    let flags = libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC;
    // SAFETY: a descriptor its caller holds and a NUL-ended name.
    owned(unsafe { libc::openat(at, name.as_ptr(), flags) }.into())
}

/// Which file or folder shows at a path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shows {
    /// Its disk, and its number there.
    pub(super) which: (u32, u32, u64),
    /// `S_IF...`.
    pub(super) kind: u32,
    /// Whether it's the top of a mount.
    pub(super) mounted: bool,
    /// When it last changed: a folder does with each name in it.
    pub(super) changed: (i64, u32),
}

/// What `there` is.
pub(super) fn looked(there: &OwnedFd) -> std::io::Result<Shows> {
    // SAFETY: statx is plain numbers, for which zero is a value.
    let mut stat: libc::statx = unsafe { std::mem::zeroed() };
    let (fd, empty): (_, &CStr) = (there.as_raw_fd(), c"");
    let asked = libc::STATX_TYPE | libc::STATX_INO | libc::STATX_CTIME;
    // SAFETY: a descriptor this holds, an empty path, one statx to write.
    let done = unsafe {
        libc::statx(
            fd,
            empty.as_ptr(),
            libc::AT_EMPTY_PATH,
            asked,
            &raw mut stat,
        )
    };
    checked(done.into())?;
    let mounts = libc::STATX_ATTR_MOUNT_ROOT as u64;
    if stat.stx_attributes_mask & mounts == 0 {
        // Linux 5.8 or newer can say what's mounted.
        return Err(std::io::Error::from_raw_os_error(libc::ENOSYS));
    }
    Ok(Shows {
        which: (stat.stx_dev_major, stat.stx_dev_minor, stat.stx_ino),
        kind: u32::from(stat.stx_mode) & libc::S_IFMT,
        mounted: stat.stx_attributes & mounts != 0,
        changed: (stat.stx_ctime.tv_sec, stat.stx_ctime.tv_nsec),
    })
}

/// Gives up every right but to mount, and to walk into a folder its program
/// closed, for good.
pub(super) fn only_mounts() -> anyhow::Result<()> {
    const DAC_READ_SEARCH: u32 = 2;
    const SYS_ADMIN: u32 = 21;
    let kept: u32 = 1 << DAC_READ_SEARCH | 1 << SYS_ADMIN;
    // A header (its third version, this process), then the effective,
    // permitted and inheritable rights, the low ones and the high.
    let header: [u32; 2] = [0x2008_0522, 0];
    let rights = [kept, kept, 0, 0, 0, 0];
    // SAFETY: a plain prctl, then a header and rights as capset reads them.
    unsafe {
        let none = libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0);
        checked(none.into()).context("refusing new rights")?;
        let set = libc::syscall(libc::SYS_capset, header.as_ptr(), rights.as_ptr());
        checked(set).context("giving up its other rights")?;
    }
    Ok(())
}

/// What a system call that answers less than 0 where it fails, did.
pub(super) fn checked(done: i64) -> std::io::Result<()> {
    match done {
        ..0 => Err(std::io::Error::last_os_error()),
        _ => Ok(()),
    }
}

/// The new descriptor a system call answered, closed on exec.
pub(super) fn owned(fd: i64) -> std::io::Result<OwnedFd> {
    checked(fd)?;
    // SAFETY: just made by the kernel for this process, owned by nothing else.
    Ok(unsafe { OwnedFd::from_raw_fd(fd as RawFd) })
}
