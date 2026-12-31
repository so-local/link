//! State in several messages: an export's pages, and an import's parts. Each
//! holds the conversations that fit, and one too long for a message goes on
//! in the next, so neither side holds more of them at once than it must.

use std::sync::Arc;

use serde::Serialize;

use crate::forms::{Session, State};
use crate::methods::{Import, Imported};

#[cfg(not(test))]
use crate::constants::PART_MOST;
/// Small, so its tests are quick.
#[cfg(test)]
const PART_MOST: usize = 8 << 10;

/// An export's pages still to give: the names left, and the conversation
/// that didn't fit whole, as it was read. Whoever serves a connection holds
/// them for it, so what's said or erased meanwhile changes no conversation
/// already begun.
#[derive(Clone, Debug)]
pub struct Pages {
    names: std::vec::IntoIter<String>,
    begun: Option<(Arc<Session>, usize)>,
    /// The page to give next, which is its cursor.
    at: usize,
}

impl Pages {
    /// Those of the conversations `names` names, from the first on.
    pub fn new(mut names: Vec<String>) -> Self {
        names.sort();
        names.dedup();
        Self {
            names: names.into_iter(),
            begun: None,
            at: 0,
        }
    }

    /// Those `held`, to go on from `cursor`: refused where that isn't the
    /// page to give next.
    pub fn go_on(held: Option<Self>, cursor: &str) -> anyhow::Result<Self> {
        held.filter(|pages| pages.at.to_string() == cursor)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "this connection gives no page {cursor:?} of an export: ask for the first \
                     again, with no cursor"
                )
            })
    }

    /// The next page's conversations, each read by `read` as it's reached, and
    /// the pages after it, if there are any. `beside` is what else the
    /// message holds. A conversation gone since, as `read` says with none,
    /// is left out.
    pub fn next(
        mut self,
        beside: &State,
        mut read: impl FnMut(&str) -> anyhow::Result<Option<Session>>,
    ) -> anyhow::Result<(Vec<Session>, Option<Self>)> {
        let mut part = Part::beside(beside);
        loop {
            let (session, at) = match self.begun.take() {
                Some(begun) => begun,
                None => match self.names.next() {
                    Some(name) => match read(&name)? {
                        Some(session) => (Arc::new(session), 0),
                        None => continue,
                    },
                    None => return Ok((part.sessions, None)),
                },
            };
            if let Some(at) = part.add(&session, at) {
                self.begun = Some((session, at));
                self.at += 1;
                return Ok((part.sessions, Some(self)));
            }
        }
    }

    /// What a client asks for the next page with.
    pub fn cursor(&self) -> String {
        self.at.to_string()
    }
}

/// The parts `state` is imported in, each made as it's asked for. `skip`
/// says which conversations stay out.
pub fn parts<'a>(
    state: &'a State,
    skip: impl Fn(&Session) -> bool + 'a,
) -> impl Iterator<Item = Import> + 'a {
    let sessions = state.sessions.as_deref().unwrap_or_default();
    let mut left = sessions.iter().filter(move |one| !skip(one)).peekable();
    let mut at = 0;
    // What isn't a conversation goes with the first.
    let mut first = Some(without_sessions(state));
    std::iter::from_fn(move || {
        if first.is_none() && left.peek().is_none() {
            return None;
        }
        let mut state = first.take().unwrap_or_default();
        let mut part = Part::beside(&state);
        while let Some(session) = left.peek() {
            match part.add(session, at) {
                Some(next) => {
                    at = next;
                    break;
                }
                None => {
                    at = 0;
                    left.next();
                }
            }
        }
        state.sessions = sessions_of(part.sessions, state.sessions);
        Some(Import {
            state,
            more: at > 0,
        })
    })
}

/// The conversations of a part: none said where there are none.
fn sessions_of(sessions: Vec<Session>, said: Option<Vec<Session>>) -> Option<Vec<Session>> {
    match sessions.is_empty() {
        true => said,
        false => Some(sessions),
    }
}

/// `state` but for its conversations: none of them, where it gives some.
fn without_sessions(state: &State) -> State {
    State {
        omissions: state.omissions.clone(),
        schedules: state.schedules.clone(),
        sessions: state.sessions.as_ref().map(|_| Vec::new()),
        instructions: state.instructions.clone(),
        skills: state.skills.clone(),
        tools: state.tools.clone(),
        memory: state.memory.clone(),
        settings: state.settings.clone(),
    }
}

/// What came of an import's parts so far: a conversation still coming.
/// Whoever serves a connection keeps one for it, so a conversation cut off
/// in its middle goes with its connection.
#[derive(Default)]
pub struct Arriving(Option<Session>);

impl Arriving {
    /// `asked`'s state, each conversation of it whole: one that goes on in
    /// the next part waits for it.
    pub fn take(&mut self, asked: Import) -> State {
        let Import { mut state, more } = asked;
        let started = self.0.take();
        let Some(sessions) = &mut state.sessions else {
            return state;
        };
        if let Some(mut started) = started
            && let Some(rest) = sessions.first_mut()
            && rest.session_id == started.session_id
        {
            started.go_on(std::mem::replace(rest, started.header()));
            *rest = started;
        }
        if more {
            self.0 = sessions.pop();
            if sessions.is_empty() {
                state.sessions = None;
            }
        }
        state
    }
}

impl State {
    /// Takes in `next`, the page after this one.
    pub fn go_on(&mut self, next: State) {
        self.omissions.extend(next.omissions);
        let Some(more) = next.sessions else {
            return;
        };
        let sessions = self.sessions.get_or_insert_default();
        for session in more {
            match sessions.last_mut() {
                Some(last) if last.session_id == session.session_id => last.go_on(session),
                _ => sessions.push(session),
            }
        }
    }
}

impl Imported {
    /// Takes in what `next`, a later part's answer, says.
    pub fn go_on(&mut self, next: Imported) {
        for kind in next.taken {
            if !self.taken.contains(&kind) {
                self.taken.push(kind);
            }
        }
        for not in next.not_taken {
            if !self.not_taken.contains(&not) {
                self.not_taken.push(not);
            }
        }
        self.sessions.extend(next.sessions);
    }
}

impl Session {
    /// It with nothing said in it yet.
    fn header(&self) -> Session {
        Session {
            session_id: self.session_id.clone(),
            title: self.title.clone(),
            updates: Vec::new(),
            evidence: self.evidence.as_ref().map(|evidence| {
                link_harness_wire::evidence::export::SessionEvidence {
                    version: evidence.version,
                    conversation: evidence.conversation.clone(),
                    events: Vec::new(),
                    imported: evidence.imported.clone(),
                    read: evidence.read.clone(),
                }
            }),
            harness: self.harness.clone(),
            tools: self.tools.clone(),
        }
    }

    /// Takes in `rest`, what the message after its own held of it.
    fn go_on(&mut self, rest: Session) {
        self.updates.extend(rest.updates);
        if let (Some(evidence), Some(rest)) = (&mut self.evidence, rest.evidence) {
            evidence.events.extend(rest.events);
        }
    }
}

/// A message's conversations, as they're added.
struct Part {
    bytes: usize,
    sessions: Vec<Session>,
}

impl Part {
    /// One that holds `beside`, its conversations aside.
    fn beside(beside: &State) -> Self {
        Self {
            bytes: bytes(beside),
            sessions: Vec::new(),
        }
    }

    /// Adds what fits of `session` from `at` on, its evidence's events
    /// first and then its updates: where the rest starts, if there's any. A
    /// message with no conversation yet takes one event or update however
    /// long it is.
    fn add(&mut self, session: &Session, at: usize) -> Option<usize> {
        let mut piece = session.header();
        if at > 0 {
            // Its first piece said what it is.
            piece.title = None;
            piece.harness = None;
            piece.tools = None;
            if let Some(evidence) = &mut piece.evidence {
                evidence.imported.clear();
            }
        }
        let events = (session.evidence.as_ref()).map_or(&[][..], |evidence| &evidence.events);
        let all = events.len() + session.updates.len();
        let mut bytes = self.bytes + bytes(&piece);
        if bytes > PART_MOST && !self.sessions.is_empty() {
            return Some(at);
        }
        let mut end = at;
        while end < all {
            // And the comma after it.
            let more = 1 + match events.get(end) {
                Some(event) => self::bytes(event),
                None => self::bytes(&session.updates[end - events.len()]),
            };
            let alone = self.sessions.is_empty() && end == at;
            if bytes + more > PART_MOST && !alone {
                break;
            }
            bytes += more;
            end += 1;
        }
        if end == at && at < all {
            return Some(at);
        }
        let said = |at: usize| at.saturating_sub(events.len());
        piece.updates = session.updates[said(at)..said(end)].to_vec();
        match &mut piece.evidence {
            Some(evidence) if at < events.len() => {
                evidence.events = events[at..end.min(events.len())].to_vec();
            }
            evidence if at > 0 => *evidence = None,
            _ => {}
        }
        self.bytes = bytes;
        self.sessions.push(piece);
        (end < all).then_some(end)
    }
}

/// How long `value` is as JSON.
pub fn bytes(value: &impl Serialize) -> usize {
    struct Count(usize);
    impl std::io::Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    serde_json::to_writer(&mut count, value).expect("state is JSON");
    count.0
}

#[cfg(test)]
mod tests;
