//! A question asked on the terminal by a program that put a child of its
//! own in front of it (a sandbox's proxy running its harness) reads its
//! answer, and the child is in front again after.
#![cfg(target_os = "linux")]

link_test_kit::program!(system);

use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use link_format::{Question, sentence, streams::Terminal};
use link_test_kit::{TempDir, env, process, wait};

const OBSERVED: &str = "LNK_FRONT_OBSERVED";
const CODE: &str = "qa7front";

/// Puts `group` in front of the terminal on standard input.
fn in_front(group: libc::pid_t) {
    // SAFETY: each signal set is initialized before use, and restored.
    unsafe {
        let mut blocked: libc::sigset_t = std::mem::zeroed();
        let mut before: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut blocked);
        libc::sigaddset(&mut blocked, libc::SIGTTOU);
        libc::pthread_sigmask(libc::SIG_BLOCK, &blocked, &mut before);
        assert_eq!(libc::tcsetpgrp(0, group), 0, "putting {group} in front");
        libc::pthread_sigmask(libc::SIG_SETMASK, &before, std::ptr::null_mut());
    }
}

/// Leads a session whose terminal is the pseudo-terminal the test made:
/// puts a child of its own in front of it, then asks, and writes what
/// it was answered and who is in front after. Run only by
/// [`a_question_asked_behind_a_child_in_front_reads_its_answer`].
#[test]
#[ignore = "the child of a_question_asked_behind_a_child_in_front_reads_its_answer"]
fn question_asked_behind_a_child_in_front() {
    let observed = std::path::PathBuf::from(std::env::var_os(OBSERVED).unwrap());
    let home = TempDir::new("front-child");
    let mut sleeper = env::command("sleep", home.path());
    std::os::unix::process::CommandExt::process_group(&mut sleeper, 0);
    let mut sleeper = sleeper.arg("60").spawn().unwrap();
    let group = sleeper.id() as libc::pid_t;
    in_front(group);
    let mut tty = Terminal::open().expect("the session's terminal");
    let answer = Question::code(sentence!("Allow it?"), CODE).ask_on_terminal(
        &mut tty,
        Duration::from_secs(60),
        || None,
        |_| sentence!("Answered."),
    );
    // SAFETY: reads the terminal's owner.
    let front = unsafe { libc::tcgetpgrp(0) };
    let _ = sleeper.kill();
    let _ = sleeper.wait();
    std::fs::write(
        observed,
        format!("{:?} child in front: {}", answer.ok(), front == group),
    )
    .unwrap();
}

/// A pseudo-terminal's controlling side, and its other side's path.
fn pseudo_terminal() -> (OwnedFd, std::ffi::CString) {
    // SAFETY: each call is checked before its result is used.
    unsafe {
        let master = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
        assert!(master >= 0, "posix_openpt");
        let master = OwnedFd::from_raw_fd(master);
        assert_eq!(libc::grantpt(master.as_raw_fd()), 0);
        assert_eq!(libc::unlockpt(master.as_raw_fd()), 0);
        let mut name = [0 as libc::c_char; 128];
        assert_eq!(
            libc::ptsname_r(master.as_raw_fd(), name.as_mut_ptr(), name.len()),
            0
        );
        let name = std::ffi::CStr::from_ptr(name.as_ptr()).to_owned();
        (master, name)
    }
}

#[test]
fn a_question_asked_behind_a_child_in_front_reads_its_answer() {
    use std::os::unix::process::CommandExt;
    let home = TempDir::new("front");
    let observed = home.join("observed");
    let (master, slave) = pseudo_terminal();
    let mut command = env::command(link_secretive::process::program().unwrap(), home.path());
    command
        .args([
            "--ignored",
            "--exact",
            "question_asked_behind_a_child_in_front",
            "--nocapture",
        ])
        .env(OBSERVED, &observed)
        .stdout(std::process::Stdio::null());
    // SAFETY: only async-signal-safe calls, on a path made before.
    unsafe {
        command.pre_exec(move || {
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            let fd = libc::open(slave.as_ptr(), libc::O_RDWR);
            if fd < 0 || libc::ioctl(fd, libc::TIOCSCTTY, 0) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            libc::dup2(fd, 0);
            libc::close(fd);
            Ok(())
        });
    }
    let mut child = Child(command.spawn().unwrap());
    let shown = Arc::new(Mutex::new(String::new()));
    let mut reading = std::fs::File::from(master.try_clone().unwrap());
    let kept = shown.clone();
    std::thread::spawn(move || {
        let mut buf = [0u8; 1024];
        while let Ok(n) = reading.read(&mut buf) {
            if n == 0 {
                break;
            }
            kept.lock()
                .unwrap()
                .push_str(&String::from_utf8_lossy(&buf[..n]));
        }
    });
    wait::eventually(
        "the question on the terminal",
        Duration::from_secs(30),
        || shown.lock().unwrap().contains(CODE),
    );
    std::fs::File::from(master)
        .write_all(format!("{CODE}\n").as_bytes())
        .unwrap();
    let status = wait::exited("the asker ending", &mut child.0, Duration::from_secs(30));
    assert!(status.success(), "{status:?}");
    assert_eq!(
        std::fs::read_to_string(&observed).unwrap(),
        "Some(Some(true)) child in front: true",
        "{}",
        shown.lock().unwrap()
    );
}

/// Kills the child's group when a failed assertion leaves it running.
struct Child(std::process::Child);

impl Drop for Child {
    fn drop(&mut self) {
        process::kill_group(&mut self.0);
    }
}
