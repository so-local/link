//! A turn's first line: the messages it answers, the number it goes on
//! under, and what a turn before it left undone.

use link_connection_contract::acp::NotStarted;
use link_harness_wire::evidence::{Began, Evidence, Record};
use link_interactions::stops::{Holds, Number, Work as Made};

use super::*;
use crate::waiting::{self, Places};

/// Another turn began after this one, which so has ended: it lost its
/// lease, and writes nothing more.
#[derive(Debug)]
pub(super) struct Overtaken;

impl std::fmt::Display for Overtaken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("another turn took this conversation over")
    }
}

impl std::error::Error for Overtaken {}

/// A turn in its conversation's log.
#[derive(Clone, Debug)]
pub(super) struct Begun {
    /// Its name, which each of its calls says.
    pub name: String,
    /// The number of its first line.
    pub at: u64,
    /// What it goes on under.
    pub work: Made,
    /// Its first line, and the messages it took there: every one it
    /// answers but those that join it.
    pub line: Event,
    pub took: Vec<Event>,
}

impl Begun {
    /// The first message it answers, by its number in the log.
    pub(super) fn least(&self) -> u64 {
        self.took.first().map_or(self.at, |message| message.seq)
    }

    /// An error once `events` hold another turn's first line after its
    /// own.
    pub(super) fn goes_on(&self, events: &[Event]) -> anyhow::Result<()> {
        let after = events.iter().rev().take_while(|e| e.seq > self.at);
        match after
            .filter_map(waiting::began)
            .any(|began| began.turn != self.name)
        {
            true => Err(Overtaken.into()),
            false => Ok(()),
        }
    }
}

/// Whether a turn begins.
pub(super) enum Beginning {
    /// It does, and what was read of its conversation, its first line
    /// among it.
    Turn(Box<Begun>, Read),
    /// None does: why, where a message waits.
    Nothing(Option<NotStarted>),
}

impl Harness {
    /// Begins a turn of `thread`'s, its lease held: its first line
    /// written, and each call a turn before it left without an answer
    /// given one. It answers each message that waits in `read` and nothing
    /// holds.
    pub(super) fn begin(
        &self,
        agent: &Agent,
        thread: &Thread,
        runs: &stops::Runs<'_>,
        mut read: Read,
        work: Work,
    ) -> anyhow::Result<Beginning> {
        // Looked at again once it's counted running: what's heard from
        // then on ends it.
        let (go, work) = loop {
            let news = self.stops.news(agent, thread);
            if let Work::Compact(made) = work {
                if let Some(holds) = news.holds(made) {
                    return Ok(Beginning::Nothing(Some(NotStarted::Held(holds))));
                }
                runs.began(made);
                match self.holds(agent, thread, made) {
                    None => break (Vec::new(), made),
                    Some(_) => continue,
                }
            }
            let (mut go, mut stopped, mut kept) = (Vec::new(), Vec::new(), Vec::new());
            for message in waiting::waiting(&read.events) {
                match news.holds(message.work()) {
                    None => go.push(message.clone()),
                    Some(Holds::Stopped) => stopped.push(message.clone()),
                    Some(holds) => kept.push((message.clone(), holds)),
                }
            }
            let ended = !stopped.is_empty();
            if ended {
                let messages = stopped.iter().map(|message| message.seq).collect();
                let mut event = evidence(Record::Stopped { messages });
                self.append_next(agent, thread, &mut event, &mut read.events)?;
                for message in &stopped {
                    self.unmark(agent, thread, message)?;
                }
            }
            for (message, _) in &kept {
                self.mark(agent, thread, message)?;
            }
            if go.is_empty() {
                let kept = kept.pop().map(|(_, holds)| NotStarted::Kept(holds));
                let ended = ended.then_some(NotStarted::Held(Holds::Stopped));
                return Ok(Beginning::Nothing(kept.or(ended)));
            }
            let made = Made {
                number: go.iter().map(|e| e.number).max().unwrap_or_default(),
                owners: go.iter().any(Event::is_owners),
            };
            if waiting::unsettled(&read.events).is_some() && !made.owners {
                return Ok(Beginning::Nothing(Some(NotStarted::Unsettled)));
            }
            runs.began(made);
            if self.holds(agent, thread, made).is_none() {
                break (go, made);
            }
        };
        let name = holder()?;
        let mut line = first_line(&name, work, &go, &read.events);
        self.append_next(agent, thread, &mut line, &mut read.events)?;
        let begun = Begun {
            name,
            at: line.seq,
            work,
            line,
            took: go,
        };
        self.finish(agent, thread, &begun, &mut read.events)?;
        if waiting::unsettled(&read.events).is_some()
            && !begun.work.owners
            && !begun.took.is_empty()
        {
            return Ok(Beginning::Nothing(Some(NotStarted::Unsettled)));
        }
        Ok(Beginning::Turn(Box::new(begun), read))
    }

    /// Marks `message` of `thread`, which waits, unless its line says it
    /// was marked as it came.
    pub(super) fn mark(
        &self,
        agent: &Agent,
        thread: &Thread,
        message: &Event,
    ) -> anyhow::Result<()> {
        match &message.id {
            Some(id) if !message.marked => self.store.mark_waiting(agent, thread, id),
            _ => Ok(()),
        }
    }

    /// Takes away the mark of `message` of `thread`, which waits no more:
    /// that of its line, or one made since.
    pub(super) fn unmark(
        &self,
        agent: &Agent,
        thread: &Thread,
        message: &Event,
    ) -> anyhow::Result<()> {
        match &message.id {
            Some(id) => self.store.unmark(agent, thread, id),
            None => Ok(()),
        }
    }
}

/// `record` as an event of its own.
pub(super) fn evidence(record: Record) -> Event {
    Event {
        role: event::EVIDENCE.into(),
        at: event::now(),
        evidence: Some(Evidence::new(record).into()),
        ..Event::default()
    }
}

/// The first line of the turn `name`, after `events`, which goes on under
/// `work` and answers `go`.
fn first_line(name: &str, work: Made, go: &[Event], events: &[Event]) -> Event {
    let at = next_seq(events);
    let places = Places::of(events);
    let takes: Vec<u64> = go
        .iter()
        .filter(|message| places.place(message).is_none())
        .map(|message| message.seq)
        .collect();
    let places = places.with(&takes, at);
    let read: Vec<&Event> = events.iter().collect();
    // As its calls will say of themselves. One that answers nobody is a
    // summary, which the owner asked for or the harness keeps.
    let stood = match go.is_empty() {
        true => rounds::Stood::owners(),
        false => rounds::Stood::on(&read, &places),
    };
    let Number(number) = work.number;
    evidence(Record::Began(Began {
        turn: name.into(),
        number,
        owners: work.owners,
        from: stood.from,
        standing: rounds::word(stood.standing),
        takes,
    }))
}
