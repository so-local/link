//! A turn: the owner's new message in, the agent's answer out. It reads
//! the conversation, the agent's settings and its instructions through
//! the store, calls the model, writes the answer there, and holds
//! nothing after: any process could take the next turn.
//!
//! When the model calls tools, the turn goes in rounds: each of its
//! answers is kept, each call made and its answer kept (the calls of one
//! round at once), and the model asked again with them, until it answers
//! with no call. Each is an event of the conversation, written as it
//! happens, so a turn cut short leaves the conversation as far as it
//! got.
//!
//! One turn runs per conversation, whichever process runs it: it holds
//! the conversation's lease in the store ([`Store::take_turn`]), renewed
//! while it runs. A message that comes while one runs is written at once,
//! conditionally on its number like every event, and then does as the
//! agent's spec says (`[turns] busy`): joins the running turn's next
//! round (steer), waits for a turn of its own (queue), or ends the
//! running turn and takes one (interrupt). A turn whose lease lapsed
//! crashed: the next to take it finishes it first.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use link_agent_spec::Busy;
use link_secretive::Duplicate;
use tokio::sync::{mpsc, watch};

use crate::agent::{Agent, Agents, Thread};
use crate::config::Config;
use crate::event::{self, Event};
use crate::store::{Owing, Part, Store, Took};
use crate::tools::{Answered, Kept, Listed, Toolbox};
use crate::{compact, limits, model, window};

mod appending;
mod asking;
mod awaiting;
mod beginning;
mod caching;
mod choosing;
mod command;
mod compaction;
mod configuring;
mod ending;
mod execution;
mod goal;
mod heard;
mod idle;
mod lease;
mod looking;
mod marks;
mod media;
mod messages;
mod recovery;
mod refit;
mod request;
mod requested;
mod rounds;
mod running;
mod senders;
mod skilling;
mod stops;
pub use appending::STEERED;
use awaiting::Wait;
use marks::{Marks, Released, Whose};
use rounds::call_meta;
pub use rounds::{OTHERS_ROUNDS_SPENT, ROUNDS_SPENT};
use senders::{Caller, Given, Senders, Sending};
pub use senders::{Heard, Telling};

use lease::{Holding, Renewing, holder};

/// A call's answer when its turn crashed before the tool answered: the
/// model decides whether to call again, so nothing runs twice unseen.
pub const NOT_MADE_AGAIN: &str = "It was interrupted, and not made again.";

/// The most tokens an event could be counted as: its line's bytes, and
/// its parts' as a text document's (the most of any kind).
const EVENT_TOKENS_MAX: usize =
    (crate::store::EVENT_MAX + event::PARTS_MAX as u64 * event::PART_MAX) as usize;

/// How often a running turn looks for an interruption, and how soon a
/// waiting message first looks for the turn to end ([`Waits`]).
const LOOK_EVERY: std::time::Duration = std::time::Duration::from_millis(100);

/// What came of a message.
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    /// Its turn's answer: the last round's.
    Answered(Box<Event>),
    /// Its answer is one that read another message too, which its chat is
    /// shown already as that one's.
    Along(Box<Event>),
    /// It joined a turn already running, whose answer answers it too.
    Steered,
    /// It was handed over before, and what came of it then is all there is.
    Repeated,
    /// No turn answers it now, and why.
    NotStarted(link_connection_contract::acp::NotStarted),
}

/// Runs `work`, file reads and writes, where it doesn't hold up the
/// other threads' turns: out of the async workers' way when there are
/// several.
fn off_runtime<T>(work: impl FnOnce() -> T) -> T {
    match tokio::runtime::Handle::try_current().map(|h| h.runtime_flavor()) {
        Ok(tokio::runtime::RuntimeFlavor::MultiThread) => tokio::task::block_in_place(work),
        _ => work(),
    }
}

/// Answers turns, for the agents in its [`Agents`].
pub struct Harness {
    /// What its agents' owners stopped, and the turns it runs.
    stops: stops::Stops,
    agents: Agents,
    store: Arc<dyn Store>,
    client: reqwest::Client,
    /// For tools, on this machine: never through a proxy.
    tools_client: reqwest::Client,
    /// Each tool's calls, as it last listed them: derived, and listed
    /// again by a process without them, which offers what the last one
    /// kept ([`crate::tools::Lists`]) of a tool that fails to list them.
    listed: Listed,
    /// Each tool's session, kept between turns until idle.
    kept: Kept,
    /// The leases its turns hold now ([`lease::Holding`]).
    holding: Holding,
    /// Each conversation's last model request it recorded, so the next
    /// records only what changed ([`requested`]).
    requested: requested::Requested,
    /// What runtimes on this machine said of their models' windows.
    reported: limits::Reported,
    /// The conversation's budget, in tokens, in place of the model's
    /// (tests).
    budget: Option<usize>,
    /// How long a turn waits for a tool to start and list its tools.
    open_timeout: std::time::Duration,
    /// How long a tool's start may run in all, past the turn that began
    /// it ([`crate::tools::start_limit`]).
    start_limit: std::time::Duration,
    /// Where each turn's measures go (`LNK_MEASURES`); none: nowhere.
    measures: Option<std::path::PathBuf>,
    /// The conversations summarizing after an answer.
    compacting: Marks,
    /// Who waits for an answer in each conversation.
    senders: Senders,
    /// The conversations whose summaries keep failing.
    unsummarized: compaction::Unsummarized,
    /// The conversations whose goal is pursued, and each one's goal as
    /// last found ([`goal::Goals`]).
    goals: goal::Goals,
    /// The first models found off lately, which a fallback answers for.
    off: crate::fallback::Off,
    /// Each event a turn writes, as it's written, for whoever watches
    /// ([`Self::watch`]).
    written: tokio::sync::broadcast::Sender<Written>,
    /// How many prompts it's answering for clients, and ACP connections
    /// open ([`Self::answering`]).
    answering: Arc<std::sync::atomic::AtomicUsize>,
}

/// One prompt being answered for a client, or one ACP connection open:
/// counted while held.
pub struct Answering(Arc<std::sync::atomic::AtomicUsize>);

impl Drop for Answering {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// An event a turn wrote, and whose conversation it's in.
#[derive(Clone, Debug)]
pub struct Written {
    pub agent: Agent,
    pub thread: Thread,
    pub event: Event,
}

impl Harness {
    /// What sums up a call of `agent`'s tool `name` in its title, as its
    /// tool last listed it ([`Listed::summary`]).
    pub fn summary(&self, agent: &Agent, name: &str) -> Option<(Vec<String>, serde_json::Value)> {
        self.listed.summary(agent, name)
    }

    pub fn new(agents: Agents, store: Arc<dyn Store>) -> anyhow::Result<Self> {
        link_fetch::install_crypto_provider();
        let client = reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(20))
            .read_timeout(std::time::Duration::from_secs(300))
            .build()
            .map_err(link_fetch::unmade)?;
        // A call may wait for you to allow it (`lnk sandbox question list`): as
        // long as its spec says (`[tools] timeout`), held to it per call.
        let tools_client = reqwest::Client::builder()
            .no_proxy()
            .connect_timeout(std::time::Duration::from_secs(10))
            .build()
            .map_err(link_fetch::unmade)?;
        Ok(Self {
            stops: Default::default(),
            agents,
            store,
            client,
            tools_client,
            listed: Listed::default(),
            kept: Kept::default(),
            requested: requested::Requested::default(),
            holding: Holding::default(),
            reported: limits::Reported::default(),
            budget: None,
            open_timeout: crate::tools::OPEN_TIMEOUT,
            start_limit: crate::tools::start_limit(),
            measures: crate::measures::from_env(),
            compacting: Marks::default(),
            senders: Senders::default(),
            unsummarized: Default::default(),
            goals: goal::Goals::default(),
            off: crate::fallback::Off::default(),
            written: tokio::sync::broadcast::channel(256).0,
            answering: Arc::default(),
        })
    }

    /// Counts a prompt being answered, or an ACP connection open, until
    /// the guard is dropped, so a stopping harness lets it finish
    /// ([`Self::answers`]).
    pub fn answering(&self) -> Answering {
        self.answering.fetch_add(1, Ordering::SeqCst);
        Answering(self.answering.clone())
    }

    /// How many prompts it's answering, and ACP connections open, now.
    pub fn answers(&self) -> usize {
        self.answering.load(Ordering::SeqCst)
    }

    /// `thread`'s goal pursued here until the guard is dropped; none
    /// while it already is: one pursuit at a time on a chat, of this
    /// harness's, never another's in the same process.
    pub(crate) fn pursuing<'a>(
        &'a self,
        agent: &'a Agent,
        thread: &'a Thread,
    ) -> Option<Released<'a>> {
        self.goals.pursuing.take(agent, thread)
    }

    /// Each event a turn writes from now on, of every agent and
    /// conversation: its answers, their calls, and the tools' answers.
    /// One that falls behind misses some, never holds a turn up.
    pub fn watch(&self) -> tokio::sync::broadcast::Receiver<Written> {
        self.written.subscribe()
    }

    /// Ends each tool's session no turn has used for as long as the
    /// agent's spec keeps one (`[tool.memory] keep`), or started as long
    /// ago as it lives (`max_age`), and its server's process with it.
    pub async fn end_idle_tools(&self) {
        self.kept.end_idle(None).await;
    }

    /// Lets go what's held only to answer sooner and no one has used for a
    /// while.
    pub fn rest(&self) {
        self.store.rest();
    }

    /// [`Self::end_idle_tools`], with `idle` and `age` in place of what
    /// the spec says (tests).
    pub async fn end_idle_tools_within(&self, idle: std::time::Duration, age: std::time::Duration) {
        self.kept.end_idle(Some((idle, age))).await;
    }

    /// How many tool sessions are kept (tests).
    pub fn tool_sessions(&self) -> usize {
        self.kept.len()
    }

    /// The agents this process answers for with ID `id`, one per owner.
    pub fn agents_with_id(&self, id: &str) -> Vec<Agent> {
        self.agents.with_id(id).into_iter().cloned().collect()
    }

    /// Asks `thread`'s running turn to end, as its answer is: what it
    /// wrote kept, marked interrupted. Nothing when none runs.
    pub fn interrupt(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<()> {
        match off_runtime(|| self.store.turn_running(agent, thread)) {
            true => off_runtime(|| self.store.interrupt_turn(agent, thread)),
            false => Ok(()),
        }
    }

    /// The conversations of `agent`.
    pub fn threads(&self, agent: &Agent) -> anyhow::Result<Vec<Thread>> {
        off_runtime(|| self.store.listed(agent))
    }

    /// Every event of `thread`, as kept.
    pub fn events(&self, agent: &Agent, thread: &Thread) -> anyhow::Result<Vec<Event>> {
        off_runtime(|| self.store.read(agent, thread))
    }

    /// The native export path shared by live ASP and stopped state capture:
    /// what's kept now, a running turn's part of it.
    pub fn exported_state(
        &self,
        agent: &Agent,
        kinds: &[link_agent_state_protocol::Kind],
    ) -> anyhow::Result<link_agent_state_protocol::State> {
        off_runtime(|| crate::acp::exported_state(self.store.as_ref(), agent, kinds))
    }

    /// The pages of the conversations [`Self::exported_state`] gives whole.
    pub(crate) fn pages(
        &self,
        agent: &Agent,
    ) -> anyhow::Result<link_agent_state_protocol::parts::Pages> {
        off_runtime(|| crate::acp::pages(self.store.as_ref(), agent))
    }

    /// The next of `pages`, and those after it.
    pub(crate) fn exported_page(
        &self,
        agent: &Agent,
        pages: link_agent_state_protocol::parts::Pages,
    ) -> anyhow::Result<(
        link_agent_state_protocol::methods::Exported,
        Option<link_agent_state_protocol::parts::Pages>,
    )> {
        off_runtime(|| crate::acp::exported_page(self.store.as_ref(), agent, pages))
    }

    /// What `read` reads of a running agent, once each message it was given
    /// is answered and none of its turns runs, so no question goes without
    /// its answer: refused where that takes longer than `limit`.
    #[expect(
        clippy::disallowed_methods,
        reason = "a turn and its senders end apart, and tell nobody here"
    )]
    pub async fn between_turns<T>(
        &self,
        agent: &Agent,
        limit: std::time::Duration,
        read: impl Fn() -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let begun = || (self.senders.begun(), self.holding.begun());
        let busy = || self.senders.any(agent) || self.holding.any(agent);
        let quiet = async {
            loop {
                let before = begun();
                if !busy() {
                    let state = read()?;
                    // None began as it was read.
                    if begun() == before {
                        return Ok(state);
                    }
                }
                tokio::time::sleep(LOOK_EVERY).await;
            }
        };
        tokio::time::timeout(limit, quiet)
            .await
            .map_err(|_| anyhow::anyhow!("a turn is running: ask again once it ends"))?
    }

    /// Portable session updates, including its stored media and thinking.
    pub fn session_updates(
        &self,
        agent: &Agent,
        thread: &Thread,
    ) -> anyhow::Result<Vec<link_agent_state_protocol::acp::schema::v1::SessionUpdate>> {
        off_runtime(|| {
            let events = self.store.read(agent, thread)?;
            crate::acp::history::archived(&events, |part| {
                self.store.part(agent, thread, &part.file)
            })
        })
    }

    /// Writes `session` as `thread`'s conversation, one brought from
    /// another harness, limited first to the tools it was limited to. Where `thread` holds some already, only what
    /// follows them, when the conversation brought goes on from them;
    /// false, and nothing written, when it doesn't.
    pub fn bring(
        &self,
        agent: &Agent,
        thread: &Thread,
        session: &link_agent_state_protocol::forms::Session,
        origin: Option<&str>,
    ) -> anyhow::Result<bool> {
        off_runtime(|| {
            let mut before = self.store.read(agent, thread)?;
            let carried = crate::acp::history::carried(&session.updates);
            let Some(new) = crate::acp::history::goes_on(&before, &carried) else {
                return Ok(false);
            };
            if let Some(tools) = &session.tools {
                self.store.narrow_tools(agent, thread, tools)?;
            }
            for (mut event, media) in carried.into_iter().skip(new) {
                let (parts, left) = self.keep(agent, thread, media);
                if let Some(left) = left {
                    anyhow::bail!("an imported part could not be kept: {left}");
                }
                event.parts = parts;
                event.seq = before.len() as u64 + 1;
                // Named here, where it's kept: an ID is minted where a
                // message is written, never carried from another harness.
                event.id = None;
                event.name_message()?;
                if before.is_empty() {
                    event.origin = origin.map(str::to_string);
                }
                self.store.append(agent, thread, &event, &before)?;
                before.push(event);
            }
            Ok(true)
        })
    }

    /// The folder `agent`'s tools work in: its Home.
    pub fn workspace(&self, agent: &Agent) -> Option<std::path::PathBuf> {
        self.agents.workspace(agent)
    }

    /// The agents this process answers for named `name`, one per owner.
    pub fn agents_named(&self, name: &str) -> Vec<Agent> {
        self.agents.named(name).into_iter().cloned().collect()
    }

    /// Whether this process answers for `agent`.
    pub fn answers_for(&self, agent: &Agent) -> bool {
        self.agents.paths(agent).is_ok()
    }

    /// `agent`'s settings, as its store has them.
    pub fn config(&self, agent: &Agent) -> anyhow::Result<Config> {
        off_runtime(|| self.store.config(agent))
    }

    /// `agent`'s turn on `thread` for `message`, as [`Self::ask`]: its
    /// answer, or an error for a message that joined a running turn.
    pub async fn turn(
        &self,
        agent: &Agent,
        thread: &Thread,
        message: &str,
        pieces: mpsc::Sender<String>,
    ) -> anyhow::Result<Event> {
        match self
            .ask(agent, thread, Event::user(message), pieces, None)
            .await?
        {
            Asked::Answered(answer) | Asked::Along(answer) => Ok(*answer),
            Asked::Steered | Asked::Repeated => anyhow::bail!("it joined the turn already running"),
            Asked::NotStarted(why) => anyhow::bail!("no turn started: {why:?}"),
        }
    }

    /// Narrows `agent`'s conversation `thread` to `tools`, of those it
    /// may use, from its next turn on.
    pub fn narrow_tools(
        &self,
        agent: &Agent,
        thread: &Thread,
        tools: &[String],
    ) -> anyhow::Result<()> {
        off_runtime(|| self.store.narrow_tools(agent, thread, tools))
    }

    /// `message` for `agent` on `thread`: kept, and answered in a turn,
    /// each piece of the answer sent to `pieces` while it's written. With
    /// tools, each call and its answer kept too, in rounds. While another
    /// turn runs, as the agent's spec says (`[turns] busy`): steered into
    /// it ([`Asked::Steered`]), or answered in a turn of its own once
    /// that one ends, or ends. `begun` is told once it's sure to be
    /// answered here, not steered.
    pub async fn ask(
        &self,
        agent: &Agent,
        thread: &Thread,
        message: Event,
        pieces: mpsc::Sender<String>,
        begun: Option<tokio::sync::oneshot::Sender<()>>,
    ) -> anyhow::Result<Asked> {
        self.ask_told(agent, thread, message, pieces, begun, None, None)
            .await
    }
}

/// How a turn compacts its conversation (`[window] compact_at`).
struct Compact {
    /// The longest summary, in tokens: the window's room past the
    /// conversation's share, at most the longest answer.
    room: u32,
    /// The conversation's whole share, the room included: the most the
    /// window as last sent may hold to be answered with before what
    /// leaves it is summarized.
    full: usize,
    /// The model saves to its notes first (`[window] save_notes`, and a
    /// tool to save with).
    save: bool,
}

/// What was read of a conversation: its events from the one numbered
/// `from` to its last, as they were then.
pub(super) struct Read {
    events: Vec<Event>,
    from: u64,
}

impl Read {
    /// Its events numbered `first` and on, when it holds them all.
    fn from(&self, first: u64) -> Option<Vec<Event>> {
        (self.from <= first.max(1)).then(|| {
            self.events
                .iter()
                .filter(|e| e.seq >= first)
                .cloned()
                .collect()
        })
    }
}

/// What a turn does with its lease.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Work {
    /// Answers what it's asked: a turn.
    Answer,
    /// Summarizes what's before the owner's last message, now
    /// (`/chat:compact`), and answers what it did: under what it was
    /// asked.
    Compact(link_interactions::stops::Work),
}

/// What [`Harness::prepare`] makes ready for a turn: what it's asked
/// with, its conversation's events from where the window's walk goes
/// on, the mark it goes on from and the one kept, and the budget it's
/// walked with.
pub(super) struct Prepared<'a> {
    ask: Ask<'a>,
    events: Vec<Event>,
    mark: Option<window::Mark>,
    kept: window::Mark,
    budget: usize,
}

/// A turn's own: whose, where, where its pieces go, whether it's asked
/// to end, the last event it was asked for, and its measures.
struct Turn<'a> {
    /// Itself in its conversation's log.
    begun: &'a beginning::Begun,
    work: Work,
    agent: &'a Agent,
    thread: &'a Thread,
    pieces: &'a mpsc::Sender<String>,
    cancelled: watch::Receiver<bool>,
    measuring: Option<&'a crate::measures::Measuring>,
    /// Who asked it, told the answer once it's whole, when the turn goes
    /// on after it (it summarizes): whoever waits needn't.
    caller: &'a Caller<'a>,
    /// Its answer was whole before it summarized, and measured then.
    whole: std::sync::atomic::AtomicBool,
    /// A summary it asked for failed: it asks for no other.
    unsummarized: std::sync::atomic::AtomicBool,
    /// What it leaves out since its model refused a prompt as too long.
    refit: refit::Refit,
    written: &'a tokio::sync::broadcast::Sender<Written>,
    /// What its requests asked of the provider's cache, once chosen.
    cache: std::sync::OnceLock<Option<String>>,
}

impl Turn<'_> {
    /// Tells whoever waits the turn's answer, once.
    fn tell(&self, answer: &Event) {
        let told = self
            .caller
            .told
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(told) = told
            && told.answer.send(answer.clone()).is_err()
        {
            link_format::aside_failed("send to a listener", &"nothing is listening");
        }
    }

    /// It wrote `event`, of its own: its measures count up to it.
    fn wrote(&self, event: &Event) {
        if let Some(measuring) = self.measuring {
            measuring.wrote(event.seq);
        }
        // not an error: with nobody following, it's told to nobody
        drop(self.written.send(Written {
            agent: self.agent.clone(),
            thread: self.thread.clone(),
            event: event.clone(),
        }));
    }
}

/// What a message sent while a turn runs may ask to do: wait or
/// interrupt it, always; steer it, where the spec steers, since a
/// running turn reads what joins it only then.
pub fn takes(config: &Config) -> Vec<Busy> {
    let mut takes = vec![Busy::Queue, Busy::Interrupt];
    if busy(config) == Busy::Steer {
        takes.insert(0, Busy::Steer);
    }
    takes
}

/// What a message waiting for a turn does: as the agent's spec says
/// (`[turns] busy`), else as Link's does.
fn busy(config: &Config) -> Busy {
    let of = |spec: link_agent_spec::Spec| spec.turns.and_then(|t| t.busy);
    of(config.opinions())
        .or_else(|| of(link_agent_spec::link()))
        .unwrap_or(Busy::Steer)
}

/// What a turn asks the model with, every round.
struct Ask<'a> {
    config: &'a Config,
    instructions: &'a str,
    /// Where each part of the instructions is, by name.
    spans: &'a [link_model_contract::context::Span],
    /// The longest answer, in tokens.
    answer: u32,
    /// The window, in tokens.
    window: u32,
    /// What the model costs, when it's known.
    price: Option<link_model_contract::Price>,
    /// Where its price jumps for a long prompt.
    above: Vec<link_model_contract::Jump>,
    /// What its provider's cache offers, which prices its writes.
    offers: Vec<link_model_contract::Offer>,
    /// How it thinks.
    thinking: model::Think,
    /// Asked of the provider's faster service (`/model:set --fast`).
    fast: bool,
    /// The most rounds of calls in one turn: the model is asked once
    /// more after them, told to call nothing (`[turns] rounds`).
    rounds: usize,
    /// The most in a turn the owner didn't begin, never more than `rounds`
    /// (`[turns] others_rounds`).
    others_rounds: usize,
    /// The most of one answer's calls that run at once (`[turns] calls`):
    /// every one is made, the rest as those end.
    at_once: usize,
    /// The limits a turn toward a goal keeps to; none where it has no goals.
    goals: Option<link_agent_spec::Goals>,
    /// A message come while it runs joins it (`[turns] busy`).
    steer: bool,
    /// What leaves the window is summarized first; none, it just leaves.
    compact: Option<Compact>,
    /// Its conversation's compaction for when it's quiet is kept after its
    /// answer ([`idle::quiet_after`]), which is told first.
    quiet: bool,
    /// Its fallback model, if it has one.
    second: Option<crate::fallback::Second>,
    /// How long the provider's cache is asked to keep its prompt; none,
    /// as long as it keeps one unasked ([`caching::Caching`]).
    cache: Option<String>,
}

impl Ask<'_> {
    /// The most tokens of the conversation a prompt holds, where its window
    /// is walked with `budget`, and whether what leaves it is summarized.
    fn full(&self, budget: usize) -> (usize, bool) {
        match &self.compact {
            Some(how) => (how.full, true),
            None => (budget, false),
        }
    }
}

/// The turn's instructions: as composed again, else as it began.
fn system<'b>(recomposed: &'b Option<String>, ask: &Ask<'b>) -> &'b str {
    recomposed.as_deref().unwrap_or(ask.instructions)
}

/// The number of the event after `events`.
fn next_seq(events: &[Event]) -> u64 {
    events.last().map_or(1, |e| e.seq.saturating_add(1))
}
