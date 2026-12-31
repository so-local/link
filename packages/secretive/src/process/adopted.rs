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

/// Reaps this process's abandoned zombies until finished ([`reap_adopted`]).
/// Call [`Self::finish`] to join it and receive any discovery or wait error.
#[must_use = "finish the reaper to receive its I/O outcome"]
pub struct Reaper {
    stop: Option<std::sync::mpsc::Sender<()>>,
    thread: Option<std::thread::JoinHandle<std::io::Result<()>>>,
    report: Box<dyn Fn(std::io::Error) + Send>,
}

/// Reaps, every `interval` until the [`Reaper`] is dropped, each child of
/// this process that was already a zombie the interval before, but
/// `except` (the child this process waits for itself). Linux alone:
/// elsewhere this process is no subreaper, so nothing is handed to it. An
/// error is the thread not starting; later errors reach [`Reaper::finish`].
/// An implicit drop instead gives a later error to `report`.
pub fn reap_adopted(
    except: u32,
    interval: Duration,
    report: impl Fn(std::io::Error) + Send + 'static,
) -> std::io::Result<Reaper> {
    let (stop, stopped) = std::sync::mpsc::channel::<()>();
    std::thread::Builder::new()
        .name("reap-adopted".into())
        .spawn(move || {
            let mut seen = std::collections::BTreeSet::new();
            while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
                stopped.recv_timeout(interval)
            {
                seen = reap_once(except, &seen)?;
            }
            Ok(())
        })
        .map(|thread| Reaper {
            stop: Some(stop),
            thread: Some(thread),
            report: Box::new(report),
        })
}

impl Reaper {
    /// Stops the reaper, joins it and returns its I/O outcome. A thread
    /// panic still continues on this thread, as it did before.
    pub fn finish(mut self) -> std::io::Result<()> {
        self.join()
    }

    fn join(&mut self) -> std::io::Result<()> {
        drop(self.stop.take());
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        match thread.join() {
            Ok(outcome) => outcome,
            Err(panic) => {
                if !std::thread::panicking() {
                    std::panic::resume_unwind(panic);
                }
                // The hook already reported this panic. Preserve the
                // caller's unwind rather than aborting with a second one.
                drop(panic);
                Ok(())
            }
        }
    }
}

impl Drop for Reaper {
    fn drop(&mut self) {
        if let Err(error) = self.join() {
            // An implicit drop has no result channel. Its caller owns
            // how the cleanup failure is reported, even during unwind.
            (self.report)(error);
        }
    }
}

/// Reaps each zombie child but `except` that is in `seen`, and returns
/// the zombies left: the ones to reap next time.
#[cfg(target_os = "linux")]
fn reap_once(
    except: u32,
    seen: &std::collections::BTreeSet<libc::pid_t>,
) -> std::io::Result<std::collections::BTreeSet<libc::pid_t>> {
    let mut left = std::collections::BTreeSet::new();
    for pid in super::front::children()? {
        if pid as u32 == except || !super::front::zombie(pid)? {
            continue;
        }
        if !seen.contains(&pid) {
            left.insert(pid);
            continue;
        }
        loop {
            // SAFETY: this process's own child, observed ended for a
            // whole interval. WNOHANG never blocks.
            let waited = unsafe { libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) };
            if waited >= 0 {
                if waited == 0 {
                    left.insert(pid);
                }
                break;
            }
            let error = std::io::Error::last_os_error();
            match error.raw_os_error() {
                Some(libc::EINTR) => continue,
                // Another owner reaped its child before this observation.
                Some(libc::ECHILD) => break,
                _ => {
                    return Err(super::front::at(
                        error,
                        format!("reaping adopted process {pid}"),
                    ));
                }
            }
        }
    }
    Ok(left)
}

#[cfg(not(target_os = "linux"))]
fn reap_once(
    _except: u32,
    _seen: &std::collections::BTreeSet<libc::pid_t>,
) -> std::io::Result<std::collections::BTreeSet<libc::pid_t>> {
    Ok(Default::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reaper_io_failure_reaches_finish_without_becoming_a_panic() {
        let (stop, _stopped) = std::sync::mpsc::channel();
        let reaper = Reaper {
            stop: Some(stop),
            thread: Some(std::thread::spawn(|| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "procfs refused the record",
                ))
            })),
            report: Box::new(|_| panic!("finish must return the error without reporting it")),
        };
        let error = reaper.finish().unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied);
        assert_eq!(error.to_string(), "procfs refused the record");
    }

    #[test]
    fn an_implicit_drop_reports_the_join_failure_once() {
        let (stop, _stopped) = std::sync::mpsc::channel();
        let (report, reported) = std::sync::mpsc::channel();
        let reaper = Reaper {
            stop: Some(stop),
            thread: Some(std::thread::spawn(|| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "procfs refused the record",
                ))
            })),
            report: Box::new(move |error| {
                report.send((error.kind(), error.to_string())).unwrap();
            }),
        };
        drop(reaper);
        assert_eq!(
            reported.try_recv().unwrap(),
            (
                std::io::ErrorKind::PermissionDenied,
                "procfs refused the record".to_string()
            )
        );
        assert_eq!(
            reported.try_recv().unwrap_err(),
            std::sync::mpsc::TryRecvError::Disconnected
        );
    }
}
