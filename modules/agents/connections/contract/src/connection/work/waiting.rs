//! Messages whose conversation is held, and whose harness doesn't keep them
//! ([`NotStarted::Held`]). The bridge keeps the owner's, until nothing holds
//! them and the conversation is asked something again, or resumed. Each stays
//! in the bridge's file too ([`Kept`]), so the next bridge goes on with it,
//! but for one that a command brought.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use link_interactions::stops::{Holds, Number, Work};

use super::Place;
use crate::connection::Sent;
use crate::connection::waiting::Place as Kept;
use crate::constants::OWNER_WAITING_IN_CHAT;
use crate::{Bridge, Part, Speaker, acp::NotStarted};

/// A person's message, kept to be handed over again.
#[derive(Clone)]
pub(in crate::connection) struct Message {
    pub(in crate::connection) thread: String,
    pub(in crate::connection) text: String,
    pub(in crate::connection) parts: Vec<Part>,
    from: Option<(String, Option<String>, u32)>,
    tools: Option<Vec<String>>,
    busy: Option<link_agent_state_protocol::Busy>,
    number: Number,
    shared: bool,
    /// Where it's kept, and before it what goes with it.
    before: Vec<Kept>,
    own: Option<Kept>,
    /// Alive as long as it waits, or is on its way.
    waits: Arc<()>,
}

impl Message {
    pub(in crate::connection) fn of(
        thread: &str,
        text: &str,
        parts: &[Part],
        sent: &Sent<'_>,
        before: Vec<Kept>,
        own: Option<Kept>,
    ) -> Self {
        let from = sent
            .from
            .map(|from| (from.from.into(), from.name.map(str::to_string), from.hops));
        Self {
            thread: thread.into(),
            text: text.into(),
            parts: parts.to_vec(),
            from,
            tools: sent.tools.map(<[String]>::to_vec),
            busy: sent.busy,
            number: sent.number,
            shared: sent.shared,
            before,
            own,
            waits: Arc::default(),
        }
    }

    /// Lasts as long as it's kept to be handed over.
    pub(in crate::connection) fn waits(&self) -> Weak<()> {
        Arc::downgrade(&self.waits)
    }

    /// Whether this turn's message is in it.
    pub(in crate::connection) fn is_own(&self) -> bool {
        self.own.is_some()
    }

    /// Where what goes before it is kept.
    pub(in crate::connection) fn before(&self) -> &[Kept] {
        &self.before
    }

    fn kept(&self) -> impl Iterator<Item = &Kept> {
        self.before.iter().chain(&self.own)
    }

    /// The harness didn't start it: it's kept as one not begun.
    pub(in crate::connection) fn back(&self) {
        self.kept().for_each(Kept::back);
    }

    /// Whether another bridge goes on with it, or its connection is gone.
    fn is_gone(&self) -> bool {
        self.kept().any(|kept| !kept.keeps())
    }

    pub(in crate::connection) fn sent(&self) -> Sent<'_> {
        Sent {
            from: self.from.as_ref().map(|(from, name, hops)| Speaker {
                from,
                name: name.as_deref(),
                hops: *hops,
            }),
            tools: self.tools.as_deref(),
            busy: self.busy,
            number: self.number,
            shared: self.shared,
            ..Sent::default()
        }
    }

    fn is_owners(&self) -> bool {
        self.from.is_none()
    }
}

type Waiting = BTreeMap<(Place, String), Vec<Message>>;

static WAITING: Mutex<Waiting> = Mutex::new(BTreeMap::new());

fn waiting() -> MutexGuard<'static, Waiting> {
    WAITING.lock().unwrap_or_else(|e| e.into_inner())
}

/// What waited in a conversation, taken to go on: it waits there again
/// when this is dropped before it was handed on ([`Waited::handed`]), or
/// after the harness said it doesn't take it. Otherwise the harness may have
/// it, so it stays as one begun, whose sender the next bridge tells.
pub(in crate::connection) struct Waited {
    key: (Place, String),
    messages: Vec<Message>,
    handed: Arc<AtomicBool>,
}

impl Waited {
    /// It as one text with its parts, with `text` and `parts` after it.
    pub(in crate::connection) fn before(&self, text: &str, parts: &[Part]) -> (String, Vec<Part>) {
        let texts = self.messages.iter().map(|message| &*message.text);
        let texts: Vec<_> = texts.chain((!text.is_empty()).then_some(text)).collect();
        let before = self.messages.iter().flat_map(|message| &message.parts);
        let parts = before.chain(parts).cloned().collect();
        (texts.join("\n\n"), parts)
    }

    /// Where each is kept, marked as handed on: an error, and the harness
    /// must not get them.
    pub(in crate::connection) fn begin(&self) -> anyhow::Result<Vec<Kept>> {
        let kept: Vec<_> = self.messages.iter().flat_map(Message::kept).collect();
        kept.iter().try_for_each(|kept| kept.begin())?;
        Ok(kept.into_iter().cloned().collect())
    }

    /// Set right before it's handed on, and unset where the harness itself
    /// refuses it.
    pub(in crate::connection) fn handed(&self) -> Arc<AtomicBool> {
        self.handed.clone()
    }
}

impl Drop for Waited {
    fn drop(&mut self) {
        if self.handed.load(Ordering::Acquire) {
            return;
        }
        let mut messages = std::mem::take(&mut self.messages);
        messages.iter().for_each(Message::back);
        let mut waiting = waiting();
        let since = waiting.entry(self.key.clone()).or_default();
        messages.append(since);
        *since = messages;
    }
}

/// Whether anything waits on `thread` of `bridge`'s agent's.
pub(in crate::connection) fn waits(bridge: &Bridge, thread: &str) -> bool {
    match Place::of(bridge) {
        Ok(place) => place.is_some_and(|place| any(&place, super::conversation(thread))),
        Err(err) => {
            crate::warn(&format!("looking for the messages that wait: {err:#}"));
            false
        }
    }
}

/// Whether anything waits in `conversation`.
pub(super) fn any(place: &Place, conversation: &str) -> bool {
    let waiting = waiting();
    let waits = waiting.get(&(place.clone(), conversation.to_string()));
    waits.is_some_and(|messages| messages.iter().any(|message| !message.is_gone()))
}

/// Lets go of what waits in `conversation` and came before `stopped`, its
/// owner's stop: whether anything did.
pub(super) fn end(place: &Place, conversation: &str, stopped: Number) -> bool {
    let mut waiting = waiting();
    let Some(messages) = waiting.get_mut(&(place.clone(), conversation.to_string())) else {
        return false;
    };
    messages.retain(|message| !message.is_gone());
    let ended = messages.extract_if(.., |message| message.number < stopped);
    ended
        .map(|message| message.kept().for_each(Kept::over))
        .count()
        > 0
}

/// What waits in `conversation` and may go on now. What came before a stop
/// is over.
fn take(place: &Place, conversation: &str) -> Option<Waited> {
    if !any(place, conversation) {
        return None;
    }
    let news = match place.news(conversation) {
        Ok(news) => news,
        Err(err) => {
            crate::warn(&format!("reading what holds in a chat: {err:#}"));
            return None;
        }
    };
    let next = Work {
        number: news.number,
        owners: true,
    };
    if news.holds(next).is_some() {
        return None;
    }
    let key = (place.clone(), conversation.to_string());
    let mut messages = waiting().remove(&key)?;
    messages.retain(|message| !message.is_gone());
    for message in messages.extract_if(.., |message| message.number < news.stopped) {
        message.kept().for_each(Kept::over);
    }
    (!messages.is_empty()).then(|| Waited {
        key,
        messages,
        handed: Arc::default(),
    })
}

/// What waits on `thread` of `bridge`'s agent's and may go on now, ahead
/// of a new message of its owner's there.
pub(in crate::connection) fn ahead(bridge: &Bridge, thread: &str) -> Option<Waited> {
    match Place::of(bridge) {
        Ok(place) => take(&place?, super::conversation(thread)),
        Err(err) => {
            crate::warn(&format!("looking for the messages that wait: {err:#}"));
            None
        }
    }
}

/// Why a message waits, and what its owner does about it.
const PAUSED: (&str, &str) = ("This is paused", "/work resume goes on");
const ARCHIVED: (&str, &str) = ("This is archived", "/work unarchive brings it back");
const LOST: (&str, &str) = ("What was stopped here was lost", "/work resume goes on");

/// What whoever sent a message is told that a stop ended first.
pub(in crate::connection) const STOPPED: &str = "You stopped this before I began your message.";

/// What whoever sent a message is told that its harness keeps until its
/// owner writes there ([`NotStarted::Unsettled`]).
pub(in crate::connection) const UNSETTLED: &str =
    "A call before your message was cut off, so it waits until the owner writes here.";

/// What whoever sent a message is told while `holds` keeps it waiting:
/// nothing of what ends without its owner.
pub(in crate::connection) fn words(holds: &Holds, owners: bool) -> Option<String> {
    let (is, on) = match holds {
        Holds::Paused => PAUSED,
        Holds::Archived => ARCHIVED,
        Holds::Lost => LOST,
        Holds::Stopped | Holds::Deleting | Holds::NotGiven => return None,
    };
    Some(match owners {
        true => format!("{is}, so your message waits: {on}."),
        false => format!("{is}, so your message waits."),
    })
}

/// What becomes of a message that started no turn.
pub(in crate::connection) enum Becomes {
    /// Whoever sent it is told this.
    Said(String),
    /// The bridge keeps it, and whoever sent it is told this.
    Waits(String),
    /// It's handed over once more, when its conversation is deleted.
    Again,
}

/// What becomes of `message`, a person's, which its harness didn't start
/// because of `why`.
pub(in crate::connection) fn becomes(
    bridge: &Bridge,
    message: &Message,
    why: NotStarted,
) -> anyhow::Result<Becomes> {
    let (held, harness_keeps) = match why {
        NotStarted::Held(held) => (Some(held), false),
        NotStarted::Kept(held) => (Some(held), true),
        NotStarted::Unsettled => (None, true),
        NotStarted::NotYet | NotStarted::NeverMade => {
            anyhow::bail!("the harness takes a person's message for a tool call's")
        }
    };
    let said = |words: &str| Ok(Becomes::Said(words.into()));
    let (is, on) = match held {
        None => {
            return said(UNSETTLED);
        }
        Some(Holds::Stopped) => return said(STOPPED),
        Some(Holds::Deleting) if !harness_keeps => return Ok(Becomes::Again),
        Some(Holds::Deleting) => {
            return said("This is being deleted. Your message is answered after that.");
        }
        Some(Holds::Paused) => PAUSED,
        Some(Holds::Archived) => ARCHIVED,
        Some(Holds::Lost) => LOST,
        Some(Holds::NotGiven) => ("This message's number isn't known here yet", "write again"),
    };
    let waits = format!("{is}, so your message waits: {on}.");
    Ok(match harness_keeps {
        true => Becomes::Said(waits),
        false if message.is_owners() && keep(bridge, message)? => Becomes::Waits(waits),
        false => Becomes::Said(format!(
            "{is}, so I haven't taken your message. Send it again later."
        )),
    })
}

/// Keeps `message`: whether there was room.
fn keep(bridge: &Bridge, message: &Message) -> anyhow::Result<bool> {
    let Some(place) = Place::of(bridge)? else {
        return Ok(false);
    };
    let conversation = super::conversation(&message.thread).to_string();
    let mut waiting = waiting();
    let here = waiting.entry((place, conversation)).or_default();
    here.retain(|message| !message.is_gone());
    let room = here.len() < OWNER_WAITING_IN_CHAT;
    if room {
        message.back();
        here.push(message.clone());
    }
    Ok(room)
}
