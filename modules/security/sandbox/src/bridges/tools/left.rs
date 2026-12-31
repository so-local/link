//! The calls whose callers left, each followed to its answer: for so long,
//! and so many for each agent. A tool may still be at work on one, and one
//! that never answers would keep its server for good.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::oneshot;

use crate::constants::{CALL_FOLLOWED, MOST_CALLS_LEFT};

/// Those of every agent on one bridge.
pub(in crate::bridges) struct Left {
    most: usize,
    lasts: Duration,
    /// The longest left first.
    calls: Mutex<VecDeque<Call>>,
}

struct Call {
    agent: String,
    /// Dropped, it's followed no more.
    follows: oneshot::Sender<()>,
}

impl Default for Left {
    fn default() -> Self {
        Self::of(MOST_CALLS_LEFT, CALL_FOLLOWED)
    }
}

impl Left {
    /// At most `most` for each agent, for as long as `lasts`.
    pub(super) fn of(most: usize, lasts: Duration) -> Self {
        let calls = Mutex::default();
        Self { most, lasts, calls }
    }

    fn calls(&self) -> MutexGuard<'_, VecDeque<Call>> {
        self.calls.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl super::Tools {
    /// Who follows its calls once their callers leave: its agent's own count.
    pub(super) fn follower(&self) -> Follower {
        let agent = self.asking.as_ref().map(|asking| &asking.id);
        Follower {
            left: self.left.clone(),
            agent: agent.unwrap_or(&self.sandbox).clone(),
        }
    }
}

/// Where a call of `agent` counts once its caller leaves.
pub(super) struct Follower {
    pub(super) left: Arc<Left>,
    pub(super) agent: String,
}

impl Follower {
    /// Its caller just left: returns once it's followed no more, with why.
    pub(super) async fn over(&self) -> String {
        let Left { most, lasts, .. } = *self.left;
        let (follows, mut dropped) = oneshot::channel();
        {
            let mut calls = self.left.calls();
            // One answered meanwhile counts no more.
            calls.retain(|call| !call.follows.is_closed());
            calls.push_back(Call {
                agent: self.agent.clone(),
                follows,
            });
            if calls.iter().filter(|c| c.agent == self.agent).count() > most {
                let oldest = calls.iter().position(|c| c.agent == self.agent);
                drop(oldest.and_then(|oldest| calls.remove(oldest)));
            }
        }
        match tokio::time::timeout(lasts, &mut dropped).await {
            Ok(_) => format!("{most} more recent calls of {} wait like it", self.agent),
            Err(_) => format!("it had no answer for {} minutes", lasts.as_secs() / 60),
        }
    }
}
