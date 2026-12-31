//! Whether a started harness answers: how long a start waits, and the
//! polls of its health check until it does.

use std::time::{Duration, Instant};

use crate::status::ports_speak;

/// How long a start waits for its harness to answer: as long as its
/// adapter says it may take (`Launch::wait_secs`), up to ten minutes.
pub(super) fn start_wait(launch: &link_harness_contract::harness::Launch) -> Duration {
    launch.wait().min(Duration::from_secs(600))
}

/// How often a start looks whether a port of its harness answers.
const LOOK: Duration = Duration::from_millis(25);

/// How long after a check that failed, though a port answers, the next is.
const AGAIN: Duration = Duration::from_millis(250);

/// How long between checks while no port answers: a harness with none says
/// it's up by its check alone.
const UNHEARD: Duration = Duration::from_secs(2);

/// Whether check `health` succeeds within `wait`. Each check makes a whole
/// sandbox, so a harness with `ports` has its first as one of them
/// answers, and one without has it at once.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a starting agent until it answers"
)]
pub(crate) fn answers_within(
    mut health: impl FnMut() -> bool,
    ports: &[u16],
    wait: Duration,
) -> bool {
    let start = Instant::now();
    // When the last check ended, else when a harness with ports started.
    let mut last = (!ports.is_empty()).then_some(start);
    let mut checked = false;
    while start.elapsed() < wait {
        let due = last.is_none_or(|last| {
            last.elapsed() >= UNHEARD
                || ((!checked || last.elapsed() >= AGAIN) && ports_speak(ports))
        });
        if due {
            if health() {
                return true;
            }
            checked = true;
            last = Some(Instant::now());
        }
        std::thread::sleep(LOOK);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// Serves a port that closes its first `silent` connections unanswered,
    /// as a proxy does before its harness listens, and answers the rest:
    /// the port, and whether it answered yet.
    fn port(silent: usize) -> (u16, std::sync::Arc<std::sync::atomic::AtomicBool>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let spoke = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let speaks = spoke.clone();
        std::thread::spawn(move || {
            for (n, taken) in listener.incoming().enumerate() {
                let mut taken = taken.unwrap();
                if n >= silent {
                    speaks.store(true, std::sync::atomic::Ordering::SeqCst);
                    let asked = taken.read(&mut [0; 256]).unwrap();
                    assert!(asked > 0);
                    taken.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
                }
            }
        });
        (port, spoke)
    }

    /// A harness's check makes a whole sandbox, so one with a port isn't
    /// checked until the port answers, and then at once.
    #[test]
    fn a_harness_is_checked_once_its_port_answers() {
        let (port, spoke) = port(3);
        let mut checks = 0;
        let answered = answers_within(
            || {
                checks += 1;
                spoke.load(std::sync::atomic::Ordering::SeqCst)
            },
            &[port],
            Duration::from_secs(30),
        );
        assert!(answered);
        assert_eq!(checks, 1);
    }

    /// One with no port says it's up by its check alone, asked at once.
    #[test]
    fn a_harness_with_no_port_is_checked_at_once() {
        let mut checks = 0;
        let up = answers_within(
            || {
                checks += 1;
                true
            },
            &[],
            Duration::from_secs(30),
        );
        assert!(up);
        assert_eq!(checks, 1);
    }
}
