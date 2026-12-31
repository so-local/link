//! Who waits for an answer besides the one whose message began the turn
//! ([`Senders`]), and where each answer goes as it's written.

use super::*;
use crate::waiting;

/// Whose conversation, and which: its agent's owner and ID, and its thread.
type Key = (String, String, Thread);

fn key(agent: &Agent, thread: &Thread) -> Key {
    (agent.owner().into(), agent.id().into(), thread.clone())
}

struct Sender {
    id: u64,
    /// Its message, by the ID it's kept as.
    message: String,
    /// Whether a person sent it, whose chat shows its answer.
    person: bool,
    /// The answer that read its message, not told it yet.
    given: Option<Given>,
    /// About to leave its message to the running turn.
    leaving: bool,
}

/// An answer given to a sender waiting for it.
#[derive(Clone)]
pub(super) struct Given {
    pub(super) answer: Event,
    /// Whether the chat is shown it as another message's.
    pub(super) shown: bool,
    /// Whether it's another's to keep should this sender go: the turn's
    /// caller's, another sender's, or the chat's already.
    pub(super) held: bool,
    /// Whether it read a person's message whose chat is shown it by
    /// nobody else.
    pub(super) for_chat: bool,
    /// What of it is this sender's, to keep where it isn't told.
    pub(super) part: Part,
}

impl Given {
    /// It, as it's kept where its sender isn't told it.
    fn kept(&self) -> Owing {
        Owing {
            seq: self.answer.seq,
            part: self.part,
        }
    }
}

/// Who has an answer given to those whose messages it read.
#[derive(Clone, Copy)]
struct Held {
    /// Whether the chat is shown it.
    shown: bool,
    /// Whether anyone has it, to keep should they go.
    held: bool,
}

/// The senders waiting in this process, by conversation: each from
/// before its message is written until it's told an answer or goes away.
#[derive(Default)]
pub(super) struct Senders {
    waiting: std::sync::Mutex<std::collections::HashMap<Key, Vec<Sender>>>,
    last: AtomicU64,
}

impl Senders {
    fn waiting(&self) -> std::sync::MutexGuard<'_, std::collections::HashMap<Key, Vec<Sender>>> {
        self.waiting.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Gives `answer` to each sender whose message, in `events`, it's the
    /// first to have read, `held` as it was before: how it's held then.
    /// One sender alone shows it to the chat, and one alone holds it.
    fn give(
        &self,
        (agent, thread): (&Agent, &Thread),
        answer: &Event,
        events: &[Event],
        mut held: Held,
        person: bool,
    ) -> (Held, bool) {
        let mut given = false;
        let read: Vec<&String> = waiting::first_read(events, answer.seq)
            .filter_map(|message| message.id.as_ref())
            .collect();
        let mut waiting = self.waiting();
        let mut read: Vec<&mut Sender> = waiting
            .get_mut(&key(agent, thread))
            .into_iter()
            .flatten()
            .filter(|sender| sender.given.is_none() && read.contains(&&sender.message))
            .collect();
        // A person's chat is shown it first, whoever waited longest.
        read.sort_by_key(|sender| !sender.person);
        for sender in read {
            let shows = sender.person && !held.shown;
            // A firing that has it takes it where it goes itself.
            let part = match held.held {
                true => Part::Chat,
                false => Part::Whole,
            };
            sender.given = Some(Given {
                part,
                answer: answer.clone(),
                shown: held.shown,
                held: held.held && !shows,
                for_chat: person && !shows && !held.shown && !held.held,
            });
            held.shown |= shows;
            held.held = true;
            given = true;
        }
        (held, given)
    }

    /// Whether any sender of `agent`'s waits.
    pub(super) fn any(&self, agent: &Agent) -> bool {
        let mut keys = self.waiting();
        keys.retain(|_, senders| !senders.is_empty());
        (keys.keys()).any(|(owner, id, _)| owner == agent.owner() && id == agent.id())
    }

    /// How many senders have come so far.
    pub(super) fn begun(&self) -> u64 {
        self.last.load(Ordering::SeqCst)
    }

    /// Whether a sender waits to be told what answers `event`.
    pub(super) fn wait_for(&self, agent: &Agent, thread: &Thread, event: &Event) -> bool {
        self.waiting()
            .get(&key(agent, thread))
            .into_iter()
            .flatten()
            .any(|sender| !sender.leaving && event.id.as_ref() == Some(&sender.message))
    }
}

/// One sender's place among those waiting ([`Senders`]). Dropped, it
/// waits no more, and an answer it was given and never took is kept for
/// the chat.
pub(super) struct Sending<'a> {
    harness: &'a Harness,
    agent: &'a Agent,
    thread: &'a Thread,
    id: u64,
}

impl Sending<'_> {
    fn with<T>(&self, change: impl FnOnce(&mut Sender) -> T) -> Option<T> {
        self.harness
            .senders
            .waiting()
            .get_mut(&key(self.agent, self.thread))?
            .iter_mut()
            .find(|sender| sender.id == self.id)
            .map(change)
    }

    /// Its message is the one kept as `id`: sent again, the first's.
    pub(super) fn named(&self, id: Option<&String>) {
        if let Some(id) = id {
            self.with(|sender| sender.message = id.clone());
        }
    }

    /// Whether it's about to leave its message to the running turn, which
    /// then has nobody else to count on for it.
    pub(super) fn leaving(&self, leaving: bool) {
        self.with(|sender| sender.leaving = leaving);
    }

    /// The answer it was given, once.
    pub(super) fn given(&self) -> Option<Given> {
        self.with(|sender| sender.given.take()).flatten()
    }

    /// Waits no more: what it was given by then, as [`Self::given`].
    pub(super) fn leave(self) -> Option<Given> {
        self.gone()
    }

    fn gone(&self) -> Option<Given> {
        let mut waiting = self.harness.senders.waiting();
        let key = key(self.agent, self.thread);
        let senders = waiting.get_mut(&key)?;
        let at = senders.iter().position(|sender| sender.id == self.id)?;
        let sender = senders.remove(at);
        if senders.is_empty() {
            waiting.remove(&key);
        }
        sender.given
    }
}

impl Drop for Sending<'_> {
    fn drop(&mut self) {
        if let Some(given) = self.gone().filter(|given| !given.held) {
            self.harness.untaken(self.agent, self.thread, given.kept());
        }
    }
}

/// The answers a caller heard, by their number in its conversation, that
/// are its to have and nobody else's to keep: a turn may give several, and
/// none is delivered until it's given them all, so whoever answers it keeps
/// these should it go before.
#[derive(Clone, Default)]
pub struct Heard(Arc<std::sync::Mutex<Hearing>>);

#[derive(Default)]
struct Hearing {
    own: Vec<Owing>,
    for_chat: bool,
}

impl Heard {
    /// Says one read a person's message, and their chat is shown it by
    /// nobody else.
    fn for_chat(&self) {
        self.hearing().for_chat = true;
    }

    /// Whether one is for the chat too ([`Self::for_chat`]).
    pub(crate) fn is_for_chat(&self) -> bool {
        self.hearing().for_chat
    }

    fn hearing(&self) -> std::sync::MutexGuard<'_, Hearing> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn add(&self, kept: Owing) {
        self.hearing().own.push(kept);
    }

    /// Each so far, still its own.
    pub(crate) fn so_far(&self) -> Vec<Owing> {
        self.hearing().own.clone()
    }

    /// Takes each so far, to be kept once: none is this caller's after.
    pub(crate) fn take(&self) -> Vec<Owing> {
        std::mem::take(&mut self.hearing().own)
    }

    /// [`Self::take`], but answer `cut`, which stays its own.
    pub(crate) fn takes(&self, cut: Option<u64>) -> Vec<Owing> {
        let own = &mut self.hearing().own;
        own.extract_if(.., |kept| Some(kept.seq) != cut).collect()
    }
}

/// How a turn's caller is told: its answer, once, as soon as it's whole,
/// and which answers it heard.
pub struct Telling {
    pub(super) answer: tokio::sync::oneshot::Sender<Event>,
    heard: Heard,
}

impl Telling {
    pub fn new(answer: tokio::sync::oneshot::Sender<Event>, heard: Heard) -> Self {
        Self { answer, heard }
    }
}

/// The caller of a turn: where it hears its answer, and is told it before
/// the turn ends.
pub(super) struct Caller<'a> {
    pub(super) pieces: &'a mpsc::Sender<String>,
    pub(super) told: &'a std::sync::Mutex<Option<Telling>>,
    /// Whether it may be told before the turn ends.
    telling: bool,
    /// Whether a person's message began the turn, whose chat shows what
    /// it's told: a firing's answer may go elsewhere.
    person: bool,
}

impl<'a> Caller<'a> {
    pub(super) fn new(
        pieces: &'a mpsc::Sender<String>,
        told: &'a std::sync::Mutex<Option<Telling>>,
        person: bool,
    ) -> Self {
        let telling = told.lock().unwrap_or_else(|e| e.into_inner()).is_some();
        Self {
            pieces,
            told,
            telling,
            person,
        }
    }

    /// Told its answer: it went with that.
    pub(super) fn told(&self) -> bool {
        self.telling
            && self
                .told
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_none()
    }

    /// Whether it hears what the turn answers now.
    pub(super) fn hears(&self) -> bool {
        !self.told() && !self.pieces.is_closed()
    }
}

impl Harness {
    /// A place among those waiting for the answer to the message kept as
    /// `message`, taken before it's written.
    pub(super) fn sending<'a>(
        &'a self,
        agent: &'a Agent,
        thread: &'a Thread,
        message: String,
        person: bool,
    ) -> Sending<'a> {
        let id = self.senders.last.fetch_add(1, Ordering::Relaxed);
        self.senders
            .waiting()
            .entry(key(agent, thread))
            .or_default()
            .push(Sender {
                id,
                message,
                person,
                given: None,
                leaving: false,
            });
        Sending {
            harness: self,
            agent,
            thread,
            id,
        }
    }

    /// Sends `answer`, just written as the last of `events`, where it's
    /// heard: its turn's `caller`, and each sender waiting whose message
    /// it's the first to read. One chat is shown it once. Heard by none,
    /// it's kept for the chat now, so nothing that happens to the turn
    /// after loses it.
    pub(super) fn heard_by(
        &self,
        (agent, thread): (&Agent, &Thread),
        caller: &Caller<'_>,
        answer: &Event,
        events: &[Event],
    ) {
        let hears = caller.hears();
        let mut for_chat = false;
        let mut held = Held {
            shown: hears && caller.person,
            held: hears,
        };
        // Interrupted, it leaves its messages to answer.
        if waiting::finished(answer) {
            let person = waiting::first_read(events, answer.seq).any(Event::from_person);
            let (now, given) = self
                .senders
                .give((agent, thread), answer, events, held, person);
            held = now;
            if given {
                self.compacting.wake();
            }
            // A firing's alone, which may go elsewhere.
            for_chat = person && !held.shown;
        }
        if hears && let Some(telling) = &*caller.told.lock().unwrap_or_else(|e| e.into_inner()) {
            let mut heard = telling.heard.hearing();
            // A firing's, and the chat is shown it as a person's: only
            // whoever answers the firing knows whether that's one place.
            let part = match held.shown && !caller.person {
                true => Part::Firing,
                false => Part::Whole,
            };
            heard.own.push(Owing {
                seq: answer.seq,
                part,
            });
            heard.for_chat |= for_chat;
        }
        if !held.held
            && (answer.is_answer() || answer.is_failure())
            && let Err(err) =
                off_runtime(|| self.keep_read(agent, thread, answer.seq.into(), events))
        {
            crate::warn!(crate::said::in_chat(agent, thread) => "keeping its answer: {err:#}");
        }
    }

    /// Tells a sender the answer it was `given`, on its pieces, or that
    /// it's one its chat is shown already.
    pub(super) async fn tell_sender(
        &self,
        (agent, thread): (&Agent, &Thread),
        given: Given,
        (pieces, told): (&mpsc::Sender<String>, &std::sync::Mutex<Option<Telling>>),
        begun: Option<tokio::sync::oneshot::Sender<()>>,
    ) -> anyhow::Result<Asked> {
        let kept = given.kept();
        let Given {
            answer,
            shown,
            held,
            for_chat,
            part: _,
        } = given;
        if let Some(begun) = begun {
            if shown {
                return Ok(Asked::Steered);
            }
            if begun.send(()).is_err() {
                link_format::aside_failed("send to a listener", &"nothing is listening");
            }
        }
        anyhow::ensure!(!answer.failed, "the turn it joined failed");
        if shown {
            return Ok(Asked::Along(Box::new(answer)));
        }
        let heard = pieces.send(answer.text.clone()).await.is_ok();
        if !heard {
            link_format::aside_failed("send to a listener", &"nothing is listening");
        }
        if !held {
            match &*told.lock().unwrap_or_else(|e| e.into_inner()) {
                // Its own from here on.
                Some(telling) if heard => {
                    telling.heard.add(kept);
                    if for_chat {
                        telling.heard.for_chat();
                    }
                }
                None if heard => {}
                _ => off_runtime(|| self.untaken(agent, thread, kept)),
            }
        }
        Ok(Asked::Answered(Box::new(answer)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A turn's caller as its answer is written, and after.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Calling {
        Hears,
        /// Hears it, and goes before the turn ends.
        HearsThenGoes,
        Gone,
        /// Told an answer before, and went with it.
        Told,
    }

    /// Whose message began the turn, and where its answer goes.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Began {
        Person,
        /// A firing that answers in the chat.
        InChat,
        /// A firing that answers somewhere else.
        Elsewhere,
    }

    /// Another person's sender, whose message the answer read too.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Waiting {
        None,
        Takes,
        Goes,
    }

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Ending {
        Answer,
        Failure,
        Interrupted,
    }

    /// How often the chat is shown one answer, or told its failure.
    fn shown(
        began: Began,
        calling: Calling,
        waiting: Waiting,
        written: Ending,
        early: bool,
    ) -> usize {
        let person = began == Began::Person;
        let root = link_test_kit::TempDir::new("senders");
        let agent = Agent::new("main").unwrap();
        let thread = Thread::new("telegram:42").unwrap();
        let mut agents = Agents::default();
        let files = crate::agent::Folder::flat(&root.join("files"));
        agents.add(agent.clone(), root.join("home"), files);
        let store = Arc::new(crate::store::Files::new(agents.clone()));
        let harness = Harness::new(agents, store.clone()).unwrap();
        let mut events = vec![];
        let mut write = |mut event: Event| {
            harness
                .append_next(&agent, &thread, &mut event, &mut events)
                .unwrap();
            event
        };
        write(Event {
            from: (!person).then(|| "schedule:a1b2c3d4e5f6".into()),
            ..Event::user("First.")
        });
        let mut steered = Event::user("Second.");
        steered.name_message().unwrap();
        let sending = (waiting != Waiting::None).then(|| {
            let id = steered.id.clone().unwrap();
            harness.sending(&agent, &thread, id, true)
        });
        let seen = write(steered).seq;
        let answer = write(Event {
            role: event::ASSISTANT.into(),
            text: match written {
                Ending::Failure => "It failed; your owner was told why.",
                _ => "Hi.",
            }
            .into(),
            failed: written == Ending::Failure,
            interrupted: written == Ending::Interrupted,
            seen,
            ..Event::default()
        });
        // The chat's from the bridge's look at what's kept, each let go.
        let look = || {
            let kept = harness.texts(&agent, store.recovered(&agent));
            let ids: Vec<String> = kept.iter().filter_map(|kept| kept.id.clone()).collect();
            harness.delivered(&agent, &ids);
            // Nobody who's sent it was told why.
            assert!(kept.iter().all(|kept| !kept.text.contains("was told why")));
            kept.iter()
                // As its bridge decides, from where the firing's is owed.
                .filter(|kept| match began {
                    Began::InChat => !kept.along,
                    _ => kept.for_chat || kept.from.is_none(),
                })
                .count()
        };

        let (pieces, received) = mpsc::channel(64);
        let mut received = Some(received);
        let (tell, _told) = tokio::sync::oneshot::channel();
        let heard = Heard::default();
        let told = std::sync::Mutex::new(Some(Telling::new(tell, heard.clone())));
        let caller = Caller::new(&pieces, &told, person);
        match calling {
            Calling::Gone => drop(received.take()),
            Calling::Told => drop(told.lock().unwrap().take()),
            Calling::Hears | Calling::HearsThenGoes => {}
        }
        harness.heard_by((&agent, &thread), &caller, &answer, &events);
        let mut shown = if early { look() } else { 0 };
        if let Some(sending) = sending {
            match waiting {
                Waiting::Takes => shown += usize::from(sending.given().is_some_and(|g| !g.shown)),
                _ => drop(sending),
            }
        }
        match calling {
            Calling::Hears if began == Began::Elsewhere => {
                shown += usize::from(heard.is_for_chat());
            }
            // All it heard but what the chat is shown as another's.
            Calling::Hears => {
                shown += heard.take().iter().filter(|kept| !kept.along()).count();
            }
            // As whoever answers it does once it finds it gone.
            _ => {
                for kept in heard.take() {
                    harness.untaken(&agent, &thread, kept);
                }
            }
        }
        shown + look() + look()
    }

    /// Whoever hears an answer, goes or was told one before, and whenever
    /// the bridge looks, the chat is shown it once: never twice, and never
    /// not at all.
    #[test]
    fn a_chat_is_shown_each_answer_once() {
        use {Calling::*, Ending as A, Waiting as W};
        for began in [Began::Person, Began::InChat, Began::Elsewhere] {
            for calling in [Hears, HearsThenGoes, Gone, Told] {
                for waiting in [W::None, W::Takes, W::Goes] {
                    for written in [A::Answer, A::Failure, A::Interrupted] {
                        for early in [true, false] {
                            // Interrupted, one that goes elsewhere leaves
                            // the person's message to answer.
                            let left = written == A::Interrupted
                                && began == Began::Elsewhere
                                && calling == Hears;
                            assert_eq!(
                                shown(began, calling, waiting, written, early),
                                usize::from(!left),
                                "{began:?}, {calling:?}, {waiting:?}, {written:?}, {early}"
                            );
                        }
                    }
                }
            }
        }
    }
}
