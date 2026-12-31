//! What waits for the agent on a chat: each message a bridge carries is
//! put in one queue, whose rules are here for every connection. A message
//! `groups` leaves unanswered is never queued, only the owner's own answer
//! or command skips its turn, and how much waits is limited. Nothing is
//! left out unsaid: each one is logged, and its sender told.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

use link_agent_identity::access::ChatMember;
use link_secretive::Duplicate;

use super::waiting::{Begun, Place, Store};
use super::{
    Bridge, Ending, note, questions, remember_group, threads::Stopping, warn, work::Received,
};
use crate::constants::{
    GIVEN_UP, KEPT, LEFT_OUT, LOST_MIDWAY, MEMBER_WAITING_IN_CHAT, MEMBERS_WAITING,
    MEMBERS_WAITING_IN_CHAT, OWNER_WAITING, OWNER_WAITING_IN_CHAT, OWNERS_TURNS, STOPPED,
    STOPPED_LATER, TELLING, TOLD_KEPT, TRIES,
};

/// A message a bridge carries, as the rules every connection shares read
/// it.
pub trait Carried {
    /// Its conversation, as the harness takes it (`telegram:42`).
    fn thread(&self) -> String;
    /// Its chat, as `send` names it, whichever topic or thread of it the
    /// message is in (`-1001234567890`).
    fn chat(&self) -> String;
    /// Whether that chat is a group, not the owner's direct one.
    fn in_group(&self) -> bool;
    /// Who in a chat the agent is shared with sent it; none, the owner.
    fn member(&self) -> Option<&ChatMember>;
    /// Its text, another's words in it quoted.
    fn text(&self) -> Option<&str>;
    /// What the agent is told of it when it holds files alone, which it
    /// reads ("Forwarded:").
    fn label(&self) -> Option<&str> {
        None
    }

    /// What it replies to in the owner's direct chat, which may be a
    /// question.
    fn replies(&self) -> Option<Reply<'_>>;

    /// Its own ID, by its connection, where that gives one: the same each
    /// time it's delivered.
    fn id(&self) -> Option<String> {
        None
    }

    /// What its chat is told when the agent couldn't answer it: why, in
    /// the owner's own chat ([`crate::couldnt_answer_owner`]), and in any
    /// other only what everyone there may read ([`crate::couldnt_answer`]).
    fn couldnt_answer(&self, bridge: &Bridge, err: &anyhow::Error) -> String {
        match self.in_group() || self.member().is_some() {
            true => crate::couldnt_answer(bridge, err),
            false => crate::couldnt_answer_owner(bridge, err),
        }
    }
}

/// What a message replies to.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply<'a> {
    /// The chat, as a question is sent to it (`telegram:42`).
    pub route: String,
    /// The message replied to, by its connection's id.
    pub to: &'a str,
    /// The replying message's own id.
    pub event: &'a str,
}

impl Bridge {
    /// Whether the agent answers `message`: in a group, whoever sent it,
    /// as `groups` says ([`Bridge::answers_groups`]).
    pub fn answers(&self, message: &impl Carried) -> bool {
        answered(message, self.answers_groups())
    }

    /// [`Bridge::answers`], what comes of it done: the owner's group kept
    /// as one `send` may send to, or a word in the log.
    pub(super) fn takes_up(&self, message: &impl Carried) -> bool {
        if !self.answers(message) {
            unanswered(message);
            return false;
        }
        if message.in_group()
            && message.member().is_none()
            && let Err(err) = remember_group(&self.state, &message.chat())
        {
            warn(&format!("keeping the group {}: {err:#}", message.thread()));
        }
        true
    }
}

fn answered(message: &impl Carried, groups: bool) -> bool {
    groups || !message.in_group()
}

fn unanswered(message: &impl Carried) {
    note(&format!(
        "Not answering in {}, as groups = \"never\" says",
        message.thread()
    ));
}

/// A bridge's queue of messages: where it puts each, and where
/// [`super::per_thread`] takes them.
pub fn queue<M: Carried>(bridge: &Bridge) -> (Queue<M>, Messages<M>) {
    queue_with(bridge, Arc::new(questions::Machine), Stopping::current())
}

/// [`queue`], the owner's answers known by `answers`, ended by `stopping`.
fn queue_with<M: Carried>(
    bridge: &Bridge,
    answers: Arc<dyn questions::Answers>,
    stopping: Stopping,
) -> (Queue<M>, Messages<M>) {
    let shared = Arc::new(Shared {
        bridge: bridge.duplicate(),
        answers,
        stopping,
        groups: bridge.answers_groups(),
        recover: bridge.recover,
        store: Store::of(bridge),
        waiting: Mutex::new(Waiting {
            at_once: at_once(bridge),
            ..Waiting::default()
        }),
        changed: tokio::sync::Notify::new(),
    });
    (Queue(shared.clone()), Messages(shared))
}

/// The most threads `bridge`'s connection answers at once: its spec's
/// `at_once`, else [`super::MAX_ANSWERING`].
pub fn at_once(bridge: &Bridge) -> usize {
    let own = bridge.spec.as_ref().and_then(|spec| spec.at_once);
    own.map_or(super::MAX_ANSWERING, |n| n as usize)
}

/// Where a bridge puts each message it carries. Dropped, no more come.
pub struct Queue<M>(Arc<Shared<M>>);

/// What waits, for [`super::per_thread`].
pub struct Messages<M>(Arc<Shared<M>>);

struct Shared<M> {
    bridge: Bridge,
    answers: Arc<dyn questions::Answers>,
    stopping: Stopping,
    /// Whether anyone is answered in a group.
    groups: bool,
    /// Whether the harness keeps the answer of a turn begun
    /// ([`Bridge::recover`]).
    recover: bool,
    store: Arc<Store>,
    waiting: Mutex<Waiting<M>>,
    changed: tokio::sync::Notify,
}

impl<M> Shared<M> {
    fn waiting(&self) -> MutexGuard<'_, Waiting<M>> {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// A message the queue holds, what was taken of it as it was received, and
/// where it's kept: none, in memory alone.
pub(super) struct Entry<M> {
    pub message: M,
    pub received: Received,
    pub place: Option<Place>,
}

impl<M> Entry<M> {
    /// Lets go of where it's kept.
    fn over(&self) {
        if let Some(place) = &self.place {
            place.over();
        }
    }
}

/// What the sender of a message is to be told. Its place is let go once
/// they were: none for one that's still kept, or that never was.
pub(super) struct Telling<M> {
    pub message: Arc<M>,
    pub words: String,
    pub place: Option<Place>,
}

/// Whose messages are counted together: one person's in one chat, the
/// owner's `member` none.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Sender {
    chat: String,
    member: Option<ChatMember>,
}

impl Sender {
    fn of(message: &impl Carried) -> Self {
        Self {
            chat: message.chat(),
            member: message.member().cloned(),
        }
    }

    fn is_member(&self) -> bool {
        self.member.is_some()
    }
}

/// How many wait, or may at most: of one person in one chat, of everyone
/// counted with them in that chat, and in all chats. The owner's are
/// counted apart from members', so neither fills the other's places.
#[derive(Clone, Copy)]
struct Places {
    person: usize,
    chat: usize,
    all: usize,
}

impl Places {
    /// The most that wait, of members' or the owner's.
    fn most(member: bool) -> Self {
        match member {
            true => Self {
                person: MEMBER_WAITING_IN_CHAT,
                chat: MEMBERS_WAITING_IN_CHAT,
                all: MEMBERS_WAITING,
            },
            false => Self {
                person: OWNER_WAITING_IN_CHAT,
                chat: OWNER_WAITING_IN_CHAT,
                all: OWNER_WAITING,
            },
        }
    }

    /// Whether one more fits within `most`.
    fn fits(self, most: Self) -> bool {
        self.person < most.person && self.chat < most.chat && self.all < most.all
    }

    /// Whether at least half of `most` is free of each.
    fn half_free(self, most: Self) -> bool {
        self.person * 2 <= most.person && self.chat * 2 <= most.chat && self.all * 2 <= most.all
    }
}

struct Waiting<M> {
    /// The most threads answered at once.
    at_once: usize,
    /// Whether more may come.
    ended: bool,
    /// Whether it ended as its agent paused, which keeps nothing: another
    /// machine may answer for the agent next.
    pausing: bool,
    /// Each thread answered or waiting, with what waits in it, in order.
    threads: HashMap<String, VecDeque<Entry<M>>>,
    /// The threads waiting for a turn.
    ready: VecDeque<String>,
    /// The threads answered now in a member's turn.
    members_turns: HashSet<String>,
    /// The owner's urgent messages not begun yet, and how many are.
    urgent: VecDeque<Entry<M>>,
    replying: usize,
    /// How many wait in `threads`, of each sender.
    counts: HashMap<Sender, usize>,
    /// Whose sender is still to be told, and what: a message left out, or
    /// one an earlier bridge didn't finish.
    left_out: VecDeque<Telling<M>>,
    /// Who was told already.
    told: HashSet<Sender>,
    /// Whose message was handed on as the bridge stopped.
    handed: HashSet<Sender>,
}

impl<M> Default for Waiting<M> {
    fn default() -> Self {
        Self {
            at_once: super::MAX_ANSWERING,
            ended: false,
            pausing: false,
            threads: HashMap::new(),
            ready: VecDeque::new(),
            members_turns: HashSet::new(),
            urgent: VecDeque::new(),
            replying: 0,
            counts: HashMap::new(),
            left_out: VecDeque::new(),
            told: HashSet::new(),
            handed: HashSet::new(),
        }
    }
}

impl<M: Carried> Waiting<M> {
    /// How many wait of `sender`'s, in their chat, and in all.
    fn places(&self, sender: &Sender) -> Places {
        let mut places = Places {
            person: 0,
            chat: 0,
            all: 0,
        };
        for (other, count) in &self.counts {
            if other.is_member() != sender.is_member() {
                continue;
            }
            places.all += count;
            if other.chat == sender.chat {
                places.chat += count;
                if other == sender {
                    places.person += count;
                }
            }
        }
        places
    }

    fn put(&mut self, entry: Entry<M>) {
        let sender = Sender::of(&entry.message);
        if !self.places(&sender).fits(Places::most(sender.is_member())) {
            entry.over();
            self.leave_out(sender, entry.message);
            return;
        }
        self.wait(sender, entry);
    }

    /// Puts `entry` in its thread's turn.
    fn wait(&mut self, sender: Sender, entry: Entry<M>) {
        *self.counts.entry(sender).or_default() += 1;
        let thread = entry.message.thread();
        match self.threads.get_mut(&thread) {
            Some(waiting) => waiting.push_back(entry),
            None => {
                self.threads.insert(thread.clone(), VecDeque::from([entry]));
                self.ready.push_back(thread);
            }
        }
    }

    /// Leaves `message` out, logged, its sender told once until there's
    /// room again ([`Places::half_free`]).
    fn leave_out(&mut self, sender: Sender, message: M) {
        let telling = !self.told.contains(&sender)
            && self.told.len() < TOLD_KEPT
            && self.left_out.len() < TELLING;
        note(&format!(
            "Left out a message in {}: too many wait{}",
            message.thread(),
            match telling {
                true => ", and its sender is told",
                false => "",
            }
        ));
        if telling {
            self.told.insert(sender);
            self.left_out.push_back(Telling {
                message: Arc::new(message),
                words: LEFT_OUT.into(),
                place: None,
            });
        }
    }

    /// The next message a thread's turn is for, its thread answered until
    /// [`Waiting::answered`]: the owner's first, then a member's that one
    /// of the owner's waits behind. Members leave the owner
    /// [`OWNERS_TURNS`].
    fn turn(&mut self) -> Option<(String, Entry<M>)> {
        let members = self.members_turns.len() + OWNERS_TURNS < self.at_once;
        let owners = |entry: &Entry<M>| entry.message.member().is_none();
        let waiting = |thread: &String| self.threads.get(thread).into_iter().flatten();
        let next = |thread: &String| waiting(thread).next().is_some_and(owners);
        let at = (self.ready.iter().position(next))
            .or_else(|| {
                let behind = |thread: &String| waiting(thread).any(owners);
                self.ready.iter().position(behind).filter(|_| members)
            })
            .or_else(|| (members && !self.ready.is_empty()).then_some(0))?;
        let thread = self.ready.remove(at)?;
        let entry = self.threads.get_mut(&thread)?.pop_front()?;
        if entry.message.member().is_some() {
            self.members_turns.insert(thread.clone());
        }
        let sender = Sender::of(&entry.message);
        if let Some(count) = self.counts.get_mut(&sender) {
            *count -= 1;
            if *count == 0 {
                self.counts.remove(&sender);
            }
        }
        let mut told = std::mem::take(&mut self.told);
        told.retain(|sender| {
            !self
                .places(sender)
                .half_free(Places::most(sender.is_member()))
        });
        self.told = told;
        Some((thread, entry))
    }

    fn answered(&mut self, thread: String) {
        self.members_turns.remove(&thread);
        if self.threads.get(&thread).is_some_and(|w| !w.is_empty()) {
            self.ready.push_back(thread);
        } else {
            self.threads.remove(&thread);
        }
    }

    /// Takes no more, and lets go of all that waits, but for what's kept
    /// for the next bridge, unless this one stops as its agent is `pausing`:
    /// a message to tell each person by, and what, the owner first. `handed`
    /// were handed on, each with what its sender is told, if anything;
    /// `unanswered` were begun and never handed on.
    fn leave(
        &mut self,
        pausing: bool,
        handed: Vec<(Arc<M>, Option<Place>, Option<&'static str>)>,
        unanswered: Vec<(Arc<M>, Option<Place>)>,
    ) -> VecDeque<Telling<M>> {
        let mut waiting = std::mem::take(self);
        let waiting_told = std::mem::take(&mut waiting.left_out);
        (self.ended, self.pausing) = (true, pausing);
        let mut telling = Vec::new();
        for (message, place, words) in handed {
            let first = self.handed.insert(Sender::of(&*message));
            match words.filter(|_| first) {
                Some(words) => telling.push(Telling {
                    message,
                    words: words.into(),
                    place,
                }),
                None => place.iter().for_each(Place::over),
            }
        }
        let waiting = (waiting.urgent.into_iter())
            .chain(waiting.threads.into_values().flatten())
            .map(|entry| (Arc::new(entry.message), entry.place));
        let waiting = unanswered.into_iter().chain(waiting);
        // What isn't kept is told of first: only that is to be sent again.
        let (kept, lost): (Vec<_>, Vec<_>) = waiting.partition(|(_, place)| self.keeps(place));
        // What an earlier bridge left to be told is still told.
        let (earlier, left_out): (Vec<_>, Vec<_>) =
            (waiting_told.into_iter()).partition(|telling| telling.place.is_some());
        telling.extend(earlier);
        let left_out = left_out.into_iter().map(|t| (t.message, t.place));
        for (message, place) in lost.into_iter().chain(left_out).chain(kept) {
            telling.extend(self.unanswered(message, place));
        }
        telling.sort_by_key(|telling| telling.message.member().is_some());
        telling.into()
    }

    /// Whether `place` is one the next bridge goes on with.
    fn keeps(&self, place: &Option<Place>) -> bool {
        !self.pausing && place.as_ref().is_some_and(Place::keeps)
    }

    /// What the sender of `message`, which wasn't begun, is told, unless
    /// they were.
    fn unanswered(&mut self, message: Arc<M>, place: Option<Place>) -> Option<Telling<M>> {
        let sender = Sender::of(&*message);
        let words = match (self.keeps(&place), self.handed.contains(&sender)) {
            (true, _) => KEPT,
            (false, true) => STOPPED_LATER,
            (false, false) => STOPPED,
        };
        if let Some(place) = &place {
            match words {
                KEPT => {
                    if let Err(err) = place.rest() {
                        warn(&format!("keeping a message for the next start: {err:#}"));
                    }
                }
                _ => place.over(),
            }
        }
        (self.told.len() < TOLD_KEPT && self.told.insert(sender)).then_some(Telling {
            message,
            words: words.into(),
            place: None,
        })
    }

    /// Takes `entry`, come once it takes no more: its sender is told,
    /// unless they were.
    fn late(&mut self, entry: Entry<M>) {
        note(&format!(
            "Not answering a message in {}: the connection is stopping",
            entry.message.thread()
        ));
        let telling = self.unanswered(Arc::new(entry.message), entry.place);
        self.left_out.extend(telling);
    }
}

impl<M: Carried> Queue<M> {
    /// Puts `message` in its thread's turn, or beside it when it's the
    /// owner's answer or command, which that turn may wait for: those are
    /// never left out. One `groups` leaves unanswered is noted and
    /// dropped; one past a limit is noted, and its sender told. Its number
    /// is taken here, and a command's stop written, so what this chat sends
    /// next comes after it.
    pub fn push(&self, message: M) {
        if !answered(&message, self.0.groups) {
            unanswered(&message);
            return;
        }
        let received = self.received(&message);
        self.enter(
            Entry {
                message,
                received,
                place: None,
            },
            false,
        );
    }

    /// What's taken of `message` as it's received, and whether its chat had
    /// another answered or waiting then.
    fn received(&self, message: &M) -> Received {
        let behind = (self.0.waiting().threads).contains_key(&message.thread());
        let received = self.0.answers.received(&self.0.bridge, message);
        received.behind(behind)
    }

    /// [`Queue::push`]es `message`, which its chat service names `id` and
    /// gave as `event`, kept until it's answered: a bridge started again
    /// goes on with it ([`Queue::restore`]). Once this returns, the service
    /// may be told it was taken. One taken before is let go.
    pub fn take(&self, id: &str, event: &serde_json::Value, message: M) {
        if !answered(&message, self.0.groups) {
            unanswered(&message);
            return;
        }
        // Before a command's stop is written: it's written once.
        if self.0.store.knows(id) {
            return;
        }
        let received = self.received(&message);
        if let Some(place) = self.0.store.take(id, event, received.number) {
            self.enter(
                Entry {
                    message,
                    received,
                    place,
                },
                false,
            );
        }
    }

    /// Goes on with what an earlier bridge kept, before any new message:
    /// each event is read by `read`, as a new one is, and one it no longer
    /// reads (its sender may not talk to the agent now) is let go. Each has
    /// the number it had, so what was stopped since holds it back. The
    /// sender of one that was begun is told, unless the harness kept its
    /// answer, and an answer that's known is sent. One begun on [`TRIES`]
    /// times by a bridge that then ended is let go. None is left out for
    /// want of room, as its sender may have been told it's kept. Only the
    /// first call finds any.
    pub fn restore(&self, read: impl Fn(&serde_json::Value) -> Option<M>) {
        for left in self.0.store.left() {
            let Some(message) = read(&left.event) else {
                note(
                    "Not answering a message that waited: its sender may not talk to the agent now",
                );
                left.place.over();
                continue;
            };
            let recovers = left.begun == Some(Begun::HarnessKeeps) && self.0.recover;
            let words = match (left.answer, left.begun) {
                (Some(answer), _) => Some(answer),
                (None, Some(_)) => Some(LOST_MIDWAY.to_string()),
                (None, None) => (left.tries >= TRIES).then(|| GIVEN_UP.to_string()),
            };
            let Some(words) = words else {
                let received = (self.0.answers).again(&self.0.bridge, &message, left.number);
                self.enter(
                    Entry {
                        message,
                        received,
                        place: Some(left.place),
                    },
                    true,
                );
                continue;
            };
            if (recovers && words == LOST_MIDWAY) || !answered(&message, self.0.groups) {
                left.place.over();
                continue;
            }
            self.0.waiting().left_out.push_back(Telling {
                message: Arc::new(message),
                words,
                place: Some(left.place),
            });
            self.0.changed.notify_one();
        }
    }

    /// Puts `entry` in, whatever waits already where it was `kept`.
    fn enter(&self, entry: Entry<M>, kept: bool) {
        let message = &entry.message;
        if !answered(message, self.0.groups) {
            unanswered(message);
            entry.over();
            return;
        }
        let urgent = message.member().is_none() && self.0.answers.urgent(&self.0.bridge, message);
        let mut waiting = self.0.waiting();
        if waiting.ended {
            waiting.late(entry);
            drop(waiting);
            self.0.changed.notify_one();
            return;
        }
        match urgent {
            true => waiting.urgent.push_back(entry),
            false if kept => waiting.wait(Sender::of(&entry.message), entry),
            false => waiting.put(entry),
        }
        drop(waiting);
        self.0.changed.notify_one();
    }
}

impl<M> Drop for Queue<M> {
    fn drop(&mut self) {
        self.0.waiting().ended = true;
        self.0.changed.notify_one();
    }
}

impl<M: Carried> Messages<M> {
    /// Waits until something was put in, or the queue dropped.
    pub(super) async fn changed(&self) {
        self.0.changed.notified().await;
    }

    pub(super) fn ended(&self) -> bool {
        self.0.waiting().ended
    }

    /// The most threads answered at once.
    pub(super) fn at_once(&self) -> usize {
        at_once(&self.0.bridge)
    }

    pub(super) fn next_turn(&self) -> Option<(String, Entry<M>)> {
        self.0.waiting().turn()
    }

    /// `thread`'s turn is over.
    pub(super) fn answered(&self, thread: String) {
        self.0.waiting().answered(thread);
    }

    /// The next of the owner's urgent messages, begun until
    /// [`Messages::replied`]: at most [`super::MAX_URGENT`] at once.
    pub(super) fn next_urgent(&self) -> Option<Entry<M>> {
        let mut waiting = self.0.waiting();
        if waiting.replying >= super::MAX_URGENT {
            return None;
        }
        let entry = waiting.urgent.pop_front()?;
        waiting.replying += 1;
        Some(entry)
    }

    /// An urgent message is answered.
    pub(super) fn replied(&self) {
        self.0.waiting().replying -= 1;
    }

    /// The next message whose sender is to be told of it.
    pub(super) fn left_out(&self) -> Option<Telling<M>> {
        self.0.waiting().left_out.pop_front()
    }

    /// Waits until the bridge is asked to stop, and how.
    pub(super) async fn stopping(&self) -> Ending {
        self.0.stopping.begun().await
    }

    /// Takes no more, and lets go of all that waits ([`Waiting::leave`]).
    /// Who comes later is told by [`Messages::left_out`].
    pub(super) fn leave(
        &self,
        ending: Ending,
        handed: Vec<(Arc<M>, Option<Place>, Option<&'static str>)>,
        unanswered: Vec<(Arc<M>, Option<Place>)>,
    ) -> VecDeque<Telling<M>> {
        (self.0.waiting()).leave(ending.pausing, handed, unanswered)
    }
}

#[cfg(test)]
pub(super) mod tests;
