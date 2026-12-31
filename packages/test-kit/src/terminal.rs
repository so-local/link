//! A terminal for a child: a pseudo-terminal pair, its far end handed to
//! the child as stdin or stderr, so the child asks and signs in as it
//! does in front of a person, and its near end read back by the test.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::process::Stdio;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

/// A pseudo-terminal: what the child is given, and what it wrote there.
pub struct Terminal {
    far: Option<File>,
    /// Where [`Terminal::types`] writes.
    keys: File,
    /// Everything written to the far end, sent once every copy of it is
    /// closed. The near end is read as it's written: macOS drops what's
    /// unread when the last far end closes, which Linux keeps.
    heard: mpsc::Receiver<Vec<u8>>,
    /// The same, as it comes.
    shown: Arc<Mutex<Vec<u8>>>,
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
        let keys = near.try_clone()?;
        let (tell, heard) = mpsc::channel();
        let shown = Arc::new(Mutex::new(Vec::new()));
        let showing = shown.clone();
        std::thread::spawn(move || {
            let mut near = near;
            let mut buf = [0; 4096];
            // Done at the end, or the error Linux and macOS give once every
            // far end is closed.
            while let Ok(n @ 1..) = near.read(&mut buf) {
                showing.lock().unwrap().extend_from_slice(&buf[..n]);
            }
            let said = std::mem::take(&mut *showing.lock().unwrap());
            let _ = tell.send(said);
        });
        Ok(Self {
            far: Some(far),
            keys,
            heard,
            shown,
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

    /// Types `lines`, as a person does, before the child given it as stdin
    /// asks or while it waits: it reads one line for each question.
    pub fn types(&mut self, lines: &[&str]) -> io::Result<()> {
        lines
            .iter()
            .try_for_each(|line| self.keys.write_all(format!("{line}\n").as_bytes()))
    }

    /// Waits until `words` are on the terminal, within `deadline`.
    #[track_caller]
    pub fn shows(&self, words: &str, deadline: Duration) {
        let shown = || String::from_utf8_lossy(&self.shown.lock().unwrap()).into_owned();
        crate::wait::eventually(&format!("the terminal showing {words:?}"), deadline, || {
            let shown = shown();
            shown.contains(words).then_some(()).ok_or(shown)
        });
    }

    /// Types `line` once the terminal echoes nothing, as it does while a
    /// hidden answer is read, within `deadline`.
    #[track_caller]
    pub fn types_hidden(&mut self, line: &str, deadline: Duration) {
        crate::wait::eventually("the terminal's echo turned off", deadline, || {
            // SAFETY: plain data, written by `tcgetattr` before it's read.
            let mut now: libc::termios = unsafe { std::mem::zeroed() };
            // SAFETY: a descriptor this terminal owns, and a valid output.
            let read = unsafe { libc::tcgetattr(self.keys.as_raw_fd(), &mut now) };
            if read != 0 {
                return Err(io::Error::last_os_error().to_string());
            }
            match now.c_lflag & libc::ECHO {
                0 => Ok(()),
                _ => Err("it echoes".to_string()),
            }
        });
        self.types(&[line]).unwrap();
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

    #[test]
    fn a_child_reads_a_typed_line_for_each_question() {
        let home = crate::TempDir::new("terminal-typed");
        let mut terminal = Terminal::open().unwrap();
        terminal.types(&["yes", "no"]).unwrap();
        let output = crate::env::command("/bin/sh", &home)
            .args(["-c", "read first; read second; echo $second $first"])
            .stdin(terminal.stdio().unwrap())
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout), "no yes\n");
    }

    #[test]
    fn a_question_is_waited_for_before_its_answer_is_typed() {
        let home = crate::TempDir::new("terminal-shows");
        let mut terminal = Terminal::open().unwrap();
        let mut child = crate::env::command("/bin/sh", &home)
            .args(["-c", "echo really? >&2; read answer; [ $answer = yes ]"])
            .stdin(terminal.stdio().unwrap())
            .stderr(terminal.stdio().unwrap())
            .spawn()
            .unwrap();
        terminal.shows("really?", Duration::from_secs(10));
        terminal.types(&["yes"]).unwrap();
        assert!(crate::wait::exited("the shell", &mut child, Duration::from_secs(10)).success());
    }

    /// A hidden answer is typed only once it isn't echoed.
    #[test]
    fn a_hidden_line_is_not_echoed() {
        let home = crate::TempDir::new("terminal-hidden");
        let mut terminal = Terminal::open().unwrap();
        let mut command = crate::env::command("/bin/sh", &home);
        command
            .args([
                "-c",
                "echo name?; read name; echo key?; stty -echo; read key; stty echo; echo $name",
            ])
            .stdin(terminal.stdio().unwrap())
            .stdout(terminal.stdio().unwrap());
        let child = crate::process::ChildGroup::spawn(&mut command).unwrap();
        drop(command);
        let limit = Duration::from_secs(10);
        terminal.shows("name?", limit);
        terminal.types(&["ada"]).unwrap();
        terminal.shows("key?", limit);
        terminal.types_hidden("made-up", limit);
        let said = terminal.said(limit);
        drop(child);
        assert!(said.contains("ada") && !said.contains("made-up"), "{said}");
    }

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
