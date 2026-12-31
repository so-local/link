//! A rename that refuses what's there, as each system has it.

use std::ffi::CStr;
use std::io;

#[cfg(any(target_os = "linux", target_os = "macos"))]
use super::check;

/// `from` in folder `dir` renamed `to` in folder `into`, unless something
/// is there.
#[cfg(target_os = "linux")]
pub(super) fn rename_new(
    dir: libc::c_int,
    from: &CStr,
    into: libc::c_int,
    to: &CStr,
) -> io::Result<()> {
    // SAFETY: valid folder handles and C strings. The system call itself,
    // which not every C library wraps.
    let done = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            dir,
            from.as_ptr(),
            into,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    check(if done == 0 { 0 } else { -1 })
}

/// `from` in folder `dir` renamed `to` in folder `into`, unless something
/// is there.
#[cfg(target_os = "macos")]
pub(super) fn rename_new(
    dir: libc::c_int,
    from: &CStr,
    into: libc::c_int,
    to: &CStr,
) -> io::Result<()> {
    // SAFETY: valid folder handles and C strings.
    check(unsafe { libc::renameatx_np(dir, from.as_ptr(), into, to.as_ptr(), libc::RENAME_EXCL) })
}

/// `one` in folder `dir` and `other` in folder `into`, each in the
/// other's place at once.
#[cfg(target_os = "linux")]
pub(super) fn exchange(
    dir: libc::c_int,
    one: &CStr,
    into: libc::c_int,
    other: &CStr,
) -> io::Result<()> {
    // SAFETY: valid folder handles and C strings. The system call itself,
    // which not every C library wraps.
    let done = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            dir,
            one.as_ptr(),
            into,
            other.as_ptr(),
            libc::RENAME_EXCHANGE,
        )
    };
    check(if done == 0 { 0 } else { -1 })
}

/// `one` in folder `dir` and `other` in folder `into`, each in the
/// other's place at once.
#[cfg(target_os = "macos")]
pub(super) fn exchange(
    dir: libc::c_int,
    one: &CStr,
    into: libc::c_int,
    other: &CStr,
) -> io::Result<()> {
    // SAFETY: valid folder handles and C strings.
    check(unsafe { libc::renameatx_np(dir, one.as_ptr(), into, other.as_ptr(), libc::RENAME_SWAP) })
}

/// None here: [`Dir::exchange`] says so.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) fn exchange(_: libc::c_int, _: &CStr, _: libc::c_int, _: &CStr) -> io::Result<()> {
    Err(io::Error::from_raw_os_error(libc::ENOSYS))
}

/// No rename here refuses what's there: [`Dir::rename_new_to`] checks.
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) fn rename_new(_: libc::c_int, _: &CStr, _: libc::c_int, _: &CStr) -> io::Result<()> {
    Err(io::Error::from_raw_os_error(libc::ENOSYS))
}
