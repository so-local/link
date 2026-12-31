//! A turn's first words, held until the harness goes on, and those after
//! each of its calls. Some harnesses tell a provider's refusal as if it was
//! their answer, and only how the turn ends says which it was. So the first
//! piece of text waits for the next, or for the turn's end, and what follows
//! it waits for nothing until the harness makes a call. Words that open as
//! the harness's own do never go on.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use agent_client_protocol::schema::v1::{ContentBlock, SessionNotification, SessionUpdate};

use crate::harness::lock;

/// The sessions in a turn, each with how far its words are.
#[derive(Clone, Default)]
pub(crate) struct Holding {
    turns: Arc<Mutex<HashMap<String, Turn>>>,
    /// How the harness's own words open, for one that sends them as its
    /// model's.
    own: Option<&'static str>,
}

struct Turn {
    words: Words,
    /// Whether its first words wait, and those after each call.
    holds: bool,
    /// What the harness said in its own words.
    own: Option<String>,
}

impl Turn {
    fn awaited(holds: bool) -> Words {
        match holds {
            true => Words::Awaited,
            false => Words::Flowing,
        }
    }
}

enum Words {
    /// The next piece of text is held.
    Awaited,
    Held(Box<SessionNotification>),
    /// Passed on as they come, until a call.
    Flowing,
}

impl Holding {
    /// For a harness whose own words open with `own`.
    pub fn of(own: Option<&'static str>) -> Self {
        let turns = Arc::default();
        Self { turns, own }
    }

    /// A turn of `session` begins. `holds`: its first words wait, and those
    /// after each call.
    pub fn begin(&self, session: &str, holds: bool) {
        let words = Turn::awaited(holds);
        let turn = Turn {
            words,
            holds,
            own: None,
        };
        lock(&self.turns).insert(session.to_string(), turn);
    }

    /// What goes on now that the harness said `said`, in order.
    pub fn next(&self, said: SessionNotification) -> Vec<SessionNotification> {
        let mut turns = lock(&self.turns);
        let Some(turn) = turns.get_mut(&*said.session_id.0) else {
            return vec![said];
        };
        if let Some(text) = text(&said)
            && self.own.is_some_and(|own| text.starts_with(own))
        {
            let own = turn.own.get_or_insert_default();
            if !own.is_empty() {
                own.push('\n');
            }
            own.push_str(text);
            return Vec::new();
        }
        let (words, holds) = (&mut turn.words, turn.holds);
        let after = match (&words, &said.update) {
            (Words::Awaited, SessionUpdate::AgentMessageChunk(_)) => {
                *words = Words::Held(Box::new(said));
                return Vec::new();
            }
            (_, SessionUpdate::ToolCall(_) | SessionUpdate::ToolCallUpdate(_)) => {
                Turn::awaited(holds)
            }
            // Its thoughts may come before a refusal it tells as its answer.
            (
                Words::Held(_),
                SessionUpdate::AgentMessageChunk(_) | SessionUpdate::AgentThoughtChunk(_),
            )
            | (_, SessionUpdate::Plan(_)) => Words::Flowing,
            // Nothing of the answer, such as what it used: that says
            // nothing of what's held.
            _ => return vec![said],
        };
        match std::mem::replace(words, after) {
            Words::Held(first) => vec![*first, said],
            Words::Awaited | Words::Flowing => vec![said],
        }
    }

    /// The words held for `session`, which stay so.
    pub fn words(&self, session: &str) -> Option<String> {
        match &lock(&self.turns).get(session)?.words {
            Words::Held(said) => text(said).map(str::to_string),
            Words::Awaited | Words::Flowing => None,
        }
    }

    /// What the harness said in `session`'s turn in its own words, taken.
    pub fn own(&self, session: &str) -> Option<String> {
        lock(&self.turns).get_mut(session)?.own.take()
    }

    /// The harness asks for a tool in `session`'s turn: what was held goes
    /// to `on` first, and the next words wait again.
    pub fn asks(&self, session: &str, on: impl FnOnce(SessionNotification)) {
        let mut turns = lock(&self.turns);
        let Some(turn) = turns.get_mut(session) else {
            return;
        };
        let after = Turn::awaited(turn.holds);
        if let Words::Held(first) = std::mem::replace(&mut turn.words, after) {
            on(*first);
        }
    }

    /// Holds nothing more of `session`'s turn. What was held goes to `on`
    /// before anything the harness says next.
    pub fn end(&self, session: &str, on: impl FnOnce(SessionNotification)) {
        let mut turns = lock(&self.turns);
        if let Some(Words::Held(first)) = turns.remove(session).map(|turn| turn.words) {
            on(*first);
        }
    }
}

/// The text `said` is of the answer.
fn text(said: &SessionNotification) -> Option<&str> {
    match &said.update {
        SessionUpdate::AgentMessageChunk(chunk) => match &chunk.content {
            ContentBlock::Text(text) => Some(&text.text),
            _ => None,
        },
        _ => None,
    }
}
