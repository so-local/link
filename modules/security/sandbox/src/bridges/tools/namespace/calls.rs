//! A call a namespace is answering, from when it's read until its answer
//! is written: whether its caller still waits, the provider it reached,
//! and the memory it's held in.

use crate::bridges::tools::{calls::own_id, room::Taken, session::Session};
use serde_json::Value;
use std::sync::{Arc, Mutex};

/// Whether a call's caller waits on it.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Caller {
    Waits,
    /// It cancelled the call, and still reads the namespace's answers.
    Cancelled,
    /// It's gone, and reads nothing more.
    Left,
}

pub(super) struct Call {
    /// The ID its caller gave it.
    pub(super) id: Value,
    /// The ID its providers are given for it: another session's call to
    /// one may have the same as its caller's.
    given: Value,
    caller: tokio::sync::watch::Sender<Caller>,
    /// The provider that was sent it and hasn't answered.
    reached: Mutex<Option<Reached>>,
    /// When it was read, its bridge having just let it through.
    pub(super) since: std::time::Instant,
    /// The memory it's held in, until its last provider has it.
    held: Mutex<Option<Taken>>,
    /// The memory its providers' answers are held in.
    answers: Mutex<Vec<Taken>>,
}

struct Reached {
    session: Arc<Session>,
    /// Whether its outcome is recorded, so it's seen to its end.
    observed: bool,
    /// Whether it was told the call is cancelled.
    told: bool,
}

impl Call {
    /// The call `message` makes, held in `held`: its caller's ID is taken
    /// out of it for the one its providers are given.
    pub(super) fn of(message: &mut Value, held: Option<Taken>) -> Self {
        let given = own_id();
        Self {
            id: std::mem::replace(&mut message["id"], given.clone()),
            given,
            caller: tokio::sync::watch::Sender::new(Caller::Waits),
            reached: Mutex::default(),
            since: std::time::Instant::now(),
            held: Mutex::new(held),
            answers: Mutex::default(),
        }
    }

    pub(super) fn caller(&self) -> Caller {
        *self.caller.borrow()
    }

    /// Its caller no longer waits on it: it's `now`.
    pub(super) fn unwanted(&self, now: Caller) {
        self.caller.send_replace(now);
    }

    /// Returns once its caller no longer waits on it.
    pub(super) async fn is_unwanted(&self) {
        let mut caller = self.caller.subscribe();
        let left = caller.wait_for(|caller| *caller != Caller::Waits).await;
        // Its sender is this call's own, so it's there.
        debug_assert!(left.is_ok(), "a call outlives what waits on it");
    }

    /// Returns once its caller is gone.
    pub(super) async fn is_left(&self) {
        let mut caller = self.caller.subscribe();
        let left = caller.wait_for(|caller| *caller == Caller::Left).await;
        // Its sender is this call's own, so it's there.
        debug_assert!(left.is_ok(), "a call outlives what waits on it");
    }

    /// Its providers have all of it, so nothing of it is held any more.
    pub(super) fn delivered(&self) {
        self.held.lock().unwrap_or_else(|e| e.into_inner()).take();
    }

    /// Holds `answered`, the memory a provider's answer is held in, until
    /// it's answered itself.
    pub(super) fn holds(&self, answered: Option<Taken>) {
        let mut answers = self.answers.lock().unwrap_or_else(|e| e.into_inner());
        answers.extend(answered);
    }

    fn reached(&self) -> std::sync::MutexGuard<'_, Option<Reached>> {
        self.reached.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// It was sent to the provider `session` is of.
    pub(super) fn sent(&self, session: &Arc<Session>, observed: bool) {
        *self.reached() = Some(Reached {
            session: session.clone(),
            observed,
            told: false,
        });
    }

    /// The provider answered it, or failed to.
    pub(super) fn answered(&self) {
        self.reached().take();
    }

    /// Whether a provider was sent it, and hasn't answered.
    pub(super) fn unanswered(&self) -> bool {
        self.reached().is_some()
    }

    /// Whether it's to be seen to its end, wanted or not: a provider is
    /// applying it, and its outcome is recorded.
    pub(super) fn observed(&self) -> bool {
        self.reached().as_ref().is_some_and(|r| r.observed)
    }

    /// Tells the provider that has it, if one does, that it's cancelled,
    /// once.
    pub(super) async fn cancel(&self) {
        let session = self.reached().as_mut().and_then(|reached| {
            let told = std::mem::replace(&mut reached.told, true);
            (!told).then(|| reached.session.clone())
        });
        if let Some(session) = session {
            session
                .cancel(&self.given, "its caller no longer waits")
                .await;
        }
    }
}
