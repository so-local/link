//! This process becoming another program, and the pipe its secrets are
//! handed on kept from everyone else meanwhile.

use std::process::Command;

use super::HANDED_FD;

/// Becomes `command`'s program, as the same process, handed what `command`
/// hands ([`super::ours`]). Returns only why it couldn't: what it would have
/// been handed is open no more, so no program started later reads it.
pub fn become_program(command: &mut Command) -> std::io::Error {
    use std::os::unix::process::CommandExt;
    let why = command.exec();
    hold_over(HANDED_FD);
    why
}

/// Puts the hold ([`super::hold_handed_fd`]) in the place of what's on
/// `handed`, never just closing it: the number is never free for the
/// runtime's pipe to land on.
pub(super) fn hold_over(handed: libc::c_int) {
    // SAFETY: open, dup2, fcntl and close, on descriptors this process
    // holds.
    unsafe {
        let null = libc::open(c"/dev/null".as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC);
        if null >= 0 && libc::dup2(null, handed) == handed {
            libc::fcntl(handed, libc::F_SETFD, libc::FD_CLOEXEC);
        } else {
            libc::close(handed);
        }
        if null >= 0 && null != handed {
            libc::close(null);
        }
    }
}

/// A pipe closed on exec: made while another thread starts a program, it
/// isn't that program's too.
pub(super) fn private_pipe() -> std::io::Result<(libc::c_int, libc::c_int)> {
    let mut fds = [0; 2];
    // SAFETY: a pipe's two descriptors, written into a buffer of two.
    #[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd"))]
    let made = unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } == 0;
    // SAFETY: as above, then each marked: a Mac makes none marked already.
    #[cfg(not(any(target_os = "linux", target_os = "android", target_os = "freebsd")))]
    let made = unsafe {
        libc::pipe(fds.as_mut_ptr()) == 0
            && libc::fcntl(fds[0], libc::F_SETFD, libc::FD_CLOEXEC) == 0
            && libc::fcntl(fds[1], libc::F_SETFD, libc::FD_CLOEXEC) == 0
    };
    match made {
        true => Ok((fds[0], fds[1])),
        false => Err(std::io::Error::last_os_error()),
    }
}
