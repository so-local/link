//! What becomes of a message as it comes: kept once, however often it's
//! handed over, held where its conversation is, or left to a turn.

use link_connection_contract::acp::{Made, NotStarted};
use link_format::WithinExt;
use link_harness_wire::evidence::{CallRef, Outcome, Record};
use link_interactions::stops::{Holds, Number};

use super::stops::called;
use super::*;
use crate::store::Repeat;
use crate::waiting;

/// How long a message may wait once its line is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Waits {
    /// It doesn't: its turn's lease is held.
    No,
    /// Until the turn that runs reads it.
    ForARead,
    /// For a turn of its own.
    ForItsTurn,
    /// Until the owner writes: their turn finds it in the log, so it
    /// needs no mark.
    ForTheOwner,
}

/// A message as its conversation has it.
pub(super) struct Kept {
    pub event: Event,
    /// The end of its conversation then.
    pub events: Vec<Event>,
    /// Written now: false for one handed over before.
    pub new: bool,
}

impl Harness {
    /// Keeps `message` after `events`, the end of its conversation, as one
    /// that `waits`: marked first, where a crash may leave it waiting with
    /// no lease. One its conversation's stop is above says so in its own
    /// line, and waits for nothing. One kept before is given as it was.
    pub(super) fn keep_message(
        &self,
        agent: &Agent,
        thread: &Thread,
        message: &Event,
        waits: Waits,
        mut events: Vec<Event>,
    ) -> anyhow::Result<Kept> {
        if let Some(event) = self.kept_before(agent, thread, message)? {
            return Ok(Kept {
                event,
                events,
                new: false,
            });
        }
        let mut event = message.clone();
        let news = self.stops.news(agent, thread);
        event.stopped = news.holds(event.work()) == Some(Holds::Stopped);
        if !event.stopped && waits != Waits::No {
            event.queued = waits != Waits::ForARead;
            event.lasts = event.queued;
            event.marked = waits != Waits::ForTheOwner;
        }
        if event.marked
            && let Some(id) = &event.id
        {
            self.store
                .mark_waiting(agent, thread, id)
                .within("marking the message that waits")?;
        }
        self.append_next(agent, thread, &mut event, &mut events)?;
        Ok(Kept {
            event,
            events,
            new: true,
        })
    }

    /// `message` as it was kept when it was handed over before.
    fn kept_before(
        &self,
        agent: &Agent,
        thread: &Thread,
        message: &Event,
    ) -> anyhow::Result<Option<Event>> {
        let repeat = match (&message.delivery, &message.from) {
            (Some(delivery), _) => Repeat::Delivery(delivery.clone()),
            (None, Some(from))
                if thread.name().starts_with("task-") && from.starts_with("task:") =>
            {
                Repeat::From(from.clone())
            }
            _ => return Ok(None),
        };
        // Found by where its key was first said, not by reading the whole
        // conversation at every message.
        let previous = self.store.first_of(agent, thread, &repeat)?;
        if let Some(previous) = &previous {
            anyhow::ensure!(
                previous.text == message.text
                    && previous.hops == message.hops
                    && previous.from == message.from,
                "source retried a task with changed input"
            );
        }
        Ok(previous)
    }

    /// What came of `message` where its conversation is held: kept or not
    /// as why says, and nothing started. None where nothing holds it.
    pub(super) fn held(
        &self,
        agent: &Agent,
        thread: &Thread,
        message: &Event,
    ) -> anyhow::Result<Option<Asked>> {
        if self.never_given(agent, thread, message.work())? {
            let held = NotStarted::Held(Holds::NotGiven);
            return Ok(Some(Asked::NotStarted(held)));
        }
        let Some(holds) = self.stops.news(agent, thread).holds(message.work()) else {
            return Ok(None);
        };
        let (waits, asked) = match holds {
            // Its log is about to go: nothing is written there.
            Holds::Deleting => {
                return Ok(Some(Asked::NotStarted(NotStarted::Held(holds))));
            }
            Holds::Stopped => (Waits::No, NotStarted::Held(holds)),
            holds => (Waits::ForItsTurn, NotStarted::Kept(holds)),
        };
        let events = self.tail(agent, thread)?;
        let kept = self.keep_message(agent, thread, message, waits, events)?;
        if !kept.new && !kept.event.stopped && !self.waits(agent, thread, &kept.event)? {
            return Ok(Some(Asked::Repeated));
        }
        Ok(Some(Asked::NotStarted(asked)))
    }

    /// `message`, its turn's lease held: kept, unless it's `said` already.
    /// With what was read of its conversation for its turn, or else what
    /// came of it.
    pub(super) fn ready(
        &self,
        agent: &Agent,
        thread: &Thread,
        message: &Event,
        said: Option<&Event>,
        took: Took,
    ) -> anyhow::Result<(Event, Result<Read, Asked>)> {
        let not = |event: Event, why| Ok((event, Err(Asked::NotStarted(why))));
        let event = match said {
            Some(said) => said.clone(),
            None => {
                let Read { events, from } = self.tail_read(agent, thread)?;
                // A call nobody can speak for: only the owner's word goes
                // on from there.
                let unsettled = took == Took::Took
                    && !message.is_owners()
                    && waiting::unsettled(&events).is_some()
                    && !waiting::waiting(&events).iter().any(|e| e.is_owners());
                let waits = match unsettled {
                    true => Waits::ForTheOwner,
                    false => Waits::No,
                };
                let mut message = message.clone();
                // What the crashed turn left may be such a call.
                message.lasts = took == Took::Lapsed;
                let kept = self.keep_message(agent, thread, &message, waits, events)?;
                let read = Read {
                    events: kept.events,
                    from,
                };
                match (kept.new, kept.event.stopped) {
                    (true, true) => {
                        return not(kept.event, NotStarted::Held(Holds::Stopped));
                    }
                    (true, false) if unsettled => return not(kept.event, NotStarted::Unsettled),
                    (true, false) => return Ok((kept.event, Ok(read))),
                    (false, _) => kept.event,
                }
            }
        };
        let read = self.read_past(agent, thread, event.seq)?;
        if waiting::waiting(&read.events)
            .iter()
            .any(|e| e.seq == event.seq)
        {
            return Ok((event, Ok(read)));
        }
        let events = read.events;
        let place = waiting::Places::of(&events).place(&event);
        let answer = events.into_iter().find(|e| {
            waiting::finished(e) && place.is_some_and(|place| waiting::read_by(e) >= place)
        });
        match answer {
            // One handed over again was answered where it was first.
            Some(_) if said.is_none() => Ok((event, Err(Asked::Repeated))),
            Some(answer) => Ok((event, Err(Asked::Answered(Box::new(answer))))),
            // It waited, and was stopped as it did.
            None => not(event, NotStarted::Held(Holds::Stopped)),
        }
    }

    /// Whether `message`, in `thread`'s log, is still to answer.
    pub(super) fn waits(
        &self,
        agent: &Agent,
        thread: &Thread,
        message: &Event,
    ) -> anyhow::Result<bool> {
        let events = self.from(agent, thread, message.seq)?;
        Ok(waiting::waiting(&events)
            .iter()
            .any(|e| e.seq == message.seq))
    }

    /// `thread`'s last events, from the one numbered `seq` at the latest.
    pub(super) fn from(
        &self,
        agent: &Agent,
        thread: &Thread,
        seq: u64,
    ) -> anyhow::Result<Vec<Event>> {
        Ok(self.read_past(agent, thread, seq)?.events)
    }

    /// [`Self::from`], as a [`Read`].
    pub(super) fn read_past(
        &self,
        agent: &Agent,
        thread: &Thread,
        seq: u64,
    ) -> anyhow::Result<Read> {
        let read = self.tail_read(agent, thread)?;
        Ok(match read.from > seq {
            true => Read {
                events: self.store.read_from(agent, thread, seq)?,
                from: seq,
            },
            false => read,
        })
    }

    /// Gives up each call `thread`'s log shows sent with no answer yet, so
    /// no later yes runs one the owner's new message didn't know of. That
    /// message is in the log already, so one that can't be given up is said
    /// and keeps nothing back.
    pub(super) fn give_up_out(&self, agent: &Agent, thread: &Thread) {
        let give_up = || {
            if self.stops.approvals(agent).is_none() {
                return Ok(());
            }
            let events = self.tail(agent, thread)?;
            let given = out(&events);
            let mut failed = None;
            for (turn, call) in &given {
                if let Err(err) = self.give_up(agent, thread, turn, *call) {
                    failed.get_or_insert(err);
                }
            }
            if let Some(err) = failed {
                return Err(err);
            }
            if given.is_empty() {
                return Ok(());
            }
            // One that ended meanwhile may have been let go of before it was
            // given up.
            let events = self.tail(agent, thread)?;
            let still = out(&events);
            for (turn, call) in given.iter().filter(|call| !still.contains(call)) {
                self.forget_given_up(agent, thread, turn, *call)?;
            }
            Ok(())
        };
        link_format::Reported::reported(give_up(), "end what the turn still asks its owner");
    }

    /// The number a message that `made` started may go on under: that of
    /// the call which made it, by that call's own log. Or why it doesn't
    /// start.
    pub fn made(&self, agent: &Agent, made: &Made) -> anyhow::Result<Result<Number, NotStarted>> {
        let key = (made.call.clone(), made.job.clone());
        if let Some(number) = self.stops.made(&key) {
            return Ok(Ok(number));
        }
        let Some((turn, call)) = called(&made.call) else {
            return Ok(Err(NotStarted::NeverMade));
        };
        let parent = Thread::new(&made.thread)?;
        let events = off_runtime(|| self.store.read_from(agent, &parent, call.proposal))?;
        let proposed = events
            .first()
            .and_then(|e| Some(&e.evidence.as_ref()?.record));
        let theirs = matches!(proposed, Some(Record::Proposed(p)) if p.attempt == turn)
            && events.first().is_some_and(|e| e.seq == call.proposal);
        if !theirs {
            return Ok(Err(NotStarted::NeverMade));
        }
        let ended = events
            .iter()
            .find_map(|event| match &event.evidence.as_ref()?.record {
                Record::Finished {
                    call: of, outcome, ..
                } if *of == call => Some((event, outcome)),
                _ => None,
            });
        match ended {
            None => return Ok(Err(NotStarted::NotYet)),
            Some((event, Outcome::Completed { .. })) if event.text.contains(&made.job) => {}
            Some(_) => return Ok(Err(NotStarted::NeverMade)),
        }
        let Some(number) = off_runtime(|| self.number_of(agent, &parent, turn, call))? else {
            return Ok(Err(NotStarted::NeverMade));
        };
        self.stops.found_made(key, number);
        Ok(Ok(number))
    }

    /// The number the turn `turn` that made `call` began under.
    fn number_of(
        &self,
        agent: &Agent,
        thread: &Thread,
        turn: &str,
        call: CallRef,
    ) -> anyhow::Result<Option<Number>> {
        let of = |events: &[Event]| {
            let its = events
                .iter()
                .filter_map(waiting::began)
                .find(|b| b.turn == turn);
            its.map(|began| Number(began.number))
        };
        // Most began a few events before their call.
        let near = call.proposal.saturating_sub(NEAR).max(1);
        let events = self.store.read_from(agent, thread, near)?;
        match of(&events) {
            Some(number) => Ok(Some(number)),
            None => Ok(of(&self.store.read(agent, thread)?)),
        }
    }
}

/// How many events before a call its turn's first line is looked for
/// before the whole log is read.
const NEAR: u64 = 64;

/// The calls of the last turn in `events` that were sent and have no
/// answer, and the turn that made each.
pub(super) fn out(events: &[Event]) -> Vec<(&str, CallRef)> {
    let (mut sent, mut ended, mut found) = (Vec::new(), Vec::new(), Vec::new());
    for event in events.iter().rev() {
        match event.evidence.as_ref().map(|evidence| &evidence.record) {
            Some(Record::Finished { call, .. }) => ended.push(*call),
            Some(Record::Dispatched { call, .. }) if !ended.contains(call) => sent.push(*call),
            Some(Record::Proposed(proposal)) => {
                let its = sent.iter().filter(|call| call.proposal == event.seq);
                found.extend(its.map(|call| (proposal.attempt.as_str(), *call)));
            }
            Some(Record::Began(_)) => break,
            _ => {}
        }
    }
    found
}
