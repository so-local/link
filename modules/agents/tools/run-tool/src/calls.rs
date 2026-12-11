//! The calls a session runs at once, and how one is cancelled.

use std::sync::{Condvar, Mutex};

use serde_json::Value;

/// The calls a session holds, by their request's ID: at most
/// [`link_run_tool_contract::Limits::calls_at_once`] running, the rest
/// waiting for room, each one's process group stopped when its caller
/// cancels it. Its harness keeps one session for every conversation of
/// its agent, so a call past the most waits for one to end rather than
/// being refused: one conversation's commands never take another's turn
/// away.
#[derive(Default)]
pub struct Calls {
    held: Mutex<std::collections::HashMap<String, Call>>,
    /// Told whenever a call ends or is cancelled, so a waiting one looks
    /// again.
    room: Condvar,
}

/// A call held: whether it's still waiting for room, its command's
/// process group once it started, and whether its caller cancelled it.
#[derive(Default)]
pub(crate) struct Call {
    waiting: bool,
    pub(crate) group: Option<i32>,
    cancelled: bool,
}

/// Why a call wasn't entered.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// A call of its ID is held already.
    Duplicate,
    /// Its caller cancelled it while it waited for room.
    Cancelled,
}

impl Calls {
    pub(crate) fn running(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::HashMap<String, Call>> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether call `id` is waiting for room (tests).
    #[cfg(test)]
    pub(crate) fn waiting(&self, id: &Value) -> bool {
        self.running()
            .get(&id.to_string())
            .is_some_and(|call| call.waiting)
    }

    /// Call `id` entered, while it runs, once fewer than the most run:
    /// it waits for room until then, or until it's cancelled. Refused at
    /// once when a call of its ID is held already.
    pub(crate) fn enter(&self, id: &Value) -> Result<Entered<'_>, Refused> {
        let key = id.to_string();
        let most = link_run_tool_contract::limits().calls_at_once;
        let mut held = self.running();
        if held.contains_key(&key) {
            return Err(Refused::Duplicate);
        }
        held.insert(
            key.clone(),
            Call {
                waiting: true,
                ..Call::default()
            },
        );
        loop {
            let running = held.values().filter(|call| !call.waiting).count();
            let call = held
                .get_mut(&key)
                .expect("a held call stays until it leaves");
            if call.cancelled {
                held.remove(&key);
                return Err(Refused::Cancelled);
            }
            if running < most {
                call.waiting = false;
                return Ok(Entered { calls: self, key });
            }
            held = self.room.wait(held).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Call `id` cancelled: its process group, once started, killed, and
    /// a call still waiting for room told to stop waiting.
    pub(crate) fn cancel(&self, id: &Value) {
        if let Some(call) = self.running().get_mut(&id.to_string()) {
            call.cancelled = true;
            if let Some(group) = call.group {
                kill_group(group);
            }
        }
        self.room.notify_all();
    }
}

/// A call entered in [`Calls`], left when dropped.
pub(crate) struct Entered<'a> {
    calls: &'a Calls,
    key: String,
}

impl Entered<'_> {
    /// Its command started as process group `group`, which a cancel now
    /// kills: whether it was cancelled already, and so is to be killed.
    pub(crate) fn started(&self, group: i32) -> bool {
        let mut held = self.calls.running();
        let call = held.entry(self.key.clone()).or_default();
        call.group = Some(group);
        call.cancelled
    }

    /// Its command's group about to be reaped: no cancel names it after.
    pub(crate) fn ending(&self) {
        if let Some(call) = self.calls.running().get_mut(&self.key) {
            call.group = None;
        }
    }
}

impl Drop for Entered<'_> {
    fn drop(&mut self) {
        self.calls.running().remove(&self.key);
        self.calls.room.notify_all();
    }
}

/// SIGKILL to process group `group`; never group 1 or below, since
/// `kill(-1)` is every process.
pub(crate) fn kill_group(group: i32) {
    if group > 1 {
        // SAFETY: a signal to a process group a child of ours leads.
        unsafe { libc::kill(-group, libc::SIGKILL) };
    }
}
