//! What a turn leaves as it ends: the messages it was stopped at, the
//! ones that still wait, and the marks no one needs any more.

use std::collections::HashSet;

use link_harness_wire::evidence::Record;
use link_interactions::stops::Holds;

use super::beginning::Begun;
use super::*;
use crate::waiting::{self, Places};

impl Harness {
    /// What the turn `begun` leaves in `thread`, before it lets its lease
    /// go, by `since`, all that came after its first line. It had read up
    /// to `read`; `ended`, it was asked to end. What it had read then is
    /// stopped, unless its conversation was only paused: that waits, and
    /// is marked as each message that still waits is.
    pub(super) fn leave(
        &self,
        agent: &Agent,
        thread: &Thread,
        begun: &Begun,
        since: Vec<Event>,
        (read, ended): (u64, bool),
    ) -> anyhow::Result<()> {
        let news = self.stops.news(agent, thread);
        // The log goes with the conversation.
        if news.deleting.is_some() {
            return Ok(());
        }
        let mut events = begun.took.clone();
        events.push(begun.line.clone());
        events.extend(since);
        let places = Places::of(&events);
        let held = news.holds(begun.work).is_some();
        let stopped: Vec<u64> = waiting::waiting(&events)
            .into_iter()
            .filter(|message| match news.holds(message.work()) {
                Some(holds) => holds == Holds::Stopped,
                None => ended && !held && places.place(message).is_some_and(|place| place <= read),
            })
            .map(|message| message.seq)
            .collect();
        if !stopped.is_empty() {
            let mut event = beginning::evidence(Record::Stopped { messages: stopped });
            self.append_by(agent, thread, begun, &mut event, &mut events)?;
        }
        let mut left = HashSet::new();
        for message in waiting::waiting(&events) {
            self.mark(agent, thread, message)?;
            left.insert(message.seq);
        }
        // One it took may have been marked since it came, as this
        // harness's last one ended.
        let marked = |message: &&Event| message.marked || message.seq < begun.at;
        for message in events
            .iter()
            .filter(|e| e.role == event::USER)
            .filter(marked)
        {
            if !left.contains(&message.seq) {
                self.unmark(agent, thread, message)?;
            }
        }
        Ok(())
    }

    /// All that came in `thread` after event `seq`: none where it can't
    /// be read, which is logged.
    pub(super) fn since(&self, agent: &Agent, thread: &Thread, seq: u64) -> Option<Vec<Event>> {
        off_runtime(|| self.store.read_from(agent, thread, seq + 1))
            .inspect_err(|err| {
                crate::warn!(crate::said::in_chat(agent, thread) => "reading what came as it ended: {err:#}");
            })
            // Logged above.
            .ok()
    }

    /// Whether a message that joined the turn after `read` is among
    /// `events` still to answer, which nothing holds. One whose sender waits
    /// is that sender's: it takes a turn of its own.
    pub(super) fn joined(
        &self,
        agent: &Agent,
        thread: &Thread,
        events: &[Event],
        read: u64,
    ) -> bool {
        let news = self.stops.news(agent, thread);
        waiting::waiting_past(events, read)
            .into_iter()
            .filter(|e| !e.queued && news.holds(e.work()).is_none())
            .any(|e| !self.senders.wait_for(agent, thread, e))
    }
}
