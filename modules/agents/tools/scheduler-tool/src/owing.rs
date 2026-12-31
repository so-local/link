//! Changed schedules a runner for many agents still has to take up.

use std::time::{Duration, Instant};

/// An agent whose runner didn't start, or stopped by itself, or whose
/// changed schedules couldn't be taken up: when it's tried again, each wait
/// twice the last.
pub struct Retry {
    pub at: Instant,
    pub wait: Duration,
}

impl Retry {
    /// The try after `last`, if there was one, counted from `now`.
    pub fn after(last: Option<&Retry>, now: Instant) -> Self {
        let limits = link_scheduler_tool::limits();
        let wait = last.map_or(limits.look_every(), |last| {
            (last.wait * 2).min(limits.look_at_most())
        });
        Self {
            at: now + wait,
            wait,
        }
    }
}

/// Why changed schedules aren't all taken up yet.
pub enum Owing {
    /// Some are being fired: tried once a firing ended, `ended` having
    /// when it was looked at.
    Firing { ended: u64 },
    /// They couldn't be.
    Failed(Retry),
}

impl Owing {
    /// Whether to try again at `now`, `ended` firings having ended.
    pub fn due(&self, ended: u64, now: Instant) -> bool {
        match self {
            Self::Firing { ended: seen } => *seen != ended,
            Self::Failed(retry) => now >= retry.at,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One that waits for a firing reads nothing until one ends, and one
    /// that failed is tried less and less often.
    #[test]
    fn what_is_owed_is_tried_only_when_it_may_go() {
        let now = Instant::now();
        let firing = Owing::Firing { ended: 3 };
        assert!(!firing.due(3, now + Duration::from_secs(3600)));
        assert!(firing.due(4, now));
        let first = Retry::after(None, now);
        let second = Retry::after(Some(&first), now);
        assert_eq!(second.wait, first.wait * 2);
        let failed = Owing::Failed(second);
        assert!(!failed.due(9, now + first.wait));
        assert!(failed.due(0, now + first.wait * 2));
    }
}
