//! When a session was last used, and what uses it now.

use std::time::Instant;

use super::Session;

/// Last use and active calls share one lock, so idle cleanup never sees
/// a completed call's old timestamp without its active lease.
pub(in super::super) struct Activity {
    pub(in super::super) used: Instant,
    pub(in super::super) active: usize,
}

impl Default for Activity {
    fn default() -> Self {
        Self {
            used: Instant::now(),
            active: 0,
        }
    }
}

/// Holds a provider during review, dispatch, or source observation.
pub(in super::super) struct InFlight<'a>(pub(in super::super) &'a Session);

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        let mut activity = self
            .0
            .activity
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        activity.used = Instant::now();
        activity.active -= 1;
    }
}
