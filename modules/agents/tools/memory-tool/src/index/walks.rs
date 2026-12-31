//! The walks of a folder no watch reaches ([`Walks`]): how long until the
//! next, longer while walks find nothing, and the walk a call asks for
//! first when the last is old.

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// How the walks of a folder stand, as its writer says it.
#[derive(Default)]
pub(crate) struct Walks {
    state: Mutex<State>,
    settled: Condvar,
}

#[derive(Default)]
struct State {
    /// When the folder was last walked.
    last: Option<Instant>,
    /// Where a walk alone finds a change, how old the last may be when a
    /// call answers; none where a watch reaches the whole folder.
    stale: Option<Duration>,
    /// How many walks calls have asked for, ever.
    asked: u64,
    /// How many were asked for when the walk under way began listing: it
    /// sees what each of them wants found, and none asked for later.
    begun: u64,
    /// The last asked for whose walk is all indexed.
    settled: u64,
    /// The last asked for that no walk answers for now: indexing is
    /// paused, or the folder wasn't listed.
    given_up: u64,
}

impl State {
    fn waiting(&self, asked: u64) -> bool {
        self.settled.max(self.given_up) < asked
    }
}

impl Walks {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A walk begins listing the folder.
    pub(crate) fn begin(&self) {
        let mut state = self.state();
        state.begun = state.asked;
    }

    /// The folder was walked, what it found not indexed yet.
    pub(crate) fn listed(&self) {
        self.state().last = Some(Instant::now());
    }

    /// The writer stops for now: with `news` waiting it goes on soon, else
    /// a walk asked for won't be indexed yet, and no call waits for it.
    pub(crate) fn stop(&self, news: impl FnOnce() -> bool) {
        let mut state = self.state();
        if state.waiting(state.asked) && !news() {
            state.given_up = state.asked;
            self.settled.notify_all();
        }
    }

    /// The last walk's changes are all indexed. Where only the next finds
    /// more, `stale` is how old this one may be when a call answers.
    pub(crate) fn settle(&self, stale: Option<Duration>) {
        let mut state = self.state();
        (state.last, state.stale, state.settled) = (Some(Instant::now()), stale, state.begun);
        self.settled.notify_all();
    }

    /// Asks a walk with `walk`, for a call to wait for ([`Walks::wait`]).
    pub(crate) fn ask(&self, walk: impl FnOnce()) -> u64 {
        Self::ask_in(&mut self.state(), walk)
    }

    /// [`Walks::ask`], only where a walk alone finds a change and the last
    /// ended longer ago than [`Walks::settle`] was told a call may take.
    pub(crate) fn ask_stale(&self, walk: impl FnOnce()) -> Option<u64> {
        let mut state = self.state();
        let old = |stale| state.last.is_some_and(|last| last.elapsed() >= stale);
        let stale = state.stale.is_some_and(old);
        stale.then(|| Self::ask_in(&mut state, walk))
    }

    /// Asked under the lock, so a walk that begins sees both or neither.
    fn ask_in(state: &mut State, walk: impl FnOnce()) -> u64 {
        state.asked += 1;
        walk();
        state.asked
    }

    /// Whether a walk a call asked for isn't indexed yet.
    pub(crate) fn asked(&self) -> bool {
        let state = self.state();
        state.waiting(state.asked)
    }

    /// Waits until the walk `asked` for is indexed, `most` at the longest:
    /// whether it is.
    pub(crate) fn wait(&self, asked: u64, most: Duration) -> bool {
        let waited = self
            .settled
            .wait_timeout_while(self.state(), most, |state| state.waiting(asked));
        waited.unwrap_or_else(|e| e.into_inner()).0.settled >= asked
    }

    /// Makes the last walk `by` older: for tests.
    #[cfg(test)]
    pub(crate) fn age(&self, by: Duration) {
        let mut state = self.state();
        state.last = state.last.and_then(|last| last.checked_sub(by));
    }
}
