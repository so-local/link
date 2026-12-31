//! A step whose output is kept back says what it's doing once it has been
//! silent a while, so a first start never looks stuck.

use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use link_format::{Note, Sentence};

/// `work`, with `say` run once it has taken `after`, and each `again`
/// from then on until it ends.
fn watched<T>(
    after: Duration,
    again: Duration,
    say: impl Fn() + Send,
    work: impl FnOnce() -> T,
) -> T {
    std::thread::scope(|scope| {
        let (ended, waiting) = channel::<()>();
        scope.spawn(move || {
            let mut wait = after;
            while let Err(RecvTimeoutError::Timeout) = waiting.recv_timeout(wait) {
                say();
                wait = again;
            }
        });
        let done = work();
        drop(ended);
        done
    })
}

/// `work`, with `line` said while it takes long.
pub(super) fn said<T>(line: Sentence, work: impl FnOnce() -> T) -> T {
    let say = || link_format::aside(Note(line.clone()));
    watched(
        crate::constants::QUIET_SAID,
        crate::constants::QUIET_SAID_AGAIN,
        say,
        work,
    )
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn only_a_step_that_takes_long_says_what_it_is_doing() {
        let hour = Duration::from_secs(3600);
        let said = AtomicUsize::new(0);
        let say = || {
            said.fetch_add(1, Ordering::SeqCst);
        };
        watched(hour, hour, say, || ());
        assert_eq!(said.load(Ordering::SeqCst), 0);

        // It ends only once it has been said twice.
        let (tell, told) = channel();
        let soon = Duration::from_millis(1);
        watched(
            soon,
            soon,
            move || tell.send(()).unwrap_or_default(),
            || {
                for _ in 0..2 {
                    told.recv_timeout(Duration::from_secs(30)).unwrap();
                }
            },
        );
    }
}
