//! How a conversation's last turn ended, by its log.

use std::collections::BTreeMap;

use agent_client_protocol::schema::v1::{SessionUpdate, ToolCallStatus};

use super::{Archive, Change, Log};

/// What the harness has said of a conversation's last message.
#[derive(Clone, Default)]
pub(super) struct Last {
    /// Nothing: neither an answer nor a call.
    unanswered: bool,
    /// The calls it never said ended, and what each is.
    under_way: BTreeMap<String, String>,
    /// How a turn before it was cut off, until its harness has heard so.
    untold: Option<Cut>,
    /// Whether the last message tells it, so any word of its is hearing it.
    tells: bool,
}

/// How a turn was cut off.
#[derive(Clone, Debug)]
pub(crate) enum Cut {
    /// Before the harness said anything of it.
    Unanswered,
    /// During these calls.
    During(Vec<String>),
}

impl Last {
    /// How it was cut off, if it was.
    fn cut(&self) -> Option<Cut> {
        match self.unanswered {
            true => Some(Cut::Unanswered),
            false if self.under_way.is_empty() => None,
            false => Some(Cut::During(self.under_way.values().cloned().collect())),
        }
    }

    /// What the next message is to be told was cut off, if anything.
    fn still(&self) -> Option<Cut> {
        match (self.untold.clone(), self.cut()) {
            (Some(Cut::During(mut calls)), Some(Cut::During(more))) => {
                calls.extend(more);
                Some(Cut::During(calls))
            }
            (Some(during @ Cut::During(_)), _) => Some(during),
            (before, now) => now.or(before),
        }
    }

    /// `updates` come next. A message among them tells how the turn before
    /// was cut off, unless it goes `alone`.
    pub fn goes_on(&mut self, updates: &[SessionUpdate], alone: bool) {
        if updates.iter().any(super::is_said) {
            self.untold = self.still();
            self.tells = !alone;
        }
    }

    /// The harness said something of the last message.
    fn heard(&mut self) {
        self.unanswered = false;
        if self.tells {
            self.untold = None;
        }
    }

    /// Its turn ended with its harness there, which knows what it did.
    pub fn ended(&mut self) {
        *self = Self {
            untold: self.untold.take(),
            ..Self::default()
        };
    }

    /// Take in `update`, the log's next.
    pub fn follow(&mut self, update: &SessionUpdate) {
        let (id, title, status) = match update {
            SessionUpdate::UserMessageChunk(_) => {
                self.unanswered = true;
                return self.under_way.clear();
            }
            SessionUpdate::AgentMessageChunk(_) => return self.heard(),
            SessionUpdate::ToolCall(call) => {
                (&call.tool_call_id, Some(&call.title), Some(&call.status))
            }
            SessionUpdate::ToolCallUpdate(update) => (
                &update.tool_call_id,
                update.fields.title.as_ref(),
                update.fields.status.as_ref(),
            ),
            _ => return,
        };
        self.heard();
        let id = id.0.to_string();
        if let Some(ToolCallStatus::Completed | ToolCallStatus::Failed) = status {
            self.under_way.remove(&id);
        } else if let Some(title) = title {
            self.under_way.insert(id, title.clone());
        } else {
            self.under_way.entry(id).or_insert_with(|| "a tool".into());
        }
    }
}

impl Archive {
    /// How a turn of `thread` was cut off, if its next message is to be told.
    /// Its log has been read.
    pub fn cut_off(&self, thread: &str) -> Option<Cut> {
        self.last(thread, Last::still)
    }

    /// What `read` says of `thread`'s last turn.
    fn last(&self, thread: &str, read: impl Fn(&Last) -> Option<Cut>) -> Option<Cut> {
        let conversation = self.conversation(thread)?;
        match &*crate::harness::lock(&conversation.log) {
            Log::Open(index) => read(&index.last),
            _ => None,
        }
    }

    /// `thread`'s turn ended with its harness there, which knows what it did:
    /// kept, so a hub started later doesn't take the turn for a cut off one.
    pub fn ended(&self, thread: &str) -> anyhow::Result<()> {
        match self.last(thread, Last::cut) {
            Some(_) => self.write(thread, Change::Ended),
            None => Ok(()),
        }
    }
}
