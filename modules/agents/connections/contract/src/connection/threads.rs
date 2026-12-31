use std::{
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, Weak},
    task::{Context, Poll, ready},
};

use tokio::sync::watch;

use super::queue::{Entry, Telling};
use super::waiting::Place;
use super::work::Received;
use super::*;
use crate::constants::{
    HELD_LET_GO, LET_GO, OLD_AFTER, PAUSED_MIDWAY, SEND_AGAIN, SEND_AGAIN_MOST, STOPPED_MIDWAY,
    TELLING, UNSENT, UNSENT_IN_THREAD,
};
use link_format::{Exit, Report};
use std::collections::VecDeque;

pub use link_model_contract::chat::lines::SseLines;

/// The most threads [`per_thread`] answers at once where the connection's
/// `at_once` says nothing: each is a model's stream, its tools' sessions
/// and its edits against the platform's limits.
pub const MAX_ANSWERING: usize = 16;

/// The most urgent replies (an answer to a question, a command) answered
/// at once beside the queue: past it, one waits for another to end, so a
/// flood of them never runs unbounded.
pub const MAX_URGENT: usize = 8;

/// Answers `messages` one at a time per thread, and threads side by side
/// (the connection's `at_once` of them, the rest in turn): each thread's in the
/// order they came, while a long answer in one chat holds up no other.
/// The owner's answer to a question, or command, is answered at once,
/// beside its thread's turn: that turn may be waiting for it. `answer`
/// answers one, and `tell` says a text where a message came
/// ([`crate::constants::LEFT_OUT`] where the queue had no room for it): an
/// error where that couldn't be sent, and words kept are told again until
/// they can be, or the connection refuses them ([`reply_refused`]). Ends once the queue is dropped and
/// all it held is answered, or once the bridge is asked to stop (its
/// program told to end). Then an answer that only has to be said is said,
/// no other turn goes on, and each person is told what became of theirs
/// ([`Turn`]), the owner first.
pub async fn per_thread<M, F, Fut, T, Told>(messages: Messages<M>, answer: F, tell: T)
where
    M: Carried,
    F: Fn(Arc<M>) -> Fut,
    Fut: Future<Output = anyhow::Result<()>>,
    T: Fn(Arc<M>, String) -> Told,
    Told: Future<Output = anyhow::Result<()>>,
{
    use futures_util::StreamExt;
    use futures_util::stream::FuturesUnordered;

    let mut answering = FuturesUnordered::new();
    let mut replies = FuturesUnordered::new();
    let mut telling = FuturesUnordered::new();
    let begin = |thread: Option<String>, entry: Entry<M>| {
        let owners = entry.message.member().is_none() && !entry.message.in_group();
        let (message, turn) = (
            Arc::new(entry.message),
            Turn::of(entry.received, entry.place, owners),
        );
        if let Some(place) = &turn.place
            && let Err(err) = place.trying()
        {
            warn(&format!(
                "counting a turn on a message that waited: {err:#}"
            ));
        }
        let answered = {
            let (turn, answer) = (turn.clone(), answer(message.clone()));
            let (tell, message) = (&tell, message.clone());
            async move {
                turn.telling(answer, |words| {
                    // What's sent of it isn't the answer's.
                    TURN.scope(Turn::default(), tell(message, words))
                })
                .await
            }
        };
        let answer = Box::pin(TURN.scope(turn.clone(), answered));
        Begun {
            thread,
            message,
            turn,
            answer,
        }
    };
    // Given back where it's to be told again.
    let tell = |telling: Telling<M>| {
        let told = tell(telling.message.clone(), telling.words.clone());
        let told = TURN.scope(
            Turn::of(Received::default(), telling.place.clone(), false),
            told,
        );
        async move { telling.after(told.await) }
    };
    let mut unsent = Unsent(VecDeque::new());
    let mut again = FuturesUnordered::new();
    let mut wait = SEND_AGAIN;
    // As many as wait on held conversations, which are only so many.
    let mut held: Vec<Held<M>> = Vec::new();
    let waits = |held: &mut Vec<Held<M>>, more: Option<Held<M>>| {
        held.retain(Held::still);
        held.extend(more);
    };
    let ending = loop {
        // Read before what waits: nothing comes after it's true.
        let ended = messages.ended();
        // As many as the queue let skip their turn.
        while let Some(entry) = messages.next_urgent() {
            replies.push(begin(None, entry));
        }
        while answering.len() < messages.at_once()
            && let Some((thread, entry)) = messages.next_turn()
        {
            answering.push(begin(Some(thread), entry));
        }
        while telling.len() < TELLING
            && let Some(left_out) = messages.left_out()
        {
            telling.push(tell(left_out));
        }
        if again.is_empty()
            && let Some(telling) = unsent.0.pop_front()
        {
            again.push(after(wait, tell(telling)));
        }
        if ended && answering.is_empty() && replies.is_empty() && telling.is_empty() {
            return;
        }
        tokio::select! {
            ending = messages.stopping() => break ending,
            () = messages.changed(), if !ended => {}
            Some((thread, left, more)) = answering.next(), if !answering.is_empty() => {
                waits(&mut held, more);
                if let Some(thread) = thread {
                    messages.answered(thread);
                }
                unsent.extend(left);
            }
            Some((_, left, more)) = replies.next(), if !replies.is_empty() => {
                waits(&mut held, more);
                messages.replied();
                unsent.extend(left);
            }
            Some(left) = telling.next(), if !telling.is_empty() => unsent.extend(left),
            Some(left) = again.next(), if !again.is_empty() => {
                wait = match &left {
                    Some(_) => (wait * 2).min(SEND_AGAIN_MOST),
                    None => SEND_AGAIN,
                };
                unsent.extend(left);
            }
        }
    };
    // What couldn't be sent stays kept for the next bridge.
    drop((unsent, again));
    let mut finishing = FuturesUnordered::new();
    let (mut handed, mut unanswered) = (Vec::new(), Vec::new());
    for begun in replies.into_iter().chain(answering) {
        let place = begun.turn.place();
        match begun.turn.give_up() {
            Reached::Said => finishing.push(begun),
            Reached::Handed { kept } => {
                let words = match (kept, ending.pausing) {
                    (true, false) => None,
                    (true, true) => Some(PAUSED_MIDWAY),
                    (false, _) => Some(STOPPED_MIDWAY),
                };
                handed.push((begun.message, place, words));
            }
            Reached::Here | Reached::GivenUp => unanswered.push((begun.message, place)),
        }
    }
    let mut stopped = messages.leave(ending, handed, unanswered);
    // Looked at last: what was on its way and never went waits again.
    if ending.pausing {
        stopped.extend(Held::let_go(held));
    }
    // The notices under way end beside these, and hold up none.
    let mut notices = std::mem::take(&mut telling);
    loop {
        // What came meanwhile too.
        while telling.len() < TELLING
            && let Some(next) = stopped.pop_front().or_else(|| messages.left_out())
        {
            telling.push(tell(next));
        }
        if telling.is_empty() && finishing.is_empty() && notices.is_empty() {
            return;
        }
        tokio::select! {
            () = messages.changed() => {}
            Some(_) = telling.next(), if !telling.is_empty() => {}
            Some(_) = notices.next(), if !notices.is_empty() => {}
            Some(_) = finishing.next(), if !finishing.is_empty() => {}
        }
    }
}

/// `sending`, begun `wait` from now.
#[expect(
    clippy::disallowed_methods,
    reason = "backs off before sending again what couldn't be sent"
)]
async fn after<F: Future>(wait: std::time::Duration, sending: F) -> F::Output {
    tokio::time::sleep(wait).await;
    sending.await
}

impl<M> Telling<M> {
    /// What's left to tell once it was `told`: itself, where that failed
    /// and it's kept. Else its place goes.
    fn after(self, told: anyhow::Result<()>) -> Option<Self> {
        let place = self.place.as_ref();
        if let Err(err) = told {
            let again =
                !self.words.is_empty() && !reply_refused(&err) && place.is_some_and(Place::unsent);
            warn(&format!(
                "couldn't send what a message is told{}: {err:#}",
                match again {
                    true => ", which is tried again",
                    false => "",
                }
            ));
            if again {
                return Some(self);
            }
        }
        place.into_iter().for_each(Place::over);
        None
    }
}

/// What couldn't be sent, to be sent again, in turn.
struct Unsent<M>(VecDeque<Telling<M>>);

impl<M: Carried> Unsent<M> {
    /// Keeps `telling` until it's sent. Past [`UNSENT_IN_THREAD`] and
    /// [`UNSENT`] the answer first in turn goes, a member's before the
    /// owner's, and its conversation is told [`LET_GO`] in its place, once.
    fn extend(&mut self, telling: Option<Telling<M>>) {
        let Some(telling) = telling else {
            return;
        };
        let thread = telling.message.thread();
        if telling.words == LET_GO && self.told_in(&thread) {
            return telling.place.iter().for_each(Place::over);
        }
        self.0.push_back(telling);
        let answers = |of: &dyn Fn(&Telling<M>) -> bool| {
            let is = |t: &&Telling<M>| t.words != LET_GO && of(t);
            self.0.iter().filter(is).count()
        };
        let here = |t: &Telling<M>| t.message.thread() == thread;
        let member = |t: &Telling<M>| t.message.member().is_some();
        if answers(&here) > UNSENT_IN_THREAD {
            self.let_go(here);
        } else if answers(&|_| true) > UNSENT {
            match answers(&member) {
                0 => self.let_go(|_| true),
                _ => self.let_go(member),
            }
        }
    }

    /// Whether `thread` is to be told that answers were let go.
    fn told_in(&self, thread: &str) -> bool {
        let told = |t: &Telling<M>| t.words == LET_GO && t.message.thread() == thread;
        self.0.iter().any(told)
    }

    /// Lets go of the first answer in turn that `of` picks.
    fn let_go(&mut self, of: impl Fn(&Telling<M>) -> bool) {
        let first = (self.0.iter()).position(|t| t.words != LET_GO && of(t));
        let Some(mut telling) = first.and_then(|at| self.0.remove(at)) else {
            return;
        };
        let thread = telling.message.thread();
        warn(&format!(
            "too many answers can't be sent: letting go of one in {thread}"
        ));
        let told = self.0.iter().filter(|t| t.words == LET_GO).count();
        let Some(place) = &telling.place else {
            return;
        };
        if told >= UNSENT || self.told_in(&thread) {
            return place.over();
        }
        if let Err(err) = place.answered(LET_GO) {
            warn(&format!("keeping word of an answer let go: {err:#}"));
        }
        telling.words = LET_GO.into();
        self.0.push_back(telling);
    }
}

/// How many parts of what's said of the message this task answers, or of
/// what `send` sends, are in its chat already, from the first: words too long for one message go on
/// from there when they're sent again.
pub fn parts_sent() -> usize {
    if let Some(sent) = super::sends::counted() {
        return sent;
    }
    (Turn::current().place()).map_or(0, |place| place.parts_sent())
}

/// The first `parts` of what's said of the message this task answers, or
/// of what `send` sends, are in its chat, `of` them all. Written down only between two, since the
/// last ends it.
pub fn part_sent(parts: usize, of: usize) {
    if super::sends::count(parts, of) {
        return;
    }
    if let Some(place) = Turn::current().place()
        && parts < of
        && parts > place.parts_sent()
        && let Err(err) = place.sent(parts)
    {
        warn(&format!("keeping how much of an answer is sent: {err:#}"));
    }
}

/// Runs `saying`, which says something beside what's said of the message
/// this task answers, so its parts aren't counted as that's.
pub async fn aside<F: Future>(saying: F) -> F::Output {
    TURN.scope(Turn::default(), saying).await
}

/// A message whose sender was told that it waits until its conversation goes
/// on.
struct Held<M> {
    message: Arc<M>,
    /// Where it's kept: none for one that a command brought.
    place: Option<Place>,
    /// Gone once it doesn't wait.
    waits: Weak<()>,
}

impl<M: Carried> Held<M> {
    fn still(&self) -> bool {
        self.waits.strong_count() > 0
    }

    /// Lets go of those of `held` that still wait, each chat told once.
    fn let_go(held: Vec<Self>) -> Vec<Telling<M>> {
        let mut told = std::collections::HashSet::new();
        held.into_iter()
            .filter(Self::still)
            .inspect(|held| held.place.iter().for_each(Place::over))
            .filter(|held| told.insert(held.message.chat()))
            .map(|held| Telling {
                message: held.message,
                words: HELD_LET_GO.into(),
                place: None,
            })
            .collect()
    }
}

/// A message being answered: its thread, when it's that thread's turn.
struct Begun<M, F> {
    thread: Option<String>,
    message: Arc<M>,
    turn: Turn,
    answer: Pin<Box<tokio::task::futures::TaskLocalFuture<Turn, F>>>,
}

impl<M, F: Future<Output = anyhow::Result<()>>> Future for Begun<M, F> {
    /// Its thread, its answer where that's still to be sent, and what it
    /// brought where that waits on.
    type Output = (Option<String>, Option<Telling<M>>, Option<Held<M>>);

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let sent = ready!(self.answer.as_mut().poll(cx));
        let telling = Telling {
            message: self.message.clone(),
            words: self.turn.words().unwrap_or_default(),
            place: self.turn.place(),
        };
        let left = telling.after(sent);
        let held = self.turn.held(&self.message);
        Poll::Ready((self.thread.take(), left, held))
    }
}

/// How far a message got, which a stop tells its sender by.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Reached {
    /// It's in the bridge alone.
    #[default]
    Here,
    /// It was handed on, or may have been: work on it may be under way.
    Handed {
        /// Whether its answer is kept and sent with nobody waiting for it
        /// ([`Bridge::recover`]): not before the harness said it took it.
        kept: bool,
    },
    /// Its answer is known, and has only to be said.
    Said,
    /// A stop gave it up while it was in the bridge: it's never handed on.
    GivenUp,
}

/// The turn answering a message, told how far it is, and where the message
/// is kept.
#[derive(Clone, Default)]
pub(super) struct Turn {
    reached: Arc<Mutex<Reached>>,
    /// What was taken of the message as it was received.
    received: Received,
    /// Its answer, once known.
    words: Arc<Mutex<Option<String>>>,
    place: Option<Place>,
    /// Whether it's the owner's, in their direct chat.
    owners: bool,
    /// Whether it waits for the turn under way, whatever the agent does
    /// with others.
    queued: Arc<std::sync::atomic::AtomicBool>,
    /// Whether it waits until its conversation goes on, kept past this
    /// turn.
    waits: Arc<std::sync::atomic::AtomicBool>,
    /// What lasts as long as what this turn brought waits so, a command's
    /// too.
    held: Arc<Mutex<Option<Weak<()>>>>,
    /// Marks a message kept elsewhere as begun ([`Self::elsewhere`]), and who
    /// has its answer then.
    begin: Option<Begins>,
    /// What its sender is told while it still waits.
    tells: Arc<watch::Sender<Option<&'static str>>>,
}

/// Marks a message as begun where it's kept: an error, and the harness must
/// not get it.
pub(super) type Begins = Arc<dyn Fn(waiting::Begun) -> anyhow::Result<()> + Send + Sync>;

impl Turn {
    pub(super) fn of(received: Received, place: Option<Place>, owners: bool) -> Self {
        Self {
            received,
            place,
            owners,
            ..Self::default()
        }
    }

    /// One whose message is kept elsewhere, received as `number`, which
    /// `begin` marks as begun.
    pub(super) fn elsewhere(
        number: Option<link_interactions::stops::Number>,
        begin: Begins,
    ) -> Self {
        Self {
            received: Received::numbered(number),
            begin: Some(begin),
            ..Self::default()
        }
    }

    /// Whether its message is kept elsewhere.
    pub(super) fn is_elsewhere(&self) -> bool {
        self.begin.is_some()
    }

    /// Whether the harness may have its message.
    pub(super) fn is_handed(&self) -> bool {
        matches!(*self.reached(), Reached::Handed { .. })
    }

    /// Marks its message as begun, wherever it's kept.
    fn begin(&self) -> anyhow::Result<()> {
        self.begin
            .as_ref()
            .map_or(Ok(()), |begin| begin(waiting::Begun::NobodyKeeps))?;
        self.place.as_ref().map_or(Ok(()), Place::begin)
    }

    /// Has its sender told `words` while it waits: where a bridge takes no
    /// messages one after another, nobody is.
    pub(super) fn tells(&self, words: &'static str) {
        self.tells.send_replace(Some(words));
    }

    /// Runs `answer`, and beside it what `tell` says of the words of
    /// [`Self::tells`].
    pub(super) async fn telling<A: Future, T: Future<Output = anyhow::Result<()>>>(
        &self,
        answer: A,
        tell: impl FnOnce(String) -> T,
    ) -> A::Output {
        let mut answer = std::pin::pin!(answer);
        let mut told = self.tells.subscribe();
        let words = tokio::select! {
            biased;
            answered = &mut answer => return answered,
            words = told.wait_for(Option::is_some) => match words {
                Ok(words) => words.unwrap_or_default().to_string(),
                // This turn holds what sends them, so they never end.
                Err(_) => return answer.await,
            },
        };
        let tell = async {
            if let Err(err) = tell(words).await {
                warn(&format!(
                    "telling a message's sender that it waits: {err:#}"
                ));
            }
        };
        tokio::join!(answer, tell).0
    }

    /// The one this task answers: outside any, one nobody reads.
    pub(super) fn current() -> Self {
        TURN.try_with(Clone::clone).unwrap_or_default()
    }

    pub(super) fn is_owners(&self) -> bool {
        self.owners
    }

    pub(super) fn received(&self) -> Received {
        self.received.clone()
    }

    /// Has its message wait for the turn under way: one whose question
    /// still waits mustn't be ended by it.
    pub(super) fn queues(&self) {
        self.queued
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    pub(super) fn is_queued(&self) -> bool {
        self.queued.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Where it's kept, until this turn is over: none for one that waits on.
    fn place(&self) -> Option<Place> {
        let waits = self.waits.load(std::sync::atomic::Ordering::Relaxed);
        self.place.clone().filter(|_| !waits)
    }

    /// Where the message its harness is handed is kept: none for a
    /// command, which isn't handed over itself.
    pub(super) fn hands(&self) -> Option<Place> {
        self.place.clone().filter(|_| !self.received.is_command())
    }

    /// What it brought waits until its conversation goes on, as long as
    /// `held` lasts. Where that's its `own` message, what's said now is only
    /// that.
    pub(super) fn waits(&self, held: Weak<()>, own: bool) {
        self.waits.store(own, std::sync::atomic::Ordering::Relaxed);
        *self.held.lock().unwrap_or_else(|e| e.into_inner()) = Some(held);
    }

    /// What it brought that still waits, for `message`: none, nothing does.
    fn held<M>(&self, message: &Arc<M>) -> Option<Held<M>> {
        let held = self.held.lock().unwrap_or_else(|e| e.into_inner()).take()?;
        Some(Held {
            message: message.clone(),
            place: self.hands(),
            waits: held,
        })
    }

    /// The harness said it never started the message: it's in the bridge
    /// alone again.
    pub(super) fn back(&self) {
        let mut reached = self.reached();
        if matches!(*reached, Reached::Handed { .. }) {
            *reached = Reached::Here;
        }
    }

    /// Runs `answer`, which answers its message.
    pub(super) async fn over<F: Future>(self, answer: F) -> F::Output {
        TURN.scope(self, answer).await
    }

    fn reached(&self) -> MutexGuard<'_, Reached> {
        self.reached.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Called right before the message is handed on: an error once a stop
    /// gave it up, or where it can't be marked as begun, since the next
    /// bridge would hand it on again.
    pub(super) fn handing(&self) -> anyhow::Result<()> {
        let mut reached = self.reached();
        anyhow::ensure!(*reached != Reached::GivenUp, "the connection is stopping");
        self.begin()?;
        *reached = Reached::Handed { kept: false };
        Ok(())
    }

    /// Called right before the owner's command is done: an error once a
    /// stop gave it up. One that can't be marked as begun is still done, as
    /// a full disk mustn't keep a turn from being stopped.
    pub(super) fn doing(&self) -> anyhow::Result<()> {
        let mut reached = self.reached();
        anyhow::ensure!(*reached != Reached::GivenUp, "the connection is stopping");
        if let Err(err) = self.begin() {
            warn(&format!("marking a command as begun: {err:#}"));
        }
        *reached = Reached::Handed { kept: false };
        Ok(())
    }

    /// The harness said it took the message, and keeps its answer where
    /// nobody waits for it.
    pub(super) fn kept(&self) {
        let mut reached = self.reached();
        if !matches!(*reached, Reached::Handed { .. }) {
            return;
        }
        *reached = Reached::Handed { kept: true };
        if let Some(begin) = &self.begin
            && let Err(err) = begin(waiting::Begun::HarnessKeeps)
        {
            warn(&format!("marking a held message as the harness's: {err:#}"));
        }
        if let Some(place) = &self.place
            && let Err(err) = place.harness_keeps()
        {
            warn(&format!("marking a message as the harness's: {err:#}"));
        }
    }

    /// Its answer is known, and `words` are what's said of it: none where
    /// another's answer is its own too.
    pub(super) fn said(&self, words: Option<&str>) {
        *self.reached() = Reached::Said;
        *self.words.lock().unwrap_or_else(|e| e.into_inner()) = words.map(str::to_string);
        if let (Some(place), Some(words)) = (self.place(), words)
            && let Err(err) = place.answered(words)
        {
            warn(&format!("keeping an answer until it's sent: {err:#}"));
        }
    }

    fn words(&self) -> Option<String> {
        self.words.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// What the agent is told of a message that waited past [`OLD_AFTER`]:
    /// when it came.
    pub(super) fn came_late(&self) -> Option<String> {
        let place = self
            .place
            .as_ref()
            .filter(|place| place.age() > OLD_AFTER)?;
        let at = link_format::time::rfc3339(place.taken_at());
        Some(format!(
            "(This message came at {at}, and waited until now. It may be out of date.)"
        ))
    }

    /// How far it got, given up where it's here.
    fn give_up(&self) -> Reached {
        let mut reached = self.reached();
        match *reached {
            Reached::Here => std::mem::replace(&mut *reached, Reached::GivenUp),
            further => further,
        }
    }
}

tokio::task_local! {
    /// The running bridge's [`Stopping`].
    static STOPPING: Stopping;
    /// The turn a task answers.
    static TURN: Turn;
}

/// Runs `reads`, what takes a chat service's messages, until the bridge is
/// asked to stop: from then on it takes none, and never returns.
pub async fn reading(reads: impl Future<Output = ()>) {
    let stopping = Stopping::current();
    tokio::select! {
        biased;
        _ = stopping.begun() => {}
        () = reads => return,
    }
    std::future::pending().await
}

/// Waits until the bridge is asked to stop: what tells a chat service then
/// that its messages were taken, and how it stops.
pub async fn stopped() -> Ending {
    Stopping::current().begun().await
}

/// Whether the program carrying a bridge's messages was asked to stop, and
/// how, so whoever wasn't answered is told ([`per_thread`]). Its default
/// never is.
#[derive(Clone, Default)]
pub(super) struct Stopping(Option<watch::Receiver<Option<Ending>>>);

impl Stopping {
    /// One not asked yet, and what asks it.
    pub(super) fn asked_by() -> (watch::Sender<Option<Ending>>, Self) {
        let (ask, asked) = watch::channel(None);
        (ask, Self(Some(asked)))
    }

    /// Runs `carrying`, whose queue is told of this one.
    pub(super) async fn over<F: Future>(self, carrying: F) -> F::Output {
        STOPPING.scope(self, carrying).await
    }

    /// The one the running bridge is under: outside one, none asks.
    pub(super) fn current() -> Self {
        STOPPING.try_with(Clone::clone).unwrap_or_default()
    }

    /// Waits until it's asked.
    pub(super) async fn begun(&self) -> Ending {
        if let Some(asked) = &self.0
            && let Ok(ending) = asked.clone().wait_for(Option::is_some).await
            && let Some(ending) = *ending
        {
            return ending;
        }
        std::future::pending().await
    }
}

/// Refuses bot `id` when another agent has it: each agent needs its own,
/// made as `make_another` says.
pub fn check_taken(id: &str, taken: &[Taken], make_another: &str) -> Result<(), Report> {
    use link_format::{Foreign, Name, cmd, phrase, prose, sentence};
    let Some(other) = taken.iter().find(|t| t.id == id) else {
        return Ok(());
    };
    let headline = match &other.machine {
        Some(machine) => sentence!(
            "That bot is agent {}'s already, running on {}.",
            Name::new("agent", link_format::clean(&other.agent)),
            Name::new("box", link_format::clean(machine))
        ),
        None => sentence!(
            "That bot is agent {}'s already.",
            Name::new("agent", link_format::clean(&other.agent))
        ),
    };
    Err(Report::error(headline)
        .why(prose!(
            "Each agent needs its own bot: {}.",
            Foreign::new(make_another)
        ))
        .exit(Exit::Usage)
        .next(
            cmd!("lnk agent connect <connection>"),
            phrase!("connect again with a bot of its own"),
        )
        .next(
            cmd!(
                "lnk agent -a {} disconnect <connection>",
                Name::new("agent", link_format::clean(&other.agent))
            ),
            phrase!("free it from the agent that has it"),
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_another_agent_has_is_refused() {
        let taken = [Taken {
            id: "123".into(),
            agent: "main".into(),
            machine: Some("gcp-1".into()),
        }];
        check_taken("456", &taken, "make another").unwrap();
        let err = check_taken("123", &taken, "make another").unwrap_err();
        assert_eq!(
            err.headline.to_string(),
            "That bot is agent main's already, running on gcp-1."
        );
        assert_eq!(err.exit, Exit::Usage);
    }

    #[test]
    fn server_sent_events_come_whole() {
        let mut lines = SseLines::default();
        assert!(lines.push(b"data: {\"a\"").is_empty());
        assert_eq!(
            lines.push(b": 1}\n\nevent: x\ndata:[DONE]\r\n"),
            vec!["{\"a\": 1}".to_string(), "[DONE]".to_string()]
        );
        // A long line in many pieces, byte by byte, then a partial one.
        let line = format!("data: {}\n", "x".repeat(5000));
        let mut got = Vec::new();
        for byte in line.bytes().chain("data: y\ndata: z".bytes()) {
            got.extend(lines.push(&[byte]));
        }
        assert_eq!(got, vec!["x".repeat(5000), "y".to_string()]);
        assert_eq!(lines.push(b"\n"), vec!["z".to_string()]);
    }
}
