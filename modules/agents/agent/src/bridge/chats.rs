//! The questions an agent keeps as files of its own, on its owner's chats:
//! each is asked there, and each chat it was asked in hears what came of
//! it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use link_agent_contract::moving::collections::PLACES;
use link_connection_contract::{AnswerTo, connection_of, questions as wording, rich};
use link_interactions::questions::{How, Open, Outcome, Owed, Place, Questions, Settled};
use link_interactions::watch::Woke;
use link_interactions::{RequestId, approval, capabilities, now, render, shows_whole};

use link_store_contract::storage::Collection;
use serde::Deserialize;

use super::WayIn;
use super::asking::{
    LONGEST_WAIT, LOOK, PERMISSION_WAIT, Send, Try, due, later, longest_wait, where_to_ask,
};
use super::outbox::{Gone, Sends};
use crate::settings::Settings;
use crate::transfer::stores::Stores;

/// How a subagent's conversation begins, before its job's ID.
const SUBAGENT: &str = "task-";
/// How often it looks for questions whose program died, while any waits.
const SWEEP: Duration = Duration::from_secs(60);
/// The same with none waiting, to clear old ones.
const IDLE_SWEEP: Duration = Duration::from_secs(60 * 60);
/// A sweep that failed isn't tried again before this.
const SWEEP_AGAIN: Duration = Duration::from_secs(1);
/// What came of a question is told with how long ago, once it's this old.
const LATE: u64 = 60;

impl WayIn {
    pub(super) fn owner_questions(&self, agent: &str, stop: &AtomicBool) {
        let questions = match Questions::machine(&self.interaction_agent) {
            Ok(questions) => questions,
            Err(err) => {
                link_format::daemon::warn!("opening the agent's questions: {err:#}");
                return;
            }
        };
        let send =
            |thread: &str, text: &str, sends: &Sends<'_>| self.deliver_on(thread, text, sends);
        let turns = || match &self.presences {
            Some(presences) => presences.active_routes(&format!("turn:{agent}")),
            None => Ok(Vec::new()),
        };
        let live = || match &self.presences {
            Some(presences) => presences.active_routes(&live_chat(agent)),
            None => Ok(Vec::new()),
        };
        let read = || {
            let chats = self.owner_threads();
            let unread = self.connections.keys().any(|one| !chats.contains_key(one));
            Owners { chats, unread }
        };
        let above = |thread: &str| started_from(agent, thread);
        // Watched first, so nothing asked since is missed.
        let mut watch = questions.watch();
        let mut chats = Chats::new(agent, &questions, &read, &send, &turns, &live, &above);
        while !stop.load(Ordering::Relaxed) {
            let next = chats.look(Instant::now());
            // Whoever stops it only sets `stop`.
            while !stop.load(Ordering::Relaxed) {
                let left = next.saturating_duration_since(Instant::now());
                if left.is_zero() || watch.wait(Some(left.min(LOOK))) != Woke::Time {
                    break;
                }
            }
        }
    }
}

/// Shows the owner of `asker`, whose tool sent another agent a message,
/// `question`, which that one asks: where they see `asker`'s own while its
/// turns run. Its code answers it in none of them, only its command does.
pub(crate) fn show_question(asker: &Settings, asked: &crate::chat::Asked) -> anyhow::Result<()> {
    WayIn::new(asker, &super::Plan::load(&asker.name)?).show_question(asked)
}

impl WayIn {
    pub(super) fn show_question(&self, asked: &crate::chat::Asked) -> anyhow::Result<()> {
        let agent = &self.endpoint.agent;
        let routes = |key: &str| match &self.presences {
            Some(presences) => presences.active_routes(key),
            None => Ok(Vec::new()),
        };
        let turns = routes(&format!("turn:{agent}"))?;
        let live = routes(&live_chat(agent))?;
        let text = format!(
            "Asked because {agent} sent {} a message:\n{}\nType that in another terminal, not here.",
            asked.agent, asked.text
        );
        let (mut shown, mut failed) = (false, None);
        for thread in seen_on(&self.owner_threads(), &turns, &live) {
            match self.deliver(&thread, &text) {
                Ok(()) => shown = true,
                Err(err) => {
                    link_format::daemon::warn!("showing a question on {thread}: {err:#}");
                    failed = Some(err);
                }
            }
        }
        match failed {
            Some(err) if !shown => Err(err),
            _ => Ok(()),
        }
    }
}

/// What says that someone reads agent `agent`'s `lnk agent chat` live, on
/// its thread.
pub(super) fn live_chat(agent: &str) -> String {
    format!("chat:{agent}")
}

/// The connection `thread` is on, or that it is: every `lnk agent chat`'s.
fn surface_of(thread: &str) -> &str {
    connection_of(thread).unwrap_or(thread)
}

/// The conversation agent `agent`'s subagent conversation `thread` was
/// started from, as its job says. None for any other.
fn started_from(agent: &str, thread: &str) -> anyhow::Result<Option<String>> {
    let Some(id) = thread.strip_prefix(SUBAGENT) else {
        return Ok(None);
    };
    let stores = Stores::of(&Settings::load(agent)?)?;
    let jobs = stores.of_collection(Collection::Schedule);
    for place in PLACES {
        let Some(job) = jobs.job_get(stores.agent(), place, id)? else {
            continue;
        };
        return Ok(match AnswerTo::deserialize(&job.spec["answer"])? {
            AnswerTo::Thread(above) => Some(above),
            _ => None,
        });
    }
    Ok(None)
}

/// The conversation a subagent's was started from.
type Above<'a> = dyn Fn(&str) -> anyhow::Result<Option<String>> + 'a;

/// The threads of the turns under way, or of the chats read live.
type Turns<'a> = dyn Fn() -> anyhow::Result<Vec<String>> + 'a;

/// The owner's direct chats, as they were just read.
pub(super) struct Owners {
    /// By connection. One whose chats couldn't be read, or that has none,
    /// is left out.
    pub chats: BTreeMap<String, Vec<String>>,
    /// Whether a connection that's carried is left out.
    pub unread: bool,
}

/// Reads the owner's chats.
type Reads<'a> = dyn Fn() -> Owners + 'a;

/// Where a question reached a chat, still to be noted.
struct Unnoted {
    question: RequestId,
    place: Place,
    next: Try,
}

pub(super) struct Chats<'a> {
    agent: &'a str,
    questions: &'a Questions,
    /// Each connection's chats, as last read.
    owners: BTreeMap<String, Vec<String>>,
    unread: bool,
    read: &'a Reads<'a>,
    /// When they may be read again.
    reread: Option<Try>,
    send: &'a Send<'a>,
    turns: &'a Turns<'a>,
    /// Those of `lnk agent chat` that someone reads now.
    live: &'a Turns<'a>,
    above: &'a Above<'a>,
    /// The questions that wait, by their codes. One is read once: it never
    /// changes, and only this bridge says where it was asked.
    known: BTreeMap<String, Known>,
    /// What couldn't be sent, by its question's code and the chat.
    asked: BTreeMap<(String, String), Try>,
    /// The questions of which a chat has only the first messages, by the
    /// same.
    partly: BTreeMap<(String, String), Partly>,
    /// The chats that couldn't be told, each waited for as a whole.
    told: BTreeMap<String, Try>,
    /// The chats that are done with a question, by its ID and theirs,
    /// still to be noted.
    unmarked: BTreeMap<(RequestId, String), Try>,
    /// The messages still to be noted, by question's code and chat.
    unnoted: BTreeMap<(String, String), Unnoted>,
    swept: Option<Instant>,
}

/// A question whose sending to a chat failed between two of its messages.
struct Partly {
    /// As it was sent, so the rest goes on from the same words.
    text: String,
    /// How many of its messages are there, from the first.
    parts: usize,
}

/// What this bridge keeps of a question that waits.
struct Known {
    /// A question that holds a call back goes before those that don't.
    permission: bool,
    expires_at: u64,
    /// Whether a program waits on it, and so ends it.
    held: bool,
    /// The chat it's asked in first.
    chat: Option<String>,
    /// The chats it's in.
    sent: BTreeSet<String>,
    /// It takes no answer any more, though its call may still run.
    over: bool,
}

impl Known {
    fn of(open: &Open, above: &Above<'_>) -> anyhow::Result<Self> {
        let question = open.asked.question();
        let sent = open.places()?.into_iter().filter(|place| place.sent);
        Ok(Self {
            permission: question.effect != approval::Effect::ReplyOnly,
            expires_at: question.expires_at,
            held: open.asked.held(),
            chat: open.asked.chat().map(|thread| chat_of(thread, above)),
            sent: sent.map(|place| place.route).collect(),
            over: open.ending()?.is_some(),
        })
    }
}

/// The chat the conversation `thread` belongs to: the one a subagent's was
/// started from, and any other's own. One nobody can say of is given as it
/// is, which is no chat, so every chat of the owner's is asked.
fn chat_of(thread: &str, above: &Above<'_>) -> String {
    let mut passed = vec![thread.to_string()];
    loop {
        let last = passed.last().map(String::as_str).unwrap_or(thread);
        match above(last) {
            Ok(Some(next)) if !passed.contains(&next) => passed.push(next),
            Ok(_) => return last.to_string(),
            Err(err) => {
                link_format::daemon::warn!("finding the chat {thread} was started from: {err:#}");
                return thread.to_string();
            }
        }
    }
}

/// Where the owner sees a question of `routes`, on their direct chats
/// `owners`: a terminal's chat that isn't `live` may have nobody at it, so
/// their other chats are asked too, and with no chat at all, their next
/// `lnk agent chat` tells them.
fn seen_on(
    owners: &BTreeMap<String, Vec<String>>,
    routes: &[String],
    live: &[String],
) -> Vec<String> {
    let mut threads = where_to_ask(owners, routes);
    let unseen = |thread: &String| {
        connection_of(thread) == Some(crate::chat::CONNECTION) && !live.contains(thread)
    };
    if threads.iter().all(unseen) {
        for chat in owners.values().flatten() {
            if !threads.contains(chat) {
                threads.push(chat.clone());
            }
        }
    }
    // A webhook's conversation is no chat of theirs, but for the
    // terminal that waits on it.
    let waited = |route: &&String| crate::chat::is_webhooks(route) && live.contains(route);
    threads.extend(routes.iter().filter(waited).cloned());
    if threads.is_empty() {
        threads.push(crate::chat::CONNECTION.into());
    }
    threads
}

impl<'a> Chats<'a> {
    pub(super) fn new(
        agent: &'a str,
        questions: &'a Questions,
        read: &'a Reads<'a>,
        send: &'a Send<'a>,
        turns: &'a Turns<'a>,
        live: &'a Turns<'a>,
        above: &'a Above<'a>,
    ) -> Self {
        let Owners { chats, unread } = read();
        Self {
            agent,
            questions,
            owners: chats,
            unread,
            read,
            reread: None,
            send,
            turns,
            live,
            above,
            known: BTreeMap::new(),
            asked: BTreeMap::new(),
            partly: BTreeMap::new(),
            told: BTreeMap::new(),
            unmarked: BTreeMap::new(),
            unnoted: BTreeMap::new(),
            swept: None,
        }
    }

    /// Asks, sweeps and tells what's due, and gives when to look again if
    /// nothing changes first.
    fn look(&mut self, at: Instant) -> Instant {
        self.ask(at);
        self.sweep(at);
        self.tell(at);
        let tries = (self.asked.values())
            .chain(self.told.values())
            .chain(self.unmarked.values())
            .chain(self.unnoted.values().map(|one| &one.next))
            .chain(&self.reread);
        // One that's past was tried just now, or waits for no time.
        let next = tries.map(|(_, next)| *next).filter(|next| *next > at).min();
        let sweep = self.next_sweep(at);
        next.map_or(sweep, |next| next.min(sweep))
    }

    /// Sends each waiting question to the threads it hasn't reached. A send
    /// takes a while, so what waits is read again after each.
    pub(super) fn ask(&mut self, at: Instant) {
        self.note(at);
        while self.ask_next(at) {}
    }

    /// Notes what it couldn't of where questions were sent.
    fn note(&mut self, at: Instant) {
        let questions = self.questions;
        self.unnoted.retain(|(code, _), one| {
            if !due(Some(&one.next), at) {
                return true;
            }
            let Err(err) = questions.noted(code, &one.question, &one.place) else {
                return false;
            };
            link_format::daemon::warn!("noting where the question {code} was sent: {err:#}");
            one.next = later(Some(&one.next), at, LONGEST_WAIT);
            true
        });
    }

    /// Reads the owner's chats again, unless it did just now. A chat read
    /// before stays where this read fails.
    fn read_again(&mut self, at: Instant) -> bool {
        if !due(self.reread.as_ref(), at) {
            return false;
        }
        let Owners { chats, unread } = (self.read)();
        self.owners.extend(chats);
        self.unread = unread;
        self.reread = Some(later(self.reread.as_ref(), at, LONGEST_WAIT));
        true
    }

    /// Sends the first question due, and answers whether there was one.
    fn ask_next(&mut self, at: Instant) -> bool {
        if let Err(err) = self.learn() {
            link_format::daemon::warn!("reading the owner's questions: {err:#}");
            return false;
        }
        let waits = |known: &Known| !known.over && now() < known.expires_at;
        if self.unread && self.known.values().any(waits) {
            self.read_again(at);
        }
        let threads = |what: &str, threads: &Turns<'_>| {
            threads().unwrap_or_else(|err| {
                link_format::daemon::warn!("looking for the {what}: {err:#}");
                Vec::new()
            })
        };
        let turns = threads("turns under way", self.turns);
        let live = threads("chats read live", self.live);
        let Some((code, thread)) = self.next_to_ask(&turns, &live, at) else {
            return false;
        };
        let key = (code, thread);
        match self.ask_on(&key.0, &key.1, at) {
            Ok(()) => {
                self.asked.remove(&key);
            }
            Err((err, longest)) => {
                link_format::daemon::warn!("sending the owner a question: {err:#}");
                let next = later(self.asked.get(&key), at, longest);
                self.asked.insert(key, next);
            }
        }
        true
    }

    /// Reads the questions it hasn't, and forgets those that are over.
    fn learn(&mut self) -> anyhow::Result<()> {
        let codes: BTreeSet<_> = self.questions.codes()?.into_iter().collect();
        self.known.retain(|code, _| codes.contains(code));
        self.asked.retain(|(code, _), _| codes.contains(code));
        self.partly.retain(|(code, _), _| codes.contains(code));
        for code in codes {
            if self.known.contains_key(&code) {
                continue;
            }
            // One that can't be read is a sweep's to end.
            match self.questions.find(&code) {
                Ok(Some(open)) => match Known::of(&open, self.above) {
                    Ok(known) => {
                        self.known.insert(code, known);
                    }
                    Err(err) => link_format::daemon::warn!("reading the question {code}: {err:#}"),
                },
                Ok(None) => {}
                Err(err) => link_format::daemon::warn!("reading the question {code}: {err:#}"),
            }
        }
        Ok(())
    }

    fn next_to_ask(
        &self,
        turns: &[String],
        live: &[String],
        at: Instant,
    ) -> Option<(String, String)> {
        let mut waiting: Vec<_> = self.known.iter().collect();
        waiting.sort_by_key(|(_, known)| !known.permission);
        for (code, known) in waiting {
            if known.over || now() >= known.expires_at {
                continue;
            }
            let own = known.chat.as_slice();
            let routes = if own.is_empty() { turns } else { own };
            for thread in seen_on(&self.owners, routes, live) {
                let key = (code.clone(), thread);
                if !known.sent.contains(&key.1) && due(self.asked.get(&key), at) {
                    return Some(key);
                }
            }
        }
        None
    }

    /// Sends the question `code` to `thread`. The chat is noted before, so
    /// one that was sent it hears what came of it whatever happens here: a
    /// send that fails may have arrived all the same. An error comes with
    /// the longest wait before the next try.
    fn ask_on(
        &mut self,
        code: &str,
        thread: &str,
        at: Instant,
    ) -> Result<(), (anyhow::Error, Duration)> {
        let soon = |err| (err, PERMISSION_WAIT);
        let Some(open) = self.questions.find(code).map_err(soon)? else {
            self.known.remove(code);
            return Ok(());
        };
        let question = open.asked.question();
        let wait = |err| {
            let left = Duration::from_secs(question.expires_at.saturating_sub(now()))
                .saturating_sub(at.saturating_duration_since(Instant::now()));
            (err, longest_wait(question, thread, left))
        };
        let surface = surface_of(thread);
        let key = (code.to_string(), thread.to_string());
        let Partly { text, parts } = match self.partly.remove(&key) {
            Some(partly) => partly,
            None => Partly {
                text: self.text(&open, thread, surface).map_err(wait)?,
                parts: 0,
            },
        };
        let places = open.places().map_err(soon)?;
        let (before, others): (Vec<_>, Vec<_>) =
            places.into_iter().partition(|place| place.route == thread);
        let noting = |place: Option<Place>| {
            let places = others.iter().cloned().chain(place).collect();
            open.sent_to(places)
        };
        let place = Place::on(thread, surface);
        if !noting(Some(place.clone())).map_err(soon)? {
            // It ended just now, so this try tells this chat nothing. One
            // before it may have.
            noting(before.into_iter().next()).map_err(soon)?;
            if let Some(known) = self.known.get_mut(code) {
                known.over = true;
            }
            return Ok(());
        }
        // Its code is in the last message, so nobody has it before all of
        // them are there.
        let there = AtomicUsize::new(parts);
        let note = |_: &str, gone: Gone| there.store(gone.parts, Ordering::Relaxed);
        let sent = (self.send)(thread, &text, &Sends::on_from(thread, parts, &note));
        let messages = match sent {
            Ok(messages) => messages,
            Err(err) => {
                let parts = there.load(Ordering::Relaxed);
                if parts > 0 {
                    self.partly.insert(key, Partly { text, parts });
                }
                return Err(wait(err));
            }
        };
        if let Some(known) = self.known.get_mut(code) {
            known.sent.insert(thread.into());
        }
        // It's there, so it isn't sent again whether this is noted or not.
        let sent = Place {
            sent: true,
            messages,
            ..place
        };
        if let Err(err) = self.questions.noted(code, &question.id, &sent) {
            link_format::daemon::warn!("noting where the question {code} was sent: {err:#}");
            let unnoted = Unnoted {
                question: question.id.clone(),
                place: sent,
                next: later(None, at, LONGEST_WAIT),
            };
            self.unnoted.insert((code.into(), thread.into()), unnoted);
        }
        Ok(())
    }

    /// A question as `thread` is sent it. One too long to show there whole
    /// is told of, to be refused there or answered where it's whole.
    fn text(&self, open: &Open, thread: &str, surface: &str) -> anyhow::Result<String> {
        let mut caps = capabilities::chat(surface);
        let whole = shows_whole(open.asked.question(), &caps);
        if !whole {
            caps.max_review_bytes = usize::MAX;
        }
        let envelope = open.shown_on(thread, surface, &caps)?;
        // Sent to no chat's own thread, its code answers it in none.
        let read = thread != crate::chat::CONNECTION;
        Ok(match whole {
            true if !read => format!(
                "{}\n{}",
                wording::shown(&envelope),
                wording::answered_with(self.agent)
            ),
            true => wording::markdown(&envelope),
            false => wording::too_long(&envelope, self.agent, now(), read),
        })
    }

    /// Tells each chat what came of a question it was asked, and asks
    /// what's new after each. One chat that can't be reached holds up no
    /// other.
    pub(super) fn tell(&mut self, at: Instant) {
        self.note(at);
        let questions = self.questions;
        let owed = match questions.owed() {
            Ok(owed) => owed,
            Err(err) => {
                link_format::daemon::warn!("reading what became of questions: {err:#}");
                return;
            }
        };
        let mut chats = BTreeSet::new();
        for mut owed in owed {
            for place in owed.places.clone() {
                chats.insert(place.route.clone());
                if self.tell_one(&mut owed, &place, at) {
                    self.ask(at);
                }
            }
        }
        self.told.retain(|chat, _| chats.contains(chat));
    }

    /// Tells the chat at `place` what it's `owed`, if that's due, and
    /// answers whether a send was tried.
    fn tell_one(&mut self, owed: &mut Owed<'_>, place: &Place, at: Instant) -> bool {
        let key = (owed.settled.ending.question.clone(), place.route.clone());
        if let Some(failed) = self.unmarked.get(&key) {
            if due(Some(failed), at) {
                self.mark(owed, place, key, at);
            }
            return false;
        }
        if !due(self.told.get(&place.route), at) {
            return false;
        }
        match self.owners_chat(&place.route, at) {
            None => false,
            // One that's the owner's no more hears nothing.
            Some(false) => {
                self.mark(owed, place, key, at);
                false
            }
            Some(true) => {
                if let Err(err) =
                    (self.send)(&place.route, &became(&owed.settled, now()), &Sends::once())
                {
                    link_format::daemon::warn!("telling what became of a question: {err:#}");
                    let next = later(self.told.get(&place.route), at, LONGEST_WAIT);
                    self.told.insert(place.route.clone(), next);
                } else {
                    self.told.remove(&place.route);
                    self.mark(owed, place, key, at);
                }
                true
            }
        }
    }

    /// Notes that the chat at `place` is done with `owed`. Where that
    /// fails it's remembered, so the chat isn't told again.
    fn mark(&mut self, owed: &mut Owed<'_>, place: &Place, key: (RequestId, String), at: Instant) {
        match owed.told(place) {
            Ok(()) => {
                self.unmarked.remove(&key);
            }
            Err(err) => {
                link_format::daemon::warn!("noting that a chat was told: {err:#}");
                let next = later(self.unmarked.get(&key), at, LONGEST_WAIT);
                self.unmarked.insert(key, next);
            }
        }
    }

    /// Whether `route` is a chat of the owner's: none, its connection's
    /// chats couldn't be read, so nothing says.
    fn owners_chat(&mut self, route: &str, at: Instant) -> Option<bool> {
        let connection = surface_of(route);
        let listed =
            |owners: &BTreeMap<_, Vec<String>>| owners.values().flatten().any(|one| one == route);
        let here = connection == crate::chat::CONNECTION || crate::chat::is_webhooks(route);
        if here || listed(&self.owners) {
            return Some(true);
        }
        if !self.read_again(at) {
            return None;
        }
        if listed(&self.owners) {
            return Some(true);
        }
        self.owners.contains_key(connection).then_some(false)
    }

    fn sweep(&mut self, at: Instant) {
        if at < self.next_sweep(at) {
            return;
        }
        self.swept = Some(at);
        if let Err(err) = self.questions.sweep() {
            link_format::daemon::warn!("ending the questions nobody waits on: {err:#}");
        }
    }

    /// When questions are next looked over for those nobody will end: as
    /// it starts, now and then, and as the time of one nobody holds is up.
    fn next_sweep(&self, at: Instant) -> Instant {
        let Some(swept) = self.swept else {
            return at;
        };
        let often = match self.known.is_empty() {
            true => IDLE_SWEEP,
            false => SWEEP,
        };
        let ends = self.known.values().filter(|known| !known.held);
        let ends = ends
            .map(|known| at + Duration::from_secs(known.expires_at.saturating_sub(now())))
            .min();
        let next = swept + often;
        ends.map_or(next, |ends| ends.max(swept + SWEEP_AGAIN).min(next))
    }
}

/// What a chat is told of the question `settled` that it was asked, by its
/// code and title, since it may hear long after.
pub fn became(settled: &Settled, now: u64) -> String {
    let late = now.saturating_sub(settled.ending.at);
    let when = match late > LATE {
        true => format!(", which ended {} ago", render::time_left(late)),
        false => String::new(),
    };
    let title = rich::verbatim("notice", &link_format::clean(&settled.title));
    format!(
        "{}\nThat was the question {}{when}:\n{title}",
        came_of(settled),
        settled.code
    )
}

fn came_of(settled: &Settled) -> String {
    let ending = &settled.ending;
    let on = match &ending.how {
        How::Answered { by, .. } => format!(" Answered on {}.", by.surface),
        _ => String::new(),
    };
    match &settled.outcome {
        Outcome::NoCall => match ending.how {
            How::Answered { .. } => {
                let sent = wording::answer_sent(&settled.requester, ending.words());
                format!("{sent}{on}")
            }
            _ => format!("Closed, since {}.", ending.how.why()),
        },
        Outcome::Ran => format!("Allowed and done.{on}"),
        Outcome::Failed { why } => format!("Allowed, and it failed: {}.{on}", plain(why)),
        Outcome::NeverMade { .. } if ending.confirmed() == Some(false) => {
            format!("Refused, so nothing was done.{on}")
        }
        Outcome::NeverMade { why } => match ending.how {
            How::Answered { .. } => format!("Never done: {}.{on}", plain(why)),
            _ => format!("Never done, since {}.", ending.how.why()),
        },
        Outcome::NotKnown => {
            format!("It may have been done, and Link can't tell. Check before you ask again.{on}")
        }
    }
}

/// A sentence of Link's as part of another.
fn plain(why: &str) -> String {
    link_format::clean(why).trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests;
