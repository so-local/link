//! A terminal for a child: a pseudo-terminal pair, its far end handed to
//! the child as stdin or stderr, so the child asks and signs in as it
//! does in front of a person, and its near end read back by the test.

use std::fs::File;
use std::io::{self, Read};
use std::os::fd::{AsRawFd, FromRawFd};
use std::process::Stdio;
use std::sync::mpsc;
use std::time::Duration;

/// A pseudo-terminal: what the child is given, and what it wrote there.
pub struct Terminal {
    far: Option<File>,
    /// Everything written to the far end, sent once every copy of it is
    /// closed. The near end is read as it's written: macOS drops what's
    /// unread when the last far end closes, which Linux keeps.
    heard: mpsc::Receiver<Vec<u8>>,
}

impl Terminal {
    /// A new pair, both ends closed on exec until handed to a child.
    pub fn open() -> io::Result<Self> {
        let (mut near, mut far) = (-1, -1);
        // SAFETY: valid descriptor outputs, with default terminal settings.
        // Null mutable pointers: macOS takes the settings mutable, Linux
        // const, which a mutable pointer becomes.
        let opened = unsafe {
            libc::openpty(
                &mut near,
                &mut far,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if opened != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: two fresh descriptors, each owned exactly once.
        let (near, far) = unsafe { (File::from_raw_fd(near), File::from_raw_fd(far)) };
        for file in [&near, &far] {
            // SAFETY: a flag on a descriptor this terminal owns.
            if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        let (tell, heard) = mpsc::channel();
        std::thread::spawn(move || {
            let mut near = near;
            let mut said = Vec::new();
            let mut buf = [0; 4096];
            // Done at the end, or the error Linux and macOS give once every
            // far end is closed.
            while let Ok(n @ 1..) = near.read(&mut buf) {
                said.extend_from_slice(&buf[..n]);
            }
            let _ = tell.send(said);
        });
        Ok(Self {
            far: Some(far),
            heard,
        })
    }

    /// The far end, for a child's stdin, stdout or stderr: as many as it
    /// needs, each a copy.
    pub fn stdio(&self) -> io::Result<Stdio> {
        let far = self.far.as_ref().ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotConnected, "the terminal was handed over")
        })?;
        Ok(Stdio::from(far.try_clone()?))
    }

    /// Everything the children given it wrote, once each has closed it,
    /// within `deadline`. The test's own copy of the far end is closed
    /// first, so the end is the children's.
    #[track_caller]
    pub fn said(&mut self, deadline: Duration) -> String {
        self.far = None;
        match self.heard.recv_timeout(deadline) {
            Ok(said) => String::from_utf8_lossy(&said).into_owned(),
            Err(_) => panic!(
                "the terminal's children didn't close it within {}s",
                deadline.as_secs()
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A child given the terminal sees one, and what it writes there is
    /// read back after it ends.
    #[test]
    fn a_child_sees_a_terminal_and_is_heard() {
        let home = crate::TempDir::new("terminal");
        let mut terminal = Terminal::open().unwrap();
        let status = crate::env::command("/bin/sh", &home)
            .args(["-c", "[ -t 0 ] && [ -t 2 ] && echo heard >&2"])
            .stdin(terminal.stdio().unwrap())
            .stderr(terminal.stdio().unwrap())
            .status()
            .unwrap();
        assert!(status.success());
        assert!(terminal.said(Duration::from_secs(10)).contains("heard"));
    }
}
