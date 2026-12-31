//! The calls of a session being answered, each by an ID of its own: a client
//! picks its calls' IDs, and may pick one twice.

use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::watch;

/// An ID no other call of any server has, past the few that opening one and
/// listing its tools use.
pub(super) fn own_id() -> Value {
    static NEXT: AtomicU64 = AtomicU64::new(1000);
    json!(NEXT.fetch_add(1, Ordering::Relaxed))
}

/// Those of one session.
#[derive(Default)]
pub(super) struct Calls(Mutex<Vec<Call>>);

struct Call {
    /// The ID its client gave it.
    theirs: Value,
    /// The one its server is given.
    own: Value,
    cancelled: watch::Sender<bool>,
}

/// A call being answered: no longer cancelled once it's dropped.
pub(super) struct Arrived {
    calls: Arc<Calls>,
    /// The ID its client gave it.
    pub(super) theirs: Value,
    /// The one its server is given.
    pub(super) own: Value,
    cancelled: watch::Receiver<bool>,
}

impl Drop for Arrived {
    fn drop(&mut self) {
        self.calls.calls().retain(|call| call.own != self.own);
    }
}

impl Arrived {
    /// Returns once its client cancels it.
    pub(super) async fn is_cancelled(&self) {
        let mut cancelled = self.cancelled.clone();
        if cancelled.wait_for(|cancelled| *cancelled).await.is_err() {
            // It's answered, so nobody cancels it.
            std::future::pending().await
        }
    }
}

impl Calls {
    fn calls(&self) -> MutexGuard<'_, Vec<Call>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The call `message` arrived, its ID taken out for one of its own:
    /// cancelled ([`Self::cancelled`]) until what this returns is dropped.
    pub(super) fn arrived(self: &Arc<Self>, message: &mut Value) -> Arrived {
        let own = own_id();
        let theirs = std::mem::replace(&mut message["id"], own.clone());
        let (sender, cancelled) = watch::channel(false);
        self.calls().push(Call {
            theirs: theirs.clone(),
            own: own.clone(),
            cancelled: sender,
        });
        Arrived {
            calls: self.clone(),
            theirs,
            own,
            cancelled,
        }
    }

    /// The client cancelled its call `theirs`: while that asks, its question
    /// goes with it. Gives the IDs its server may have it by, to be told
    /// there: none for a call that's answered, and each for an ID it gave
    /// more than one.
    pub(super) fn cancelled(&self, theirs: &Value) -> Vec<Value> {
        let calls = self.calls();
        let its = calls.iter().filter(|call| call.theirs == *theirs);
        its.map(|call| {
            call.cancelled.send_replace(true);
            call.own.clone()
        })
        .collect()
    }
}
