//! Which messages of a conversation are still to answer, and where the
//! model reads each, told from the conversation's log alone. A message
//! that waited for a turn of its own is read where that turn began.

use std::collections::{HashMap, HashSet};

use link_harness_wire::evidence::{Began, Record};

use crate::event::{self, Event};

/// A turn's first line, if `event` is one.
pub fn began(event: &Event) -> Option<&Began> {
    match &event.evidence.as_ref()?.record {
        Record::Began(began) => Some(began),
        _ => None,
    }
}

/// Whether `event` is an answer that ended its turn: the agent's, with
/// no call, not cut short.
pub fn finished(event: &Event) -> bool {
    event.role == event::ASSISTANT && event.calls.is_empty() && !event.interrupted
}

/// The last event `answer` read (one that doesn't say read every event
/// before it).
pub fn read_by(answer: &Event) -> u64 {
    match answer.seen {
        0 => answer.seq.saturating_sub(1),
        seen => seen,
    }
}

/// The messages the line `event` lets be read from it on: those a turn's
/// first line takes, and those a stop ends as they waited.
fn lets_read(event: &Event) -> &[u64] {
    match event.evidence.as_ref().map(|evidence| &evidence.record) {
        Some(Record::Began(began)) => &began.takes,
        Some(Record::Stopped { messages }) => messages,
        _ => &[],
    }
}

/// Where the model reads each message that waited: at the first line of
/// the turn that took it, or where it was stopped.
#[derive(Default)]
pub struct Places(HashMap<u64, u64>);

impl Places {
    pub fn of<'e>(events: impl IntoIterator<Item = &'e Event>) -> Self {
        let mut places = HashMap::new();
        for event in events {
            for seq in lets_read(event) {
                places.entry(*seq).or_insert(event.seq);
            }
        }
        Self(places)
    }

    /// With `takes`, as a turn takes them whose first line is `at`.
    pub fn with(mut self, takes: &[u64], at: u64) -> Self {
        for seq in takes {
            self.0.entry(*seq).or_insert(at);
        }
        self
    }

    /// Where `message` is read: none while it waits for a turn.
    pub fn place(&self, message: &Event) -> Option<u64> {
        match message.queued {
            true => self.0.get(&message.seq).copied(),
            false => Some(message.seq),
        }
    }
}

/// The messages of `events` still to answer, in the order they came: each
/// after the last one the model read before an answer that ended its turn,
/// and each that no turn took yet. None that was stopped.
pub fn waiting(events: &[Event]) -> Vec<&Event> {
    let read = events.iter().rev().find(|e| finished(e)).map_or(0, read_by);
    waiting_past(events, read)
}

/// Those of [`waiting`] the running turn answers: none that still waits
/// for a turn of its own.
pub fn answering(events: &[Event]) -> impl Iterator<Item = &Event> {
    let places = Places::of(events);
    (waiting(events).into_iter()).filter(move |message| places.place(message).is_some())
}

/// [`waiting`], once an answer has read up to `read`.
pub fn waiting_past(events: &[Event], read: u64) -> Vec<&Event> {
    let places = Places::of(events);
    let stopped: HashSet<u64> = events
        .iter()
        .filter_map(|event| match &event.evidence.as_ref()?.record {
            Record::Stopped { messages } => Some(messages),
            _ => None,
        })
        .flatten()
        .copied()
        .collect();
    events
        .iter()
        .filter(|e| e.role == event::USER && !e.stopped && !stopped.contains(&e.seq))
        .filter(|e| places.place(e).is_none_or(|place| place > read))
        .collect()
}

/// The messages answer `seq` of `events` is the first to have read: none
/// where it isn't there.
pub fn first_read(events: &[Event], seq: u64) -> impl Iterator<Item = &Event> {
    let answer = events.iter().find(|e| e.seq == seq);
    let before = events.iter().rfind(|e| e.seq < seq && finished(e));
    let (after, last) = (before.map_or(0, read_by), answer.map_or(0, read_by));
    let left: HashSet<u64> = waiting_past(events, after).iter().map(|e| e.seq).collect();
    let places = Places::of(events);
    events
        .iter()
        .filter(move |e| left.contains(&e.seq))
        .filter(move |e| places.place(e).is_some_and(|place| place <= last))
}

/// The number of the last call in `events` whose outcome nobody knows,
/// where no turn has answered since: only the owner's word goes on from
/// there.
pub fn unsettled(events: &[Event]) -> Option<u64> {
    use link_harness_wire::evidence::Outcome;
    events
        .iter()
        .rev()
        .take_while(|event| !finished(event))
        .find(|event| {
            matches!(
                event.evidence.as_ref().map(|evidence| &evidence.record),
                Some(Record::Finished {
                    outcome: Outcome::Unknown { .. },
                    ..
                })
            )
        })
        .map(|event| event.seq)
}

/// What a model is shown of `part`, events of `all`: each message that
/// waited from the line that let it be read, and none that still waits.
/// Summaries and evidence are left out.
pub fn shown(all: &[Event], part: &[Event]) -> Vec<Event> {
    let places = Places::of(all);
    let mut shown = Vec::with_capacity(part.len());
    for event in part {
        match event.role.as_str() {
            event::SUMMARY => {}
            event::EVIDENCE => {
                let read =
                    |message: &&Event| message.queued && places.place(message) == Some(event.seq);
                for seq in lets_read(event) {
                    shown.extend(all.iter().find(|e| e.seq == *seq).filter(read).cloned());
                }
            }
            _ if event.queued => {}
            _ => shown.push(event.clone()),
        }
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;
    use link_harness_wire::evidence::Evidence;

    fn message(seq: u64, queued: bool) -> Event {
        Event {
            seq,
            queued,
            ..Event::user(&format!("message {seq}"))
        }
    }

    fn answer(seq: u64, seen: u64) -> Event {
        Event {
            seq,
            seen,
            role: event::ASSISTANT.into(),
            text: format!("answer {seq}"),
            ..Event::default()
        }
    }

    fn line(seq: u64, record: Record) -> Event {
        Event {
            seq,
            role: event::EVIDENCE.into(),
            evidence: Some(Evidence::new(record).into()),
            ..Event::default()
        }
    }

    fn turn(seq: u64, takes: &[u64]) -> Event {
        line(
            seq,
            Record::Began(Began {
                turn: format!("turn {seq}"),
                number: 1,
                owners: true,
                from: None,
                standing: "owner".into(),
                takes: takes.into(),
            }),
        )
    }

    fn seqs<'e>(events: impl IntoIterator<Item = &'e Event>) -> Vec<u64> {
        events.into_iter().map(|e| e.seq).collect()
    }

    /// A queued message comes while an answer is written, and that
    /// answer's "read up to here" is past it. It waits all the same, until
    /// a turn takes it and answers.
    #[test]
    fn a_queued_message_waits_until_the_turn_that_took_it_answers() {
        let mut events = vec![
            message(1, false),
            turn(2, &[]),
            message(3, true),
            answer(4, 3),
        ];
        assert_eq!(seqs(waiting(&events)), [3]);
        assert_eq!(seqs(&shown(&events, &events)), [1, 4]);
        events.push(turn(5, &[3]));
        assert_eq!(seqs(waiting(&events)), [3], "its turn may be cut off");
        assert_eq!(seqs(&shown(&events, &events)), [1, 4, 3]);
        events.push(answer(6, 5));
        assert!(waiting(&events).is_empty());
    }

    #[test]
    fn a_stopped_message_waits_for_nothing_and_is_still_read() {
        let mut events = vec![message(1, false), message(2, false)];
        events[0].stopped = true;
        assert_eq!(seqs(waiting(&events)), [2]);
        events.push(line(3, Record::Stopped { messages: vec![2] }));
        assert!(waiting(&events).is_empty());
        assert_eq!(seqs(&shown(&events, &events)), [1, 2]);
        // One that waited as it was stopped is read from there on.
        events.push(message(4, true));
        assert_eq!(seqs(&shown(&events, &events)), [1, 2]);
        events.push(line(5, Record::Stopped { messages: vec![4] }));
        assert_eq!(seqs(&shown(&events, &events)), [1, 2, 4]);
    }

    /// One steered in after the model had read is answered next, and a
    /// message taken twice, by a turn cut off and the one after, is read
    /// once where it was taken first.
    #[test]
    fn what_came_after_the_model_read_still_waits() {
        let events = vec![message(1, false), message(2, false), answer(3, 1)];
        assert_eq!(seqs(waiting(&events)), [2]);
        let events = [message(1, true), turn(2, &[1]), turn(3, &[1])];
        assert_eq!(Places::of(&events).place(&events[0]), Some(2));
    }

    #[test]
    fn an_unknown_outcome_is_settled_by_the_next_answer() {
        use link_harness_wire::evidence::{CallRef, Outcome};
        let unknown = line(
            2,
            Record::Finished {
                call: CallRef {
                    proposal: 1,
                    ordinal: 0,
                },
                offset_ns: None,
                outcome: Outcome::Unknown {
                    reason: "lost".into(),
                },
            },
        );
        let mut events = vec![message(1, false), unknown];
        assert_eq!(unsettled(&events), Some(2));
        events.push(answer(3, 2));
        assert_eq!(unsettled(&events), None);
    }
}
