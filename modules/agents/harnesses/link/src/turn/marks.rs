//! Conversations a harness marks while a turn of theirs summarizes or
//! a goal of theirs is pursued ([`Marks`]), each mark let go when its
//! guard drops ([`Released`]).

use std::collections::hash_map::Entry;

use crate::agent::{Agent, Thread};

/// Whose conversation, and which: its agent's owner and ID, and its thread.
type Key = (String, String, Thread);

/// Conversations marked, by their agent's owner and ID and their
/// thread, in one harness: those whose turn summarizes after its answer
/// until its lease is let go (a message that comes meanwhile waits for a
/// turn of its own, since the answer it would join is given), and those
/// whose goal is pursued.
#[derive(Default)]
pub(super) struct Marks {
    /// Each with the last event its turn looked through for a message
    /// steered in ([`Self::looked`]), once it has.
    marked: std::sync::Mutex<std::collections::HashMap<Key, Option<u64>>>,
    /// Told each time a mark is let go, as every turn lets its own go once
    /// its lease is: what a message waiting for a turn to end waits for.
    let_go: tokio::sync::Notify,
}

impl Marks {
    fn key(agent: &Agent, thread: &Thread) -> Key {
        (agent.owner().into(), agent.id().into(), thread.clone())
    }

    fn set(&self) -> std::sync::MutexGuard<'_, std::collections::HashMap<Key, Option<u64>>> {
        self.marked.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Marked for `thread`, until [`Self::release`]: as it was, when it
    /// already is.
    pub(super) fn mark(&self, agent: &Agent, thread: &Thread) {
        self.set().entry(Self::key(agent, thread)).or_default();
    }

    /// Marked for `thread` until the guard is dropped; none when it
    /// already was.
    pub(super) fn take<'a>(&'a self, agent: &'a Agent, thread: &'a Thread) -> Option<Released<'a>> {
        let taken = match self.set().entry(Self::key(agent, thread)) {
            Entry::Occupied(_) => false,
            Entry::Vacant(vacant) => {
                vacant.insert(None);
                true
            }
        };
        // Made only when taken: dropped, it lets the mark go.
        taken.then(|| Released(self, agent, thread))
    }

    /// The turn that marked `thread` looked through its events up to
    /// `seq` for a message steered in, and answers none after it.
    pub(super) fn looked(&self, agent: &Agent, thread: &Thread, seq: u64) {
        if let Some(looked) = self.set().get_mut(&Self::key(agent, thread)) {
            *looked = Some(seq);
        }
        self.let_go.notify_waiters();
    }

    pub(super) fn release(&self, agent: &Agent, thread: &Thread) {
        self.set().remove(&Self::key(agent, thread));
        self.let_go.notify_waiters();
    }

    /// Has every waiting message look again: one was given its answer.
    pub(super) fn wake(&self) {
        self.let_go.notify_waiters();
    }

    /// One wait for a conversation's turn to end, begun before its lease
    /// is asked for so an end in between isn't missed.
    pub(super) fn waiting(&self) -> tokio::sync::futures::Notified<'_> {
        self.let_go.notified()
    }

    /// Whose turn answers the message kept as event `seq` of `thread`.
    pub(super) fn whose(&self, agent: &Agent, thread: &Thread, seq: u64) -> Whose {
        match self.set().get(&Self::key(agent, thread)) {
            None => Whose::Running,
            Some(None) => Whose::Unknown,
            Some(Some(looked)) if seq > *looked => Whose::Own,
            Some(Some(_)) => Whose::Running,
        }
    }
}

/// Whose turn answers a message that came while a turn ran.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Whose {
    /// The running turn, which reads it at its next round or looks for it
    /// before it ends.
    Running,
    /// Not known yet: the running turn has answered, and is about to look
    /// for one last message.
    Unknown,
    /// A turn of its own: the running one answers none that late.
    Own,
}

/// Releases its conversation's [`Marks`] mark when dropped.
pub(crate) struct Released<'a>(
    pub(super) &'a Marks,
    pub(super) &'a Agent,
    pub(super) &'a Thread,
);

impl Drop for Released<'_> {
    fn drop(&mut self) {
        self.0.release(self.1, self.2);
    }
}
