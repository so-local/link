//! Whether a started harness answers: how long a start waits, and the
//! polls of its health check until it does.

use std::time::{Duration, Instant};

use crate::status::ports_speak;

/// How long a start waits for its harness to answer: as long as its
/// adapter says it may take (`Launch::wait_secs`), up to ten minutes.
pub(super) fn start_wait(launch: &link_harness_contract::harness::Launch) -> Duration {
    launch.wait().min(Duration::from_secs(600))
}

/// Whether health check `health` succeeds within `wait`: every 2 s, and
/// within half a second of one of `ports` answering. `polled` hears each
/// poll's count, a poll every 250 ms.
#[expect(
    clippy::disallowed_methods,
    reason = "polls a starting agent until it answers"
)]
pub(crate) fn answers_within(
    health: &link_agent::adapter::Step,
    ports: &[u16],
    wait: Duration,
    mut polled: impl FnMut(u32),
) -> bool {
    let start = Instant::now();
    let mut checked: Option<Instant> = None;
    let mut polls = 0u32;
    while start.elapsed() < wait {
        let due = checked.is_none_or(|at| {
            at.elapsed() >= Duration::from_secs(2)
                || (at.elapsed() >= Duration::from_millis(500) && ports_speak(ports))
        });
        if due {
            checked = Some(Instant::now());
        }
        if due && health.succeeds() {
            return true;
        }
        polls += 1;
        polled(polls);
        std::thread::sleep(Duration::from_millis(250));
    }
    false
}
