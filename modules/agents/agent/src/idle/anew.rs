//! An agent asleep started anew: tried again when its start failed, later
//! each time, and sooner when a message comes for it.

use super::*;
use crate::constants::{ANEW_AFTER, ANEW_AT_MOST, ANEW_ENDS, ANEW_FOR_A_MESSAGE};

/// A start anew asked for.
pub(super) struct Tried {
    /// The access it was for.
    access: String,
    at: Instant,
    /// How long after it the next may be, should it fail.
    wait: Duration,
}

/// What a start anew waits on.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum For {
    /// Nothing: its access changed while it slept.
    Itself,
    /// A message that came for it.
    Message,
}

impl Tried {
    /// The try after `last`, for `access`.
    fn after(last: Option<&Tried>, access: String) -> Self {
        let wait = match last {
            Some(last) if last.access == access => (last.wait * 2).min(ANEW_AT_MOST),
            _ => ANEW_AFTER,
        };
        Self {
            access,
            at: Instant::now(),
            wait,
        }
    }

    /// Whether another start is due now that `since` passed: this one
    /// `failed` so long ago, or gave no word for so long that it ended, and
    /// its wait is over, or a message came after those that waited on it.
    fn due(&self, access: &str, since: Duration, failed: Option<Duration>, what: For) -> bool {
        let ended = failed.is_some() || since >= ANEW_ENDS;
        let waited = match what {
            For::Itself => since >= self.wait,
            For::Message => failed.is_none_or(|ago| ago >= ANEW_FOR_A_MESSAGE),
        };
        self.access != access || (ended && waited)
    }
}

impl State {
    /// Whether an agent asleep is to be started anew, not woken: what its
    /// access is made from changed since its start. One started in a
    /// terminal keeps what it had until it's started again there, awake or
    /// asleep, and says so. Its start, as `lnk agent start`'s, is asked for
    /// here when it's due.
    pub(super) fn start_anew(&self, what: For) -> bool {
        let now = access(&self.sleep.agent);
        if now == self.sleep.access {
            return false;
        }
        let mut anew = self.anew.lock().unwrap_or_else(|e| e.into_inner());
        if !matches!(self.sleep.job, Job::Service { .. }) {
            if anew.as_ref().is_none_or(|tried| tried.access != now) {
                link_format::daemon::info!(
                    "{}: what it may reach changed since its start: start it again in its \
                     terminal to use that",
                    self.key
                );
                *anew = Some(Tried::after(anew.as_ref(), now));
            }
            return false;
        }
        let due = anew
            .as_ref()
            .is_none_or(|tried| tried.due(&now, tried.at.elapsed(), self.failed(), what));
        if due {
            link_format::daemon::info!(
                "{}: what it may reach changed while it slept: starting it anew",
                self.key
            );
            // What's kept from now on is this start's.
            crate::unstarted::forget(&self.sleep.agent);
            if let Err(err) = crate::service::start_anew(&self.sleep.agent) {
                link_format::daemon::warn!("{}: not started anew: {err:#}", self.key);
                crate::unstarted::failed(&self.sleep.agent, &format!("{err:#}"));
            }
            *anew = Some(Tried::after(anew.as_ref(), now));
        }
        true
    }

    /// How long ago its last start failed, when it's known to have.
    fn failed(&self) -> Option<Duration> {
        match crate::unstarted::since(&self.sleep.agent) {
            Ok(since) => since,
            Err(err) => {
                link_format::daemon::warn!("{}: {err:#}", self.key);
                None
            }
        }
    }

    /// Waits, for a message that has it started anew, until that start
    /// stops this bridge, which tells whoever sent the message, or fails:
    /// why the message isn't passed on. Messages wait one after another,
    /// so the time they wait is the start's, not each one's.
    #[expect(
        clippy::disallowed_methods,
        reason = "polls what another program's start keeps"
    )]
    pub(super) fn started_anew(&self) -> anyhow::Error {
        let anew = self.anew.lock().unwrap_or_else(|e| e.into_inner());
        let deadline = anew.as_ref().map_or_else(Instant::now, |tried| tried.at) + WAKING;
        drop(anew);
        while Instant::now() < deadline && !self.stop.load(Ordering::Relaxed) {
            if self.failed().is_some() {
                return link_format::refused(anyhow::anyhow!(
                    "what it may reach changed while it slept, and it couldn't be started anew \
                     (lnk agent show says why)"
                ));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        anyhow::anyhow!("what it may reach changed while it slept, so it's started anew")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A start that failed is tried again once its wait is over, twice as
    /// long each time up to a limit, or sooner for a message, which shares a
    /// failure it waited on; one still
    /// going never is, until it gave no word for so long; another change
    /// is tried at once.
    #[test]
    fn a_failed_start_is_tried_again_later_each_time() {
        let first = Tried::after(None, "a".into());
        let second = Duration::from_secs(1);
        assert_eq!(first.wait, ANEW_AFTER);
        let failed = Some(Duration::ZERO);
        assert!(!first.due("a", ANEW_AFTER - second, failed, For::Itself));
        assert!(first.due("a", ANEW_AFTER, failed, For::Itself));
        assert!(!first.due("a", ANEW_ENDS, failed, For::Message));
        let failed = Some(ANEW_FOR_A_MESSAGE);
        assert!(first.due("a", ANEW_FOR_A_MESSAGE, failed, For::Message));
        for what in [For::Itself, For::Message] {
            assert!(!first.due("a", ANEW_ENDS - second, None, what));
            assert!(first.due("a", ANEW_ENDS, None, what));
            assert!(first.due("b", second, None, what));
        }
        let mut last = Tried::after(Some(&first), "a".into());
        assert_eq!(last.wait, ANEW_AFTER * 2);
        for _ in 0..10 {
            last = Tried::after(Some(&last), "a".into());
        }
        assert_eq!(last.wait, ANEW_AT_MOST);
        assert_eq!(Tried::after(Some(&last), "b".into()).wait, ANEW_AFTER);
    }
}
