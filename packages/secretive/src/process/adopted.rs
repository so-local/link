//! What a long-lived process in front of a child reaps while it runs:
//! the children handed to it as their subreaper ([`super::stand_in_front`]).
//!
//! A program's descendant whose parent ends first becomes this process's
//! child, and nothing here waits for it: each that ends would stay a
//! zombie for as long as this process runs. A [`Reaper`] reaps every
//! child left a zombie for a whole interval but the one named. A child
//! this process started itself is reaped by whatever waits for it the
//! moment it ends, so a zombie that lasts an interval is one nothing
//! waits for.

use std::time::Duration;

/// Reaps this process's abandoned zombies until dropped ([`reap_adopted`]).
pub struct Reaper {
    stop: Option<std::sync::mpsc::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// Reaps, every `interval` until the [`Reaper`] is dropped, each child of
/// this process that was already a zombie the interval before, but
/// `except` (the child this process waits for itself). Linux alone:
/// elsewhere this process is no subreaper, so nothing is handed to it.
pub fn reap_adopted(except: u32, interval: Duration) -> Reaper {
    let (stop, stopped) = std::sync::mpsc::channel::<()>();
    let thread = std::thread::Builder::new()
        .name("reap-adopted".into())
        .spawn(move || {
            let mut seen = std::collections::BTreeSet::new();
            while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
                stopped.recv_timeout(interval)
            {
                seen = reap_once(except, &seen);
            }
        })
        .ok();
    Reaper {
        stop: Some(stop),
        thread,
    }
}

impl Drop for Reaper {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Reaps each zombie child but `except` that is in `seen`, and returns
/// the zombies left: the ones to reap next time.
#[cfg(target_os = "linux")]
fn reap_once(
    except: u32,
    seen: &std::collections::BTreeSet<libc::pid_t>,
) -> std::collections::BTreeSet<libc::pid_t> {
    let mut left = std::collections::BTreeSet::new();
    for pid in super::front::children() {
        if pid as u32 == except || !zombie(pid) {
            continue;
        }
        if !seen.contains(&pid) {
            left.insert(pid);
            continue;
        }
        // SAFETY: reaps this process's own child, ended a whole interval
        // ago with nothing waiting for it; WNOHANG never blocks.
        unsafe { libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) };
    }
    left
}

#[cfg(not(target_os = "linux"))]
fn reap_once(
    _except: u32,
    _seen: &std::collections::BTreeSet<libc::pid_t>,
) -> std::collections::BTreeSet<libc::pid_t> {
    Default::default()
}

/// Whether `pid` has ended and waits to be reaped: `Z` in its status.
#[cfg(target_os = "linux")]
fn zombie(pid: libc::pid_t) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        // `pid (name) state ...`: the state follows the name's last `)`.
        stat.rfind(')')
            .and_then(|end| stat[end + 1..].split_whitespace().next())
            == Some("Z")
    })
}
