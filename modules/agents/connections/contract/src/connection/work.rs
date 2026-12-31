//! The number each message is made under, and what the owner does to the
//! agent's conversations from a chat: `/stop`, and `/work`.
//!
//! A chat's connection takes a message's number, and writes a command's
//! stop, as it receives it ([`received`]), before it reads that chat's next
//! message. What's left of a command follows as the message is answered
//! ([`come`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use link_interactions::questions::Questions;
use link_interactions::stops::{Change, Lost, News, Number, Stops};
use link_interactions::{Ingress, InputKind, sources};

use super::{Bridge, Carried, Chains, warn};

mod command;
mod deleting;
mod jobs;
mod listing;
mod steps;
#[cfg(test)]
mod tests;
pub(super) mod waiting;

pub use deleting::{finish_deletions, ready};

use command::{Command, Does, Verb};

/// Whether `text`, the owner's, is a command that this module does.
pub fn is_command(text: &str) -> bool {
    command::is(text)
}

/// Whether `text` is one that gives the chat it's sent in a message, whose
/// turn is then the message's own (`/chat:queue`, `/work redirect`).
pub fn gives_a_message(text: &str) -> bool {
    matches!(
        command::read(text),
        Some(Ok(Command { verb: Verb::Say { .. }, targets, .. })) if targets.is_empty()
    )
}

/// What the owner is told of `lost`, `agent`'s stops.
pub fn lost_words(agent: &str) -> String {
    format!(
        "What was stopped or paused in {} was lost. Nothing older starts until you send \
         /work resume",
        link_format::clean(agent)
    )
}

/// Notes that the owner was told that `bridge`'s agent lost its stops.
pub fn told_lost(bridge: &Bridge, lost: Lost) -> anyhow::Result<()> {
    if let Some(place) = Place::of(bridge)? {
        place.stops()?.told(lost)?;
    }
    Ok(())
}

/// That `bridge`'s agent lost its stops and its owner wasn't told.
pub fn untold_loss(bridge: &Bridge) -> anyhow::Result<Option<Lost>> {
    let Some(place) = Place::of(bridge)? else {
        return Ok(None);
    };
    Ok(untold(&place.stops()?.agents()?))
}

fn untold(news: &News) -> Option<Lost> {
    news.lost.filter(|lost| !lost.told)
}

/// Lets go of what `bridge`'s agent kept of stops nobody needs any more.
pub fn sweep(bridge: &Bridge) -> anyhow::Result<()> {
    if let Some(place) = Place::of(bridge)? {
        place.stops()?.sweep()?;
    }
    Ok(())
}

/// Each conversation of `bridge`'s agent that was deleted, and the number
/// its deletion was asked for at.
pub fn deleted(bridge: &Bridge) -> anyhow::Result<Vec<(String, Number)>> {
    let Some(place) = Place::of(bridge)? else {
        return Ok(Vec::new());
    };
    let stops = place.stops()?.all()?.stops.into_iter();
    Ok(stops
        .filter_map(|stop| Some((stop.conversation, stop.deletion?.number)))
        .collect())
}

/// What holds in `thread` now: none, the agent keeps no stops.
pub fn news(bridge: &Bridge, thread: &str) -> anyhow::Result<Option<News>> {
    let place = Place::of(bridge)?;
    place
        .map(|place| place.news(conversation(thread)))
        .transpose()
}

/// What holds a message sent in `thread` as `number`, its owner's or
/// another's: with none, one sent now.
pub(super) fn holds(
    bridge: &Bridge,
    thread: &str,
    owners: bool,
    number: Option<Number>,
) -> anyhow::Result<Option<link_interactions::stops::Holds>> {
    Ok(news(bridge, thread)?.and_then(|news| {
        news.holds(link_interactions::stops::Work {
            number: number.unwrap_or(news.number),
            owners,
        })
    }))
}

/// The number a message to `bridge`'s agent has that is received now. One
/// that can't be read is said on the log, and the message goes on with
/// none.
pub fn number(bridge: &Bridge) -> Option<Number> {
    let taken = Place::of(bridge).and_then(|place| place.map(|it| it.number()).transpose());
    taken.unwrap_or_else(|err| {
        warn(&format!(
            "a message goes on with no number, so any stop holds it: {err:#}"
        ));
        None
    })
}

/// `thread` as its conversation is named everywhere.
fn conversation(thread: &str) -> &str {
    match thread {
        "" => crate::acp::DEFAULT_THREAD,
        thread => thread,
    }
}

/// Where one agent's stops and questions are kept.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Place {
    approvals: PathBuf,
    agent: String,
}

/// What holds in a chat and couldn't be saved.
#[derive(Clone, PartialEq)]
struct Unsaved {
    news: News,
    /// Where its owner said it.
    thread: String,
}

/// What couldn't be saved, held until it is or this program ends: a full
/// disk still stops the turn, and what's sent next is above that stop. A
/// number that isn't saved lets no tool call out, so each message tries
/// again before it's given one.
static UNSAVED: Mutex<BTreeMap<(Place, String), Unsaved>> = Mutex::new(BTreeMap::new());

/// Whose stops this program looked at.
static LOOKED: Mutex<BTreeSet<Place>> = Mutex::new(BTreeSet::new());

fn unsaved() -> MutexGuard<'static, BTreeMap<(Place, String), Unsaved>> {
    UNSAVED.lock().unwrap_or_else(|e| e.into_inner())
}

impl Place {
    /// None: an agent with no ID, or one whose bridge keeps nothing here.
    fn of(bridge: &Bridge) -> anyhow::Result<Option<Self>> {
        if bridge.identity.agent.is_empty() || bridge.chains == Chains::Nowhere {
            return Ok(None);
        }
        let approvals = match &bridge.approvals {
            Some(approvals) => approvals.clone(),
            None => link_files::layout::Hidden::Approvals.try_path()?,
        };
        Ok(Some(Self {
            approvals,
            agent: bridge.identity.agent.clone(),
        }))
    }

    /// The agent's stops. The first look here makes its number, if it never
    /// had stops: without one they'd count as lost.
    fn stops(&self) -> anyhow::Result<Stops> {
        let stops = Stops::of(&self.approvals, &self.agent)?;
        let looked = || LOOKED.lock().unwrap_or_else(|e| e.into_inner());
        if !looked().contains(self) {
            match stops.make() {
                Ok(_) => drop(looked().insert(self.clone())),
                // Reading takes no lock, which another may hold.
                Err(err) => warn(&format!("looking for the agent's stops: {err:#}")),
            }
        }
        Ok(stops)
    }

    fn questions(&self) -> anyhow::Result<Option<Questions>> {
        Questions::if_any(&self.approvals, &self.agent)
    }

    /// The agent's number now.
    fn number(&self) -> anyhow::Result<Number> {
        if let Err(err) = self.save_again() {
            warn(&format!(
                "a stop still isn't saved, so the agent's tools wait: {err:#}"
            ));
        }
        Ok(self.stops()?.agents()?.number.max(self.most_unsaved()))
    }

    /// The highest number that isn't saved, or the lowest there is.
    fn most_unsaved(&self) -> Number {
        let unsaved = unsaved();
        let held = unsaved.iter().filter(|((place, _), _)| place == self);
        let most = held.map(|(_, unsaved)| unsaved.news.number).max();
        most.unwrap_or_default()
    }

    /// Saves what couldn't be, wherever it was said.
    fn save_again(&self) -> anyhow::Result<()> {
        let held: Vec<_> = unsaved()
            .iter()
            .filter(|((place, _), _)| place == self)
            .map(|((_, conversation), held)| (conversation.clone(), held.clone()))
            .collect();
        for (conversation, held) in held {
            let by = said_in(&held.thread);
            self.stops()?.catch_up(&conversation, &held.news, by)?;
            let key = (self.clone(), conversation);
            let mut unsaved = unsaved();
            if unsaved.get(&key) == Some(&held) {
                unsaved.remove(&key);
            }
        }
        Ok(())
    }

    /// What holds in `conversation`, what couldn't be saved included.
    fn news(&self, conversation: &str) -> anyhow::Result<News> {
        let saved = self.stops()?.news(conversation)?;
        let key = (self.clone(), conversation.to_string());
        Ok(match unsaved().get(&key) {
            Some(unsaved) => saved.newest(unsaved.news.clone()),
            None => saved,
        })
    }

    /// Does `does` to `conversation`, as its owner said in `thread`.
    fn write(&self, conversation: &str, does: Does, thread: &str) -> Wrote {
        // What was done before it first, so that isn't lost under it.
        let saved = self
            .save_again()
            .and_then(|()| self.stops())
            .and_then(|stops| stops.change(conversation, does.change(), said_in(thread)));
        self.written(conversation, does, thread, saved)
    }

    /// What an earlier bridge wrote in `conversation`, a command's it
    /// received as `number`: what holds there now, and that it couldn't be
    /// saved, if it's not there.
    fn wrote(&self, conversation: &str, number: Option<Number>) -> Wrote {
        let (news, failed) = match self.news(conversation) {
            Ok(news) => {
                let saved = number.is_some_and(|number| news.changed >= number);
                let lost = "the connection started again before it could be".to_string();
                (news, (!saved).then_some(lost))
            }
            Err(err) => (News::default(), Some(format!("{err:#}"))),
        };
        Wrote {
            conversation: conversation.into(),
            news,
            failed,
        }
    }

    /// What `saved`, writing `does`, leaves in `conversation`: where it
    /// failed, what holds until this program ends.
    fn written(
        &self,
        conversation: &str,
        does: Does,
        thread: &str,
        saved: anyhow::Result<News>,
    ) -> Wrote {
        let key = (self.clone(), conversation.to_string());
        let (news, failed) = match saved {
            Ok(news) => {
                unsaved().remove(&key);
                (news, None)
            }
            Err(err) => {
                warn(&format!("saving what the owner did to a chat: {err:#}"));
                let news = self.news(conversation).unwrap_or_else(|err| {
                    warn(&format!("reading what holds in a chat: {err:#}"));
                    News {
                        number: clock(),
                        ..News::default()
                    }
                });
                let news = News {
                    number: news.number.max(self.most_unsaved()),
                    ..news
                };
                let news = as_if(news, does.change());
                if does.ends() {
                    let held = Unsaved {
                        news: news.clone(),
                        thread: thread.into(),
                    };
                    unsaved().insert(key, held);
                }
                (news, Some(format!("{err:#}")))
            }
        };
        Wrote {
            conversation: conversation.into(),
            news,
            failed,
        }
    }
}

/// Its owner, typing in `thread`.
fn said_in(thread: &str) -> Ingress {
    Ingress {
        actor: sources::owner(),
        route: thread.into(),
        surface: crate::connection_of(thread).unwrap_or(thread).into(),
        input_kind: InputKind::Typed,
    }
}

fn clock() -> Number {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    Number(since.unwrap_or_default().as_millis() as u64)
}

/// `news` as it is once `change` is done, which couldn't be saved. A
/// deletion that isn't saved only stops: nothing would finish it.
fn as_if(news: News, change: Change) -> News {
    let number = Number(news.number.0 + 1);
    let news = News {
        number,
        changed: number,
        ..news
    };
    match change {
        Change::Pause => News {
            paused: true,
            ..news
        },
        Change::Archive => News {
            archived: true,
            ..news
        },
        Change::Stop | Change::Delete => News {
            stopped: number,
            ..news
        },
        Change::Resume | Change::Unarchive => news,
    }
}

/// What was written of a command, to one conversation.
#[derive(Clone, Debug)]
struct Wrote {
    conversation: String,
    news: News,
    /// Why it couldn't be saved, when it couldn't.
    failed: Option<String>,
}

/// What a message's connection took as it received it.
#[derive(Clone, Default)]
pub(super) struct Received {
    /// The number it was made under: none couldn't be read.
    pub(super) number: Option<Number>,
    began: Option<Arc<Began>>,
    /// Whether it was taken at all.
    taken: bool,
    /// Whether its chat had another message answered or waiting.
    behind: bool,
}

/// A command, and its stop in its own chat, which is written already.
struct Began {
    command: Result<Command, String>,
    wrote: Option<Wrote>,
}

impl Received {
    /// Whether it's the owner's command.
    pub(super) fn is_command(&self) -> bool {
        self.began.is_some()
    }

    /// This, of a message whose chat had another answered or waiting as it
    /// came (`behind`).
    pub(super) fn behind(self, behind: bool) -> Self {
        Self { behind, ..self }
    }

    /// The number alone, of a message that isn't read yet.
    pub(super) fn now(bridge: &Bridge) -> Self {
        Self::numbered(number(bridge))
    }

    /// `number` alone, of a message that isn't read yet.
    pub(super) fn numbered(number: Option<Number>) -> Self {
        Self {
            number,
            ..Self::default()
        }
    }

    /// This, or what's taken now where nothing was yet.
    pub(super) fn or_now(self, bridge: &Bridge, thread: &str, owners: Option<&str>) -> Self {
        if self.taken {
            return self;
        }
        let now = at(bridge, thread, owners, Taken::Now);
        match now.began {
            None => Self {
                number: self.number.or(now.number),
                behind: self.behind,
                ..now
            },
            Some(_) => now.behind(self.behind),
        }
    }
}

/// Takes the number of `message` as `bridge` receives it, and writes what
/// it does to its own chat, when it's the owner's command.
pub(super) fn received(bridge: &Bridge, message: &dyn Carried) -> Received {
    at(bridge, &message.thread(), owners(message), Taken::Now)
}

/// [`received`], of a `message` that an earlier bridge received as `number`
/// and kept: a stop is never written again, as it would hold back what was
/// sent since.
pub(super) fn again(bridge: &Bridge, message: &dyn Carried, number: Option<Number>) -> Received {
    let taken = Taken::Before(number);
    at(bridge, &message.thread(), owners(message), taken)
}

/// The text of `message` when it's the owner's.
fn owners(message: &dyn Carried) -> Option<&str> {
    message.member().is_none().then(|| message.text()).flatten()
}

/// When a message was received.
#[derive(Clone, Copy)]
enum Taken {
    Now,
    /// By an earlier bridge, under this number.
    Before(Option<Number>),
}

impl Taken {
    fn number(self, bridge: &Bridge) -> Option<Number> {
        match self {
            Self::Now => number(bridge),
            Self::Before(number) => number,
        }
    }
}

/// [`received`], of a message on `thread`, taken `when`: `owners`, its text
/// when it's the owner's.
fn at(bridge: &Bridge, thread: &str, owners: Option<&str>, when: Taken) -> Received {
    let command = owners.and_then(command::read);
    let taken = true;
    let Some(command) = command else {
        return Received {
            number: when.number(bridge),
            taken,
            ..Received::default()
        };
    };
    let place = match Place::of(bridge) {
        Ok(Some(place)) => place,
        // Its harness reads it as any message.
        Ok(None) => {
            return Received {
                taken,
                ..Received::default()
            };
        }
        Err(err) => {
            warn(&format!("looking for the agent's stops: {err:#}"));
            return Received {
                number: None,
                began: Some(Arc::new(Began {
                    command: Err(format!("That wasn't done: {err:#}")),
                    wrote: None,
                })),
                taken,
                behind: false,
            };
        }
    };
    let own = conversation(thread);
    let does = command.as_ref().ok().and_then(|command| command.does());
    let wrote = does
        .filter(|_| command.as_ref().is_ok_and(|command| command.names(own)))
        .map(|does| match when {
            Taken::Now => place.write(own, does, thread),
            Taken::Before(number) => place.wrote(own, number),
        });
    let number = match (&wrote, when) {
        (Some(wrote), Taken::Now) => Some(wrote.news.number),
        _ => when.number(bridge),
    };
    Received {
        number,
        began: Some(Arc::new(Began { command, wrote })),
        taken,
        behind: false,
    }
}

/// What becomes of a command.
pub(super) enum Came {
    /// The owner is told this, and the harness is asked nothing.
    Said(String),
    /// The harness is asked this.
    Ask(Ask),
    /// What the owner is told, and the conversations whose kept messages go
    /// on now.
    GoesOn(String, Vec<String>),
}

/// What the harness is asked in a command's place.
pub(super) struct Ask {
    pub(super) thread: String,
    pub(super) text: String,
    pub(super) busy: Option<link_agent_state_protocol::Busy>,
    /// What the owner is told above the answer.
    pub(super) above: Option<String>,
}

/// Does what's left of the command `received` brought on `thread`: none, it
/// brought none.
pub(super) async fn come(bridge: &Bridge, thread: &str, received: &Received) -> Option<Came> {
    let jobs = jobs::Lnk::of(&bridge.agent);
    come_with(bridge, thread, received, &jobs).await
}

/// [`come`], the scheduler asked through `jobs`.
async fn come_with(
    bridge: &Bridge,
    thread: &str,
    received: &Received,
    jobs: &dyn jobs::Jobs,
) -> Option<Came> {
    let began = received.began.as_ref()?;
    let command = match &began.command {
        Ok(command) => command,
        Err(why) => return Some(Came::Said(why.clone())),
    };
    let came = async {
        // Taken with a place, so there is one.
        let place = Place::of(bridge)?
            .ok_or_else(|| anyhow::anyhow!("nothing here keeps this agent's stops"))?;
        let work = steps::Work {
            bridge,
            place,
            jobs,
            thread,
            behind: received.behind,
        };
        match &command.verb {
            Verb::List => work.list().await.map(Came::Said),
            Verb::Status => work.status(command).await.map(Came::Said),
            Verb::Artifacts => Ok(Came::Said(command::ARTIFACTS.into())),
            Verb::Task => work.delete_task(command).await.map(Came::Said),
            Verb::Do(does) => {
                let said = work.done(command, *does, began.wrote.clone()).await?;
                if does.ends() {
                    return Ok(Came::Said(said));
                }
                // What waited goes on, and its answers are this command's.
                let mut threads = work.targets(command).await?;
                threads.retain(|thread| waiting::any(&work.place, conversation(thread)));
                Ok(match threads.is_empty() {
                    true => Came::Said(said),
                    false => Came::GoesOn(said, threads),
                })
            }
            Verb::Say { text, busy } => {
                let thread = work.target(command).await?;
                let above = match command.does() {
                    Some(does) => work.redirected(&thread, does, began.wrote.clone()).await,
                    None => None,
                };
                Ok(Came::Ask(Ask {
                    thread,
                    text: text.clone(),
                    busy: Some(*busy),
                    above,
                }))
            }
        }
    }
    .await;
    Some(came.unwrap_or_else(|err: anyhow::Error| {
        warn(&format!("a command of the owner's: {err:#}"));
        Came::Said(format!("That wasn't done: {err:#}"))
    }))
}

/// What holds in a conversation, read as late as its message is handed over.
pub(super) struct Read {
    bridge: Bridge,
    thread: String,
}

impl Read {
    pub(super) fn of(bridge: &Bridge, thread: &str) -> Self {
        Self {
            bridge: link_secretive::Duplicate::duplicate(bridge),
            thread: thread.into(),
        }
    }

    /// None, and why on the log, when it can't be read: the harness goes by
    /// what it last heard.
    pub(super) fn news(&self) -> Option<News> {
        news(&self.bridge, &self.thread).unwrap_or_else(|err| {
            warn(&format!("reading what holds in a chat: {err:#}"));
            None
        })
    }
}
