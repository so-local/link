//! What the owner stopped, paused, archived or deleted of one agent's
//! conversations, and whether a piece of work may go on.
//!
//! An agent has one number, which only rises, and each command raises it.
//! Work carries the number it was made under. What's below a
//! conversation's stop never starts again, and what comes after it does.
//!
//! Where the stops are kept is a [`Home`], chosen by whoever opens them.

use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, ensure};
use link_files::saved::{parse_json, print_json};
use link_files::schema::Specification;
use serde::{Deserialize, Serialize};

use crate::Ingress;
use crate::constants::*;

mod folder;
#[cfg(any(test, feature = "test-support"))]
pub mod promises;

pub use folder::Folder;

/// The number work is made under. Work with none has the lowest.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct Number(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Top {
    number: Number,
    loss: Option<Loss>,
}

/// The last time the stops were lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Loss {
    at: Number,
    state: LossState,
    /// Whether the owner was told of it.
    told: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum LossState {
    /// Work below its number waits for the owner, and so does any new
    /// work that isn't the owner's.
    Lost,
    /// The same, only until all the agent brought from another machine is
    /// here.
    Arriving,
    /// The owner let all of it go on.
    Over,
}

impl Top {
    fn new(number: Number) -> Self {
        Self { number, loss: None }
    }

    /// As it is where something was lost at this number.
    fn at_a_loss(number: Number, state: LossState) -> Self {
        let told = false;
        let loss = Some(Loss {
            at: number,
            state,
            told,
        });
        Self { number, loss }
    }

    fn lost(&self) -> Option<Lost> {
        let loss = self.loss.filter(|loss| loss.state != LossState::Over);
        loss.map(|loss| Lost {
            below: loss.at,
            told: loss.told,
        })
    }

    /// When the stops were last lost. What was heard of any conversation
    /// until then may not hold any more.
    fn lost_at(&self) -> Number {
        self.loss.map(|loss| loss.at).unwrap_or_default()
    }
}

/// What the owner did to one conversation. Its file stays, so work made
/// ahead of a stop never starts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stop {
    pub conversation: String,
    /// The number of its last change.
    pub changed: Number,
    /// Work below this is over.
    pub stopped: Number,
    pub paused: bool,
    pub archived: bool,
    pub deletion: Option<Deletion>,
    /// Who changed it last, and from where.
    pub by: Ingress,
    pub at: u64,
}

/// The last deletion of a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deletion {
    /// The number it was asked for at.
    pub number: Number,
    /// Until then its log may still be there, so its new messages wait.
    pub done: bool,
}

impl Stop {
    fn file(&self) -> File {
        File::Of(key(&self.conversation))
    }
}

link_files::specification!(Top, include_str!("stops/number.schema.toml"));
link_files::specification!(Stop, include_str!("stops/stop.schema.toml"));

/// Each file of an agent's stops, which an upgrade converts.
pub const SAVED: [fn() -> link_files::upgrade::Saved; 2] = {
    use link_files::upgrade::Saved;
    [Saved::of::<Top>, Saved::of::<Stop>]
};

/// Where one agent's stops are kept. Every program that looks at them or
/// changes them opens the same one, and each may be anywhere.
///
/// - A read gives the latest write, whoever made it. Whoever sees a write
///   sees every write made before it, to another file too.
/// - An error of the kind `InvalidData` means that what's there can never
///   be read, so it counts as lost. Any other means that nobody knows,
///   and nothing is changed for it.
pub trait Home: Send + Sync {
    fn read(&self, file: &File) -> std::io::Result<Option<Vec<u8>>>;
    /// Every conversation's file.
    fn conversations(&self) -> std::io::Result<Vec<File>>;
    /// Whether no file of an agent's was ever here, one that was set
    /// aside included.
    fn is_new(&self) -> std::io::Result<bool>;
    /// The lock of whoever changes a file here, waited for until `until`.
    /// One has it at a time. It ends with its holder, however that ends.
    fn writes(&self, until: Instant) -> std::io::Result<Box<dyn Writes + '_>>;
    /// The lock of a call that goes out, waited for until `until`. Others
    /// going out share it. It lasts as long as this is held, and no less:
    /// where it may run out, it isn't given.
    fn goes_out(&self, until: Instant) -> std::io::Result<Held>;
    /// Whether no call is halfway out, waited for until `until`. Calls
    /// that overlap all that time read as one that is.
    fn none_going_out(&self, until: Instant) -> std::io::Result<bool>;
}

/// The changes whoever has the lock of [`Home::writes`] may make. Where
/// that lock can run out before it's let go, each is refused once it has.
/// A power cut takes none of a change once it returns.
pub trait Writes {
    /// Puts `bytes` in place of what's there, whole.
    fn write(&self, file: &File, bytes: &[u8]) -> std::io::Result<()>;
    fn remove(&self, file: &File) -> std::io::Result<()>;
    /// Takes a file that can't be read out of the way, and keeps it for a
    /// person to look at.
    fn set_aside(&self, file: &File) -> std::io::Result<()>;
}

/// A lock, held until this is dropped.
pub struct Held(#[expect(dead_code, reason = "it's kept only to be dropped")] Box<dyn Send>);

impl Held {
    pub fn new(lock: impl Send + 'static) -> Self {
        Self(Box::new(lock))
    }
}

/// A file of an agent's stops.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum File {
    Number,
    /// A conversation's, by its [`key`].
    Of(String),
}

/// A conversation's name as a file's: a chat may be named anything.
fn key(conversation: &str) -> String {
    crate::key(conversation.as_bytes())
}

/// What the owner does to a conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// What it was doing is over for good. What it's asked next isn't.
    Stop,
    /// Nothing starts there until it's resumed.
    Pause,
    /// Lifts a pause, and lets all go on that lost stops held.
    Resume,
    Archive,
    Unarchive,
    /// Stops it, and keeps its next messages waiting until its log is
    /// erased ([`Stops::deleted`]).
    Delete,
}

/// A piece of work that would start, go on or make a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Work {
    pub number: Number,
    /// Whether it answers a message of the owner's own, and not a
    /// schedule, a webhook, another agent or anyone else.
    pub owners: bool,
}

/// Why a piece of work may not go on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Holds {
    /// It was made ahead of a stop, and is over.
    Stopped,
    Paused,
    Archived,
    /// Its conversation is being deleted. It goes on once that's done.
    Deleting,
    /// The stops were lost, so nobody knows whether it was stopped. It
    /// goes on once the owner resumes.
    Lost,
    /// No command gave its number, so something else wrote it. It's
    /// refused until the agent's number passes it.
    NotGiven,
}

impl Holds {
    /// Whether it never goes on.
    pub fn for_good(&self) -> bool {
        matches!(self, Self::Stopped)
    }
}

/// That the agent's stops are lost. Whoever sees one its owner wasn't
/// told of has them told, and then says so ([`Stops::told`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lost {
    /// Work below this waits for the owner, and so does any that isn't
    /// theirs.
    pub below: Number,
    pub told: bool,
}

/// What holds in one conversation, as its harness hears of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct News {
    /// The agent's number, and with it whether the stops are lost.
    pub number: Number,
    pub lost: Option<Lost>,
    /// The number of the conversation's last change, and with it the rest.
    pub changed: Number,
    pub stopped: Number,
    pub paused: bool,
    pub archived: bool,
    /// The deletion under way, by its number. A harness erases the log
    /// for this one alone.
    pub deleting: Option<Number>,
}

impl News {
    /// What holds in all of an agent. It says nothing of a conversation,
    /// so it changes nothing that was heard of one.
    fn agents(top: Top) -> Self {
        Self {
            number: top.number,
            lost: top.lost(),
            ..Self::default()
        }
    }

    /// What holds in one conversation, whose stop is `stop`.
    fn of(top: Top, stop: Option<&Stop>) -> Self {
        let agents = Self {
            changed: top.lost_at(),
            ..Self::agents(top)
        };
        match stop {
            None => agents,
            Some(stop) => Self {
                changed: stop.changed.max(agents.changed),
                stopped: stop.stopped,
                paused: stop.paused,
                archived: stop.archived,
                deleting: stop.deletion.filter(|one| !one.done).map(|one| one.number),
                ..agents
            },
        }
    }

    /// The newer of two, however late the other was heard. The agent's
    /// part and the conversation's are each their own: a reader beside a
    /// command may have one of them as it was earlier.
    pub fn newest(self, other: Self) -> Self {
        let (agents, others) = match other.number > self.number {
            true => (other.clone(), self),
            false => (self, other),
        };
        let its = match others.changed > agents.changed {
            true => others,
            false => agents.clone(),
        };
        Self {
            number: agents.number,
            lost: agents.lost,
            ..its
        }
    }

    /// Why `work` may not go on here, if it may not.
    pub fn holds(&self, work: Work) -> Option<Holds> {
        let lost = |lost: Lost| work.number < lost.below || !work.owners;
        if work.number < self.stopped {
            Some(Holds::Stopped)
        } else if self.deleting.is_some() {
            Some(Holds::Deleting)
        } else if self.lost.is_some_and(lost) {
            Some(Holds::Lost)
        } else if self.archived {
            Some(Holds::Archived)
        } else if self.paused {
            Some(Holds::Paused)
        } else {
            None
        }
    }
}

/// Whether a call goes out.
pub enum Going {
    Out(Out),
    /// It doesn't, and its harness is told why.
    Held(Holds, News),
}

/// A call that may go out. No command says that it stopped the call's
/// conversation while this is held, so it's held until the call is handed
/// over. Only [`Stops`] gives one, and a yes makes no call without it
/// ([`crate::questions::Waiting::start`]).
pub struct Out {
    agent: String,
    conversation: Option<String>,
    _held: Held,
}

impl Out {
    /// The agent whose stops were looked at.
    pub fn agent(&self) -> &str {
        &self.agent
    }

    /// The conversation it was looked at for, if its harness named one.
    pub fn conversation(&self) -> Option<&str> {
        self.conversation.as_deref()
    }
}

/// One agent's stops.
pub struct Stops {
    agent: String,
    home: Box<dyn Home>,
    /// The time in milliseconds.
    clock: fn() -> u64,
}

impl Stops {
    /// Those of `agent`, by its ID, kept in `home`.
    pub fn in_home(agent: &str, home: impl Home + 'static) -> Self {
        Self {
            agent: agent.into(),
            home: Box::new(home),
            clock,
        }
    }

    /// Those of `agent`, by its ID, in the approvals folder `approvals`.
    pub fn of(approvals: &Path, agent: &str) -> anyhow::Result<Self> {
        Ok(Self::in_home(agent, Folder::of(approvals, agent)?))
    }

    /// Makes a new agent's number, unless it has one. For its making, and
    /// for the first look at an agent that never had stops: any other
    /// that has no number lost it. Gives what holds.
    pub fn make(&self) -> anyhow::Result<News> {
        let writes = self.writes()?;
        if self.is_new()? {
            self.write_top(&*writes, Top::new(self.above(Number::default())))?;
        }
        let (top, _) = self.read_or_mend(&*writes, None)?;
        Ok(News::agents(top))
    }

    fn is_new(&self) -> anyhow::Result<bool> {
        self.home.is_new().context("looking for the agent's stops")
    }

    /// What holds in all of the agent, and the number new work is made
    /// under, taken as it's received.
    pub fn agents(&self) -> anyhow::Result<News> {
        Ok(News::agents(self.read(None)?.0))
    }

    /// Notes that the owner was told of `lost`, so a resume lifts it from
    /// here on.
    pub fn told(&self, lost: Lost) -> anyhow::Result<News> {
        let writes = self.writes()?;
        let (mut top, _) = self.read_or_mend(&*writes, None)?;
        // Another since is another to tell of.
        if top.lost() == Some(lost)
            && !lost.told
            && let Some(loss) = &mut top.loss
        {
            loss.told = true;
            top.number = self.above(top.number);
            self.write_top(&*writes, top)?;
        }
        Ok(News::agents(top))
    }

    /// What holds in `conversation`.
    pub fn news(&self, conversation: &str) -> anyhow::Result<News> {
        let (top, stop) = self.read(Some(conversation))?;
        Ok(News::of(top, stop.as_ref()))
    }

    /// The stop of `conversation`, if it ever had one.
    pub fn stop_of(&self, conversation: &str) -> anyhow::Result<Option<Stop>> {
        Ok(self.read(Some(conversation))?.1)
    }

    /// Why `work` may not go on in `conversation`, if it may not, and
    /// what holds there.
    pub fn look(&self, conversation: &str, work: Work) -> anyhow::Result<(Option<Holds>, News)> {
        let (top, stop) = self.read(Some(conversation))?;
        let news = News::of(top, stop.as_ref());
        let holds = match work.number > top.number {
            true => Some(Holds::NotGiven),
            false => news.holds(work),
        };
        Ok((holds, news))
    }

    /// Whether a call made for `work` in `conversation` goes out.
    pub fn go_out(&self, conversation: &str, work: Work) -> anyhow::Result<Going> {
        // The lock first, so a stop written after this look waits for it.
        let held = self.goes_out()?;
        Ok(match self.look(conversation, work)? {
            (None, _) => Going::Out(Out {
                agent: self.agent.clone(),
                conversation: Some(conversation.into()),
                _held: held,
            }),
            (Some(holds), news) => Going::Held(holds, news),
        })
    }

    /// The lock for a call whose harness never says which conversation
    /// it's made in. **It checks nothing**: no stop, pause, archive,
    /// deletion or loss holds the call here. Those reach it by way of its
    /// harness alone, and still wait for it to be handed over.
    pub fn go_out_unnamed(&self) -> anyhow::Result<Out> {
        Ok(Out {
            agent: self.agent.clone(),
            conversation: None,
            _held: self.goes_out()?,
        })
    }

    fn goes_out(&self) -> anyhow::Result<Held> {
        let until = Instant::now() + LOCK_WAIT;
        self.home
            .goes_out(until)
            .context("holding the agent's stops")
    }

    /// Does `change` to `conversation`, so that it lasts, and gives what
    /// holds there now. Its harness is told next, once
    /// [`none_going_out`](Self::none_going_out), and ends each turn below
    /// the number.
    pub fn change(&self, conversation: &str, change: Change, by: Ingress) -> anyhow::Result<News> {
        fits(conversation)?;
        // Held through both writes, so the numbers' order is the
        // changes' order.
        let writes = self.writes()?;
        let (mut top, stop) = self.read_or_mend(&*writes, Some(conversation))?;
        let number = self.above(top.number);
        top.number = number;
        // A pause of theirs may be among what was lost, and only they
        // know. So a resume lifts none that they weren't told of.
        if change == Change::Resume
            && let Some(loss) = &mut top.loss
            && loss.told
        {
            loss.state = LossState::Over;
        }
        let mut stop = changed(stop, conversation, number, by);
        match change {
            Change::Stop => stop.stopped = number,
            Change::Pause => stop.paused = true,
            Change::Resume => stop.paused = false,
            Change::Archive => stop.archived = true,
            Change::Unarchive => stop.archived = false,
            Change::Delete => {
                stop.stopped = number;
                (stop.paused, stop.archived) = (false, false);
                stop.deletion = Some(Deletion {
                    number,
                    done: false,
                });
            }
        }
        if change != Change::Delete && stop.deletion.is_some_and(|one| one.done) {
            // It's a conversation again.
            stop.deletion = None;
        }
        self.write_top(&*writes, top)?;
        self.write_stop(&*writes, &stop)?;
        Ok(News::of(top, Some(&stop)))
    }

    /// Saves what holds in `conversation` by `news`, which whoever `by` says
    /// did when it couldn't be ([`change`](Self::change)). What it stopped
    /// stays over, and what was made since goes on. What was done there
    /// later counts for the rest. Gives what holds there now.
    pub fn catch_up(&self, conversation: &str, news: &News, by: Ingress) -> anyhow::Result<News> {
        fits(conversation)?;
        let writes = self.writes()?;
        let (mut top, stop) = self.read_or_mend(&*writes, Some(conversation))?;
        let later = stop
            .as_ref()
            .is_some_and(|stop| stop.changed > news.changed);
        // Above every number given out meanwhile, which counts from here.
        top.number = self.above(top.number.max(news.number));
        let mut stop = changed(stop, conversation, top.number, by);
        stop.stopped = stop.stopped.max(news.stopped);
        if !later {
            (stop.paused, stop.archived) = (news.paused, news.archived);
        }
        self.write_top(&*writes, top)?;
        self.write_stop(&*writes, &stop)?;
        Ok(News::of(top, Some(&stop)))
    }

    /// The log of `conversation` was erased for the deletion `number`
    /// ([`News::deleting`]), so what waited for that goes on. Where
    /// another was asked for since, that one is still to come. Gives what holds there now, for its
    /// harness to be told.
    pub fn deleted(&self, conversation: &str, number: Number) -> anyhow::Result<News> {
        let writes = self.writes()?;
        let (mut top, mut stop) = self.read_or_mend(&*writes, Some(conversation))?;
        if let Some(stop) = &mut stop
            && let Some(deletion) = &mut stop.deletion
            && deletion.number == number
            && !deletion.done
        {
            top.number = self.above(top.number);
            deletion.done = true;
            stop.changed = top.number;
            self.write_top(&*writes, top)?;
            self.write_stop(&*writes, stop)?;
        }
        Ok(News::of(top, stop.as_ref()))
    }

    /// Whether every call that began to go out before now is handed over,
    /// waited for [`GOING_WAIT`] at most: a tool that stopped reading may
    /// hold one for ever.
    pub fn none_going_out(&self) -> anyhow::Result<bool> {
        self.home
            .none_going_out(Instant::now() + GOING_WAIT)
            .context("waiting for the agent's calls")
    }

    /// Every conversation that was ever stopped, paused, archived or
    /// deleted. Those whose deletion nobody finished are among them. It
    /// reads a small file for each, so it's for a program that starts and
    /// for a list a person asks for.
    pub fn all(&self) -> anyhow::Result<All> {
        let mut all = self.readable()?;
        if all.is_lost() {
            self.mend()?;
            all = self.readable()?;
        }
        let top = all.top.context(Damaged("the agent's number".into()))?;
        all.stops
            .sort_by(|a, b| a.conversation.cmp(&b.conversation));
        Ok(All {
            stops: all.stops,
            newer: all.newer,
            news: News::agents(top),
        })
    }

    /// All of them, for the agent to take to another machine. One a newer
    /// release wrote stays behind, so there it counts as lost.
    pub fn carried(&self) -> anyhow::Result<Carried> {
        let writes = self.writes()?;
        self.mend_held(&*writes)?;
        let all = self.readable()?;
        let top = all.top.context(Damaged("the agent's number".into()))?;
        Ok(Carried {
            number: top.number,
            lost: top.lost().is_some() || !all.newer.is_empty(),
            stops: all.stops,
        })
    }

    /// Takes in what the agent brought from another machine. Where it was
    /// here before, the newer change of each conversation counts, and the
    /// later of its stops. What can't be told counts as lost. Gives what
    /// holds here now.
    pub fn take(&self, carried: Carried) -> anyhow::Result<News> {
        for stop in &carried.stops {
            fits(&stop.conversation)?;
        }
        let writes = self.writes()?;
        let Readable {
            top,
            mut stops,
            damaged,
            newer,
        } = self.readable()?;
        let new = self.is_new()?;
        // One here is over if the agent was resumed since, where it went.
        let loss = |top: Top| match top.loss.map(|loss| loss.state) {
            Some(LossState::Lost) => top.number > carried.number,
            Some(LossState::Arriving | LossState::Over) | None => false,
        };
        let unsure = !damaged.is_empty() || !newer.is_empty();
        let lost = carried.lost || unsure || !new && top.is_none_or(loss);
        for came in carried.stops {
            match stops
                .iter_mut()
                .find(|stop| stop.conversation == came.conversation)
            {
                Some(mine) => {
                    let stopped = mine.stopped.max(came.stopped);
                    if came.changed >= mine.changed {
                        *mine = came;
                    }
                    mine.stopped = stopped;
                }
                None => stops.push(came),
            }
        }
        let last = highest(&stops)
            .max(carried.number)
            .max(top.map_or(Number::default(), |top| top.number));
        // Until all of it is here, it counts as lost.
        let arriving = next(last);
        let (until, then) = match lost {
            true => (LossState::Lost, LossState::Lost),
            false => (LossState::Arriving, LossState::Over),
        };
        self.write_loss(&*writes, &damaged, Top::at_a_loss(arriving, until))?;
        for stop in &stops {
            // One a newer release wrote here stays, and holds its own.
            if !newer.contains(&stop.file()) {
                self.write_stop(&*writes, stop)?;
            }
        }
        let top = Top::at_a_loss(next(arriving), then);
        self.write_top(&*writes, top)?;
        Ok(News::agents(top))
    }

    /// Forgets the conversations that were deleted long ago. The stop of
    /// any other is kept for as long as its log is, and so is one that
    /// was paused or archived since.
    pub fn sweep(&self) -> anyhow::Result<()> {
        let over = |stop: &Stop| {
            stop.deletion.is_some_and(|one| one.done)
                && !stop.paused
                && !stop.archived
                && crate::now().saturating_sub(stop.at) >= DELETED_SECS
        };
        if !self.all()?.stops.iter().any(over) {
            return Ok(());
        }
        let writes = self.writes()?;
        for stop in self.readable()?.stops.iter().filter(|stop| over(stop)) {
            writes.remove(&stop.file())?;
        }
        Ok(())
    }

    fn writes(&self) -> anyhow::Result<Box<dyn Writes + '_>> {
        let until = Instant::now() + LOCK_WAIT;
        self.home.writes(until).context("holding the agent's stops")
    }

    /// The number and `conversation`'s stop, made again if they're lost.
    fn read(&self, conversation: Option<&str>) -> anyhow::Result<(Top, Option<Stop>)> {
        match self.read_both(conversation) {
            Err(err) if err.is::<Damaged>() => self.mend()?,
            both => return both,
        }
        self.read_both(conversation)
    }

    /// As [`read`](Self::read), by whoever may write.
    fn read_or_mend(
        &self,
        writes: &dyn Writes,
        conversation: Option<&str>,
    ) -> anyhow::Result<(Top, Option<Stop>)> {
        match self.read_both(conversation) {
            Err(err) if err.is::<Damaged>() => self.mend_held(writes)?,
            both => return both,
        }
        self.read_both(conversation)
    }

    /// The conversation's first and the number second: a loss is written
    /// to the number before a damaged conversation's file goes. Where one
    /// was ever lost, the first may be earlier than that, so it's read
    /// until it stays as it was.
    fn read_both(&self, conversation: Option<&str>) -> anyhow::Result<(Top, Option<Stop>)> {
        let its = || match conversation {
            Some(name) => self.read_stop(&File::Of(key(name))),
            None => Ok(None),
        };
        let mut stop = its()?;
        loop {
            let top = self
                .read_file::<Top>(&File::Number)?
                .context(Damaged("the agent's number".into()))?;
            if top.loss.is_none() {
                return Ok((top, stop));
            }
            let again = its()?;
            if again == stop {
                return Ok((top, stop));
            }
            stop = again;
        }
    }

    fn read_stop(&self, file: &File) -> anyhow::Result<Option<Stop>> {
        let stop = self.read_file::<Stop>(file)?;
        if let Some(stop) = &stop {
            ensure!(
                *file == stop.file(),
                Damaged(format!("the stop of {:?}", stop.conversation))
            );
        }
        Ok(stop)
    }

    fn read_file<T: Specification>(&self, file: &File) -> anyhow::Result<Option<T>> {
        let bytes = match self.home.read(file) {
            Err(err) if err.kind() == std::io::ErrorKind::InvalidData => {
                return Err(err).with_context(|| Damaged(format!("{file:?}")));
            }
            bytes => bytes.context("reading the agent's stops")?,
        };
        let Some(bytes) = bytes else {
            return Ok(None);
        };
        match parse_json(&bytes) {
            // It says what it says, to a newer Link.
            Err(err) if link_files::schema::is_newer(&err) => Err(err),
            read => read.map(Some).with_context(|| Damaged(format!("{file:?}"))),
        }
    }

    /// All that can be read, and the files that can't. A number a newer
    /// release wrote is an error, as nothing can be told without it.
    fn readable(&self) -> anyhow::Result<Readable> {
        let mut damaged = Vec::new();
        let top = match self.read_file::<Top>(&File::Number) {
            Err(err) if err.is::<Damaged>() => {
                damaged.push(File::Number);
                None
            }
            top => top?,
        };
        let (mut stops, mut newer) = (Vec::new(), Vec::new());
        for file in self.home.conversations()? {
            match self.read_stop(&file) {
                Err(err) if err.is::<Damaged>() => damaged.push(file),
                Err(err) if link_files::schema::is_newer(&err) => newer.push(file),
                stop => stops.extend(stop?),
            }
        }
        Ok(Readable {
            top,
            stops,
            damaged,
            newer,
        })
    }

    fn mend(&self) -> anyhow::Result<()> {
        let writes = self.writes()?;
        self.mend_held(&*writes)
    }

    /// Makes a lost number again, and holds all that's older: above the
    /// clock and above every number that can still be read.
    fn mend_held(&self, writes: &dyn Writes) -> anyhow::Result<()> {
        let Readable {
            top,
            stops,
            damaged,
            ..
        } = self.readable()?;
        if top.is_some() && damaged.is_empty() {
            // Another mended it as this waited.
            return Ok(());
        }
        let last = highest(&stops).max(top.map_or(Number::default(), |top| top.number));
        // Work may have been made this very moment.
        let number = next(self.above(last));
        self.write_loss(writes, &damaged, Top::at_a_loss(number, LossState::Lost))?;
        let which = match damaged.is_empty() {
            true => "the agent's number is gone".into(),
            false => format!("{damaged:?} can't be read"),
        };
        link_format::aside_failed(
            "read what was stopped or paused, so older work waits",
            &which,
        );
        Ok(())
    }

    /// Writes `top`, and takes what's `damaged` out of the way. A number
    /// goes before it, and then it's missing, which is a loss too. The
    /// rest go after it, so nobody takes one for a chat with no stop.
    fn write_loss(&self, writes: &dyn Writes, damaged: &[File], top: Top) -> anyhow::Result<()> {
        if damaged.contains(&File::Number) {
            writes.set_aside(&File::Number)?;
        }
        self.write_top(writes, top)?;
        for file in damaged.iter().filter(|file| **file != File::Number) {
            writes.set_aside(file)?;
        }
        Ok(())
    }

    /// The next number after `last`: the time, unless the clock is behind.
    fn above(&self, last: Number) -> Number {
        Number((self.clock)()).max(next(last))
    }

    fn write_top(&self, writes: &dyn Writes, top: Top) -> anyhow::Result<()> {
        writes
            .write(&File::Number, &print_json(&top)?)
            .context("writing the agent's number")
    }

    fn write_stop(&self, writes: &dyn Writes, stop: &Stop) -> anyhow::Result<()> {
        writes
            .write(&stop.file(), &print_json(stop)?)
            .with_context(|| format!("writing the stop of {}", stop.conversation))
    }
}

struct Readable {
    top: Option<Top>,
    stops: Vec<Stop>,
    damaged: Vec<File>,
    newer: Vec<File>,
}

impl Readable {
    fn is_lost(&self) -> bool {
        self.top.is_none() || !self.damaged.is_empty()
    }
}

/// Every stop of an agent, and what holds in all of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct All {
    pub stops: Vec<Stop>,
    /// Those a newer release wrote. Nothing starts in their conversations
    /// until this Link is upgraded, and every other goes on.
    pub newer: Vec<File>,
    pub news: News,
}

/// The highest number any of `stops` says.
fn highest(stops: &[Stop]) -> Number {
    let each = stops.iter().map(|stop| stop.changed.max(stop.stopped));
    each.max().unwrap_or_default()
}

/// An agent's stops on their way to another machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Carried {
    number: Number,
    lost: bool,
    stops: Vec<Stop>,
}

/// A file of the stops that's missing, or can't be read as what it should
/// be, however often it's tried.
#[derive(Debug)]
struct Damaged(String);

impl std::fmt::Display for Damaged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} can't be read", self.0)
    }
}

fn fits(conversation: &str) -> anyhow::Result<()> {
    ensure!(
        conversation.len() <= MAX_STOPPED_NAME_BYTES,
        "this conversation has a name longer than {MAX_STOPPED_NAME_BYTES} bytes"
    );
    Ok(())
}

/// `text` as its file keeps it: whoever wrote it may be long-winded, and
/// a stop is never refused for that.
fn clipped(mut text: String) -> String {
    text.truncate(text.floor_char_boundary(MAX_CONVERSATION_BYTES));
    text
}

/// `stop`, or `conversation`'s first, as it's changed at `number` by `by`.
fn changed(stop: Option<Stop>, conversation: &str, number: Number, by: Ingress) -> Stop {
    let by = Ingress {
        route: clipped(by.route),
        surface: clipped(by.surface),
        ..by
    };
    let stop = stop.unwrap_or_else(|| Stop {
        conversation: conversation.into(),
        changed: number,
        stopped: Number::default(),
        paused: false,
        archived: false,
        deletion: None,
        by: by.clone(),
        at: 0,
    });
    Stop {
        changed: number,
        by,
        at: crate::now(),
        ..stop
    }
}

fn next(number: Number) -> Number {
    Number(number.0.saturating_add(1))
}

/// The time in milliseconds.
fn clock() -> u64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    // A clock before 1970 counts as none: the number rises by one.
    let since = since.unwrap_or(Duration::ZERO);
    u64::try_from(since.as_millis()).unwrap_or(0)
}

#[cfg(test)]
mod tests;
