//! `lnk agent chat send`: talking to an agent from this machine, on `link`, a
//! connection of Link's own with no account and no bot. Its threads are
//! the owner's chats, each named by its ID, `chat:<id>`.
//!
//! A message goes as a connection's bridge sends one: to the harness's
//! endpoint, with its thread, its key and its proof
//! ([`link_connection_contract::ask_for`]), as the owner's, so a harness
//! that answers an endpoint speaks it with nothing new. Only the agent's
//! user reaches it: what reaches the endpoint (its plan,
//! [`crate::bridge::Plan`]) is readable by that user alone.
//!
//! An answer in a `link` thread nobody waited for is handed over at the
//! next chat on that thread: one to a message from others (a schedule, a
//! background command ending) is held by the agent's bridge ([`Held`]),
//! and one its harness finished after its caller went (a crash, Ctrl-C)
//! is kept by its harness until a chat on that thread asks for it
//! ([`crate::bridge::WayIn::recover_for`]).
//!
//! An agent a cloud account hosts is reached through that account's
//! adapter instead (`agent-call`, its `agent.chat.send`), on the
//! same threads: what it answers nobody waited for stays where it runs.

use link_format::WithinExt;
use std::io::Write;
use std::time::Duration;

use link_connection_contract::work;
use serde::{Deserialize, Serialize};

use crate::bridge::WayIn;

mod conversing;
mod elsewhere;
mod held;
mod hosted;
mod quiet;
mod screen;
mod stopping;
pub use conversing::{Plain, Prompting, converse};
pub use elsewhere::{
    answered_by, ask_aside, ask_owner, notice_aside, only_the_owner, told, waits_for_owner,
};
pub use held::Held;
pub(crate) use held::saved;
use hosted::{asked_hosted, hosted_ask};
use screen::Unshown;
pub use screen::{Asked, Screen};

/// The connection's name, and whether a thread is one of its chats: the
/// `link` connection's, as every side of it names them.
pub use link_connection_contract::{LINK as CONNECTION, is_chat};

/// Whether `thread` is a webhook's conversation, which its owner reads and
/// writes in only here.
pub fn is_webhooks(thread: &str) -> bool {
    link_connection_contract::connection_of(thread) == Some(crate::webhooks::PREFIX)
}

/// What the owner and their agent's model call this connection: their
/// terminal, where `lnk agent chat` runs.
pub const TERMINAL: &str = "cli";

/// How often a chat waiting for its next message asks for answers nobody
/// waited for, and a message that joined a running turn for that turn's
/// answer.
pub const LOOK_EVERY: Duration = Duration::from_millis(500);

/// The longest a message that joined a running turn goes between two looks
/// for its answer, however long the turn runs.
const LOOK_AT_MOST: Duration = Duration::from_secs(1);

/// How long it goes on looking once no turn runs in its conversation: a
/// harness keeps an answer nobody took a moment after its turn ends.
const JOINED_WAIT: Duration = Duration::from_secs(10);

/// What `lnk agent chat send --json` prints.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chatted {
    /// The chat, `chat:<id>`.
    pub chat: String,
    /// The answer's message ID, where its harness names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The agent's answer to the message.
    pub answer: String,
    /// The answers in the thread nobody waited for, handed over before
    /// it, oldest first.
    pub held: Vec<String>,
}

/// The answers in a chat's thread nobody waited for ([`Chat::handed`]),
/// each kept where it was until it's shown ([`Chat::shown`]).
#[derive(Default)]
pub struct Handed {
    /// What they say, oldest first.
    pub answers: Vec<String>,
    /// Those its bridge held.
    waiting: Vec<held::HeldAnswer>,
    /// Those its harness keeps.
    kept: Vec<crate::bridge::Kept>,
    /// The loss of its stops that they say.
    lost: Option<link_interactions::stops::Lost>,
    /// Two chats on one thread never both show one answer, nor two of the
    /// agent's one sent to the terminal.
    locks: Vec<std::fs::File>,
}

/// An answer to a message, and what its harness keeps of it until the chat
/// has shown it: that of a turn the message joined.
#[derive(Default)]
struct Answered {
    text: String,
    /// The answers of that turn given before it read the message, which
    /// nobody waited for.
    before: Vec<crate::bridge::Kept>,
    kept: Vec<crate::bridge::Kept>,
    /// Its thread's lock, held till then.
    _taking: Option<std::fs::File>,
}

impl From<String> for Answered {
    fn from(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

/// One chat: a thread of an agent's, wherever it runs.
pub struct Chat {
    way: Way,
    thread: String,
    /// How its agent's harness is reached now, read anew in an open chat.
    plans: Option<Plans>,
}

/// Reads how an agent's harness is reached now.
type Plans = Box<dyn Fn() -> anyhow::Result<crate::bridge::Plan> + Send + Sync>;

/// Where a chat's messages go.
enum Way {
    /// The agent's harness on this machine, through its bridge's way to
    /// it.
    Here {
        // Boxed, as the account is: each is large, and a command has
        // one chat.
        way_in: Box<WayIn>,
        held: Held,
        /// Whether its harness keeps the answers nobody took
        /// ([`crate::bridge::Plan::recover`]).
        recover: bool,
    },
    /// The cloud account hosting it, through its adapter's `agent-call`
    /// (`agent.chat.send`): an answer nobody waited for there
    /// stays in its conversation there.
    Hosted {
        account: Box<link_agent_place::Account>,
        agent: link_agent_place::HostedAgent,
    },
    HostedTeam {
        account: Box<link_agent_place::Account>,
        team: String,
        member: Option<String>,
    },
}

/// A command of the owner's under way, and what they're told of it.
type Doing<'a> = std::pin::Pin<Box<dyn Future<Output = anyhow::Result<String>> + Send + 'a>>;

/// What came of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// The agent's answer, whole.
    Answered(String),
    /// Ctrl-C: the turn was stopped, or goes on where it can't be, as this
    /// says.
    Stopped(String),
    /// It ended with no answer, and a command typed meanwhile said why.
    Commanded,
}

impl Chat {
    /// Agent `agent`'s thread `thread`, its harness reached as `plan`
    /// says.
    pub fn new(
        agent: &crate::settings::Settings,
        plan: &crate::bridge::Plan,
        thread: String,
    ) -> Self {
        let name = agent.name.clone();
        Self::with(
            WayIn::new(agent, plan),
            thread,
            Held::of(&agent.name),
            plan.recover,
        )
        .following(move || crate::bridge::Plan::load(&name))
    }

    /// The same, an open one reaching its harness as `plans` says at each
    /// message.
    pub fn following(
        mut self,
        plans: impl Fn() -> anyhow::Result<crate::bridge::Plan> + Send + Sync + 'static,
    ) -> Self {
        self.plans = Some(Box::new(plans));
        self
    }

    /// Reaches the harness its agent runs now, which each start gives a new
    /// key: whether that's another than before.
    fn follows(&mut self) -> bool {
        let (Way::Here { way_in, .. }, Some(plans)) = (&mut self.way, &self.plans) else {
            return false;
        };
        match plans() {
            Ok(plan) => way_in.follow(&plan),
            Err(err) => {
                link_format::daemon::debug!("an open chat keeps the way it had: {err:#}");
                false
            }
        }
    }

    /// [`Chat::new`], from its parts.
    pub fn with(way_in: WayIn, thread: String, held: Held, recover: bool) -> Self {
        Self {
            way: Way::Here {
                way_in: Box::new(way_in),
                held,
                recover,
            },
            thread,
            plans: None,
        }
    }

    /// Hosted agent `agent`'s thread `thread`, on the cloud account
    /// `account` that hosts it.
    pub fn hosted(
        account: link_agent_place::Account,
        agent: link_agent_place::HostedAgent,
        thread: String,
    ) -> Self {
        Self {
            way: Way::Hosted {
                account: Box::new(account),
                agent,
            },
            thread,
            plans: None,
        }
    }

    pub fn thread(&self) -> &str {
        &self.thread
    }

    /// A team's owner chat, resolved again at the hosting service for
    /// every message, including after a lead or membership change.
    pub fn hosted_team(
        account: link_agent_place::Account,
        team: String,
        member: Option<String>,
        thread: String,
    ) -> Self {
        Self {
            way: Way::HostedTeam {
                account: Box::new(account),
                team,
                member,
            },
            thread,
            plans: None,
        }
    }

    /// The answers in this thread nobody waited for and its owner hasn't
    /// seen, oldest first: those its bridge held, then those its harness
    /// kept. Each stays kept until it's shown ([`Self::shown`]), so a
    /// harness that can't be reached, or a chat that ends first, loses
    /// none. None for an agent hosted elsewhere, whose host keeps none, nor
    /// for an agent's tool: they're the owner's, some of them questions.
    pub async fn handed(&self) -> anyhow::Result<Handed> {
        if link_sandbox_contract::run_by_an_agents_tool() {
            return Ok(Handed::default());
        }
        let Way::Here {
            way_in,
            held,
            recover,
        } = &self.way
        else {
            return Ok(Handed::default());
        };
        // What's sent to the terminal is another chat's to show while that
        // chat holds it, so a paused one holds up none.
        let mut locks = vec![held.taking(&self.thread)?];
        let terminals = held.taking_now(CONNECTION)?;
        let terminal = terminals.is_some();
        locks.extend(terminals);
        let mut kept = match *recover {
            true => way_in.recover_for(Some(&self.thread), &[]).await?,
            false => Vec::new(),
        };
        // One its harness doesn't keep is given once: held here meanwhile.
        for once in kept.extract_if(.., |one| one.id.is_none()) {
            if !once.text.trim().is_empty() {
                held.keep(&self.thread, &once.text)?;
            }
            way_in.handed_over(&self.thread, &[once]).await?;
        }
        let waiting = held.waiting(&self.thread, terminal)?;
        let mut answers: Vec<String> = waiting.iter().map(|one| one.text.clone()).collect();
        let texts = kept.iter().map(|one| one.text.clone());
        answers.extend(texts.filter(|text| !text.trim().is_empty()));
        // Its stops were lost, and no chat of its owner's said so.
        let lost = match terminal {
            true => work::untold_loss(way_in.endpoint())?,
            false => None,
        };
        if lost.is_some() {
            answers.push(work::lost_words(&way_in.endpoint().agent));
        }
        Ok(Handed {
            answers,
            waiting,
            kept,
            lost,
            locks,
        })
    }

    /// Lets go of what `handed` holds, now its owner has seen it.
    pub async fn shown(&self, handed: Handed) -> anyhow::Result<()> {
        let Way::Here { way_in, held, .. } = &self.way else {
            return Ok(());
        };
        held.let_go(&handed.waiting)?;
        way_in.handed_over(&self.thread, &handed.kept).await?;
        match handed.lost {
            Some(lost) => work::told_lost(way_in.endpoint(), lost),
            None => Ok(()),
        }
    }

    /// Shows on `out` the answers nobody waited for, and lets them go:
    /// under [`WHILE_AWAY`] as a chat opens (`opens`), and as they are in
    /// one that's open.
    async fn show_away(&self, out: &mut dyn Screen, opens: bool) -> anyhow::Result<()> {
        let handed = self.handed().await?;
        match opens {
            true => show_handed(out, &handed.answers)?,
            false => show_come(out, &handed.answers)?,
        }
        self.shown(handed).await
    }

    /// Says on `out` which of its owner's other chats a message waits in,
    /// and how each is opened: it shows there alone.
    fn say_elsewhere(&self, out: &mut dyn Write) -> anyhow::Result<()> {
        let Way::Here { way_in, held, .. } = &self.way else {
            return Ok(());
        };
        let agent = &way_in.endpoint().agent;
        for (thread, count) in held.elsewhere(&self.thread)? {
            let open = link_format::cmd!("lnk agent chat --agent {} --chat {}", agent, thread);
            let waits = match count {
                1 => "A message waits".to_string(),
                many => format!("{many} messages wait"),
            };
            writeln!(out, "{waits} in another chat: {}\n", open.text())?;
        }
        Ok(())
    }

    /// Sends `text` as the owner's, each piece of the answer to
    /// `progress` as it comes; the answer. A message that joined a turn
    /// already running (a turn whose chat stopped waiting) is answered by
    /// that turn's answer, once its harness has it.
    async fn ask(
        &self,
        text: &str,
        progress: &tokio::sync::watch::Sender<link_connection_contract::Progress>,
    ) -> anyhow::Result<Answered> {
        use link_connection_contract::Asked;
        match &self.way {
            Way::HostedTeam {
                account,
                team,
                member,
            } => {
                let mut args = serde_json::json!({
                    "team": link_agent_team::resource(team),
                    "chat": self.thread,
                    "message": text,
                });
                if let Some(member) = member {
                    args["member"] = member.clone().into();
                }
                asked_hosted(account, args, None, progress)
                    .await
                    .map(Into::into)
            }
            Way::Here {
                way_in, recover, ..
            } => {
                self.owners_answer(text)?;
                // What its harness keeps in the thread before it's sent:
                // none of it is the answer of a turn the message joins,
                // which runs.
                // A command of the owner's waits for nothing.
                let before = match *recover && !work::is_command(text) {
                    true => way_in.kept(&self.thread).await?,
                    false => Vec::new(),
                };
                if is_webhooks(&self.thread) && !work::is_command(text) {
                    way_in.goes_on(&self.thread);
                }
                let asked = link_connection_contract::ask_for(
                    way_in.endpoint(),
                    &self.thread,
                    text,
                    progress,
                )
                .await?;
                match asked {
                    Asked::Answer(answer) | Asked::Along(answer) => Ok(answer.into()),
                    Asked::Steered if work::is_command(text) => Ok(JOINS.to_string().into()),
                    Asked::Steered => self.joined(&before).await,
                }
            }
            Way::Hosted { account, agent } => {
                hosted_ask(account, agent, &self.thread, text, progress)
                    .await
                    .map(Into::into)
            }
        }
    }

    /// The answer of the turn a message joined, waited for as long as that
    /// turn runs: kept by its harness when it ends, since the chat that started it stopped waiting. One kept
    /// before the message was sent (`before`) isn't it, and stays for the
    /// next chat; a schedule's answer is held apart ([`Held`]), never
    /// taken for it. One the turn gave before it read the message isn't it
    /// either ([`Answered::before`]).
    #[expect(
        clippy::disallowed_methods,
        reason = "polls the thread for what was handed, which is written without notice"
    )]
    async fn joined(&self, before: &[String]) -> anyhow::Result<Answered> {
        let Way::Here {
            way_in,
            held,
            recover,
        } = &self.way
        else {
            anyhow::bail!("only a chat with an agent here joins a turn");
        };
        anyhow::ensure!(
            *recover,
            "it joined the turn already running in {}, whose answer goes where that turn's does",
            self.thread
        );
        let mut ran = tokio::time::Instant::now();
        let mut look = LOOK_EVERY;
        while ran.elapsed() < JOINED_WAIT {
            let taking = held.taking(&self.thread)?;
            let (kept, running) = way_in.recover_beside(Some(&self.thread), before).await?;
            if running.contains(&self.thread) {
                ran = tokio::time::Instant::now();
            }
            let (earlier, kept): (Vec<_>, Vec<_>) = kept.into_iter().partition(|one| one.unread);
            let texts = kept.iter().map(|one| one.text.as_str());
            let texts: Vec<&str> = texts.filter(|text| !text.trim().is_empty()).collect();
            if !texts.is_empty() {
                return Ok(Answered {
                    text: texts.join("\n\n"),
                    before: earlier,
                    kept,
                    _taking: Some(taking),
                });
            }
            way_in.handed_over(&self.thread, &kept).await?;
            drop(taking);
            tokio::time::sleep(look).await;
            look = (look * 2).min(LOOK_AT_MOST);
        }
        Err(link_format::refused(anyhow::anyhow!(
            "it joined the turn already running in {}, which has ended. An answer it gave went \
             where that turn was started, and one that comes later shows at the next lnk agent chat",
            self.thread
        )))
    }

    /// Sends `text` and writes the answer to `out` as it comes, until it
    /// ends or `stop` resolves (Ctrl-C), which stops it.
    pub async fn turn(
        &self,
        text: &str,
        out: &mut dyn Screen,
        stop: impl std::future::Future<Output = ()>,
    ) -> anyhow::Result<Said> {
        let (press, mut pressed) = tokio::sync::mpsc::channel(1);
        let stops = async {
            stop.await;
            press.send(()).await.is_ok() && std::future::pending().await
        };
        tokio::select! {
            said = self.turn_answering(text, out, &mut pressed, None) => said,
            _ = stops => anyhow::bail!("the turn's stop went unheard"),
        }
    }

    /// [`Self::turn`], meanwhile showing a question the agent's turn asks
    /// its owner, kept for this chat, and answering it with a line typed
    /// from `lines` that is its code. With no `lines`, it's shown with the
    /// command that answers it. An owner's command typed is done at
    /// once, one at a time. Any other line typed goes to `typed`, for
    /// after the turn. The first of `stop` stops it, and the second stops
    /// waiting for it to end.
    pub async fn turn_answering(
        &self,
        text: &str,
        out: &mut dyn Screen,
        stop: &mut tokio::sync::mpsc::Receiver<()>,
        mut lines: Option<(
            &mut tokio::sync::mpsc::Receiver<String>,
            &mut std::collections::VecDeque<String>,
        )>,
    ) -> anyhow::Result<Said> {
        let (progress, mut pieces) =
            tokio::sync::watch::channel(link_connection_contract::Progress::default());
        let asking = self.ask(text, &progress);
        tokio::pin!(asking);
        let mut shown = out.answer();
        let replaced = self.replaces_calls();
        let mut look = tokio::time::interval(LOOK_EVERY);
        // The questions shown where nothing typed is read, by their codes.
        let mut asked_aside = std::collections::BTreeSet::new();
        let by_tool = link_sandbox_contract::run_by_an_agents_tool();
        // The commands typed meanwhile, the first one under way.
        let mut commands = std::collections::VecDeque::<String>::new();
        let (quiet, _) = tokio::sync::watch::channel(Default::default());
        let mut doing: Option<Doing<'_>> = None;
        let mut commanded = false;
        // Said only to a person at the chat: a script reads the answer.
        let mut nothing_new = quiet::Quiet::new(std::time::Instant::now());
        loop {
            if doing.is_none()
                && let Some(command) = commands.pop_front()
            {
                let quiet = &quiet;
                commanded = true;
                doing = Some(Box::pin(async move {
                    Ok(self.ask(&command, quiet).await?.text)
                }));
            }
            tokio::select! {
                // First, so a turn that a command ends is told after it.
                biased;
                said = async {
                    match doing.as_mut() {
                        Some(doing) => doing.await,
                        None => std::future::pending().await,
                    }
                } => {
                    doing = None;
                    out.show(&shown.pause())?;
                    let said = said.unwrap_or_else(|err| format!("{err:#}"));
                    writeln!(out, "{}", printable(&said))?;
                }
                asked = &mut asking => {
                    let answered = asked?;
                    // What it said last, shown first: the answer can end
                    // before its last words were, and ended on nothing
                    // shown it's shown whole, its calls again.
                    let so_far = pieces.borrow_and_update().clone();
                    out.show(&shown.grow(shown_calls(replaced, out, &so_far), &so_far.text))?;
                    self.show_before(out, &answered).await?;
                    out.show(&shown.end(Some(&answered.text)))?;
                    self.seen(&answered).await?;
                    let Answered { text: answer, _taking, .. } = answered;
                    drop(_taking);
                    // What was typed is done, though the turn is over.
                    let first = doing.take();
                    let left = commands.iter().map(async |text| Ok(self.ask(text, &quiet).await?.text));
                    for doing in first.into_iter().chain(left.map(|asked| Box::pin(asked) as _)) {
                        let said = doing.await.unwrap_or_else(|err| format!("{err:#}"));
                        writeln!(out, "{}", printable(&said))?;
                    }
                    return Ok(match commanded && answer.trim().is_empty() {
                        true => Said::Commanded,
                        false => Said::Answered(answer),
                    });
                }
                Ok(()) = pieces.changed() => {
                    nothing_new.heard(std::time::Instant::now());
                    let so_far = pieces.borrow_and_update().clone();
                    out.show(&shown.grow(shown_calls(replaced, out, &so_far), &so_far.text))?;
                }
                _ = look.tick() => {
                    let questions = match lines.is_some() && !by_tool {
                        true => self.questions(),
                        false => self.questions_elsewhere(&mut asked_aside),
                    };
                    for question in questions {
                        out.show(&shown.pause())?;
                        out.ask(&Asked {
                            agent: self.with_whom().to_string(),
                            text: printable(&question),
                        })?;
                        nothing_new.heard(std::time::Instant::now());
                    }
                    if lines.is_some() {
                        let last = pieces.borrow().calls.last().cloned();
                        let now = std::time::Instant::now();
                        if let Some(said) = nothing_new.said(now, last.as_deref()) {
                            out.show(&shown.pause())?;
                            writeln!(out, "{}", printable(&said))?;
                        }
                    }
                }
                Some(line) = async {
                    match lines.as_mut() {
                        Some((lines, _)) => lines.recv().await,
                        None => std::future::pending().await,
                    }
                } => {
                    // A question's code answers it here, as on any chat;
                    // anything else but a command waits for the turn to
                    // end.
                    if matches!(self.way, Way::Here { .. }) && work::is_command(&line) {
                        commands.push_back(line);
                        continue;
                    }
                    match self.answers(&line) {
                        Some(heard) => {
                            out.show(&shown.pause())?;
                            writeln!(out, "{}", printable(heard.told()))?;
                            // Said to the agent too, after its turn.
                            if let link_connection_contract::questions::Heard::Unclear { words } = heard
                                && let Some((_, typed)) = lines.as_mut()
                            {
                                typed.push_back(words);
                            }
                        }
                        None => {
                            if let Some((_, typed)) = lines.as_mut() {
                                typed.push_back(line);
                            }
                        }
                    }
                }
                Some(()) = stop.recv() => {
                    out.show(&shown.end(None))?;
                    let (ended, told) = self.stop_turn(text, asking, out, stop).await?;
                    // It ended all the same: what of it wasn't shown is,
                    // before its harness lets go of it.
                    if let Some(answered) = ended
                        && out.shows()
                    {
                        let so_far = pieces.borrow_and_update().clone();
                        let calls = shown_calls(replaced, out, &so_far);
                        out.show(&shown.grow(calls, &so_far.text))?;
                        self.show_before(out, &answered).await?;
                        out.show(&shown.end(Some(&answered.text)))?;
                        self.seen(&answered).await?;
                    }
                    return Ok(Said::Stopped(told));
                }
            }
        }
    }

    /// Shows the answers given before `answered` under [`WHILE_AWAY`], and
    /// lets them go: where `out` shows nothing, they stay for the next chat.
    async fn show_before(&self, out: &mut dyn Screen, answered: &Answered) -> anyhow::Result<()> {
        if let Way::Here { way_in, .. } = &self.way
            && out.shows()
        {
            let before = answered.before.iter().map(|one| one.text.clone());
            show_handed(out, &before.collect::<Vec<_>>())?;
            way_in.handed_over(&self.thread, &answered.before).await?;
        }
        Ok(())
    }

    /// `answered` was shown: what the turn held in its words (a relay to
    /// the terminal) never shows under [`WHILE_AWAY`], and its harness
    /// keeps it no longer.
    async fn seen(&self, answered: &Answered) -> anyhow::Result<()> {
        if let Way::Here { way_in, held, .. } = &self.way {
            held.seen(&self.thread, &answered.text)?;
            way_in.handed_over(&self.thread, &answered.kept).await?;
        }
        Ok(())
    }

    /// Whether this chat's calls are replaced by the finished answer
    /// ([`link_connection_contract::policy::Activity::Replace`]), as the
    /// `link` connection's specification says; a chat with an agent
    /// elsewhere says nothing of it here.
    fn replaces_calls(&self) -> bool {
        use link_connection_contract::policy::Activity;
        match &self.way {
            Way::Here { way_in, .. } => {
                way_in
                    .endpoint()
                    .spec
                    .as_ref()
                    .and_then(|spec| spec.activity)
                    == Some(Activity::Replace)
            }
            _ => false,
        }
    }

    /// What `line` answers, if it's the code of a question asked on this
    /// chat ([`link_connection_contract::questions::caught`]).
    fn answers(&self, line: &str) -> Option<link_connection_contract::questions::Heard> {
        let Way::Here { way_in, .. } = &self.way else {
            return None;
        };
        use link_connection_contract::questions::{Heard, caught, or_said};
        if let Err(err) = self.owners_answer(line) {
            return Some(Heard::Said(format!("{err:#}")));
        }
        or_said(caught(way_in.endpoint(), &self.thread, line))
    }

    /// The questions kept for this chat by the agent's bridge while its
    /// turn runs ([`crate::bridge`]'s asking), no longer kept.
    fn questions(&self) -> Vec<String> {
        let Way::Here { held, .. } = &self.way else {
            return Vec::new();
        };
        held.take(&self.thread).unwrap_or_else(|err| {
            link_format::daemon::warn!("reading the questions kept for a chat: {err:#}");
            Vec::new()
        })
    }

    /// [`Self::live`], of one message, whose owner may not read what comes:
    /// only where nothing but this chat shows its questions.
    fn waited_on(&self) -> Option<link_interactions::presence::Presence> {
        is_webhooks(&self.thread).then(|| self.live()).flatten()
    }

    /// Says that its owner reads this chat, for as long as it's held. An
    /// agent's tool isn't its owner.
    fn live(&self) -> Option<link_interactions::presence::Presence> {
        match &self.way {
            Way::Here { way_in, .. } if !link_sandbox_contract::run_by_an_agents_tool() => {
                way_in.read_live(&self.thread)
            }
            _ => None,
        }
    }

    /// The agent it's with, or the team.
    fn with_whom(&self) -> &str {
        match &self.way {
            Way::Here { way_in, .. } => &way_in.endpoint().agent,
            Way::Hosted { agent, .. } => &agent.name,
            Way::HostedTeam { team, .. } => team,
        }
    }
}

/// What the person at a chat sees of a message they sent into the turn
/// under way.
pub const JOINS: &str = "Added to what it's doing now.";

/// What the person at a chat sees before an answer nobody waited for.
pub const WHILE_AWAY: &str = "While you were away:";

/// The answers nobody waited for, `handed`, under [`WHILE_AWAY`], so the
/// person at a chat tells them from the answer to what they sent: nothing
/// when there are none.
fn show_handed(out: &mut dyn Screen, handed: &[String]) -> std::io::Result<()> {
    if !handed.is_empty() {
        writeln!(out, "{WHILE_AWAY}")?;
    }
    show_come(out, handed)
}

/// The answers `handed` that came in an open chat: its owner is there.
fn show_come(out: &mut dyn Screen, handed: &[String]) -> std::io::Result<()> {
    for answer in handed {
        writeln!(out, "{}\n", printable(answer))?;
    }
    Ok(())
}

/// Says why the answers nobody waited for couldn't be asked for, unless
/// `said` last: a harness that's down is asked again every moment.
pub(crate) fn say_unasked(
    out: &mut dyn Write,
    err: &anyhow::Error,
    said: &mut Option<String>,
) -> std::io::Result<()> {
    let why = printable(&format!("{err:#}"));
    if said.as_ref() != Some(&why) {
        writeln!(
            out,
            "Any answers that came while you were away are kept, and couldn't be shown: {why}"
        )?;
        *said = Some(why);
    }
    Ok(())
}

/// One message, for a script: `text` sent in `chat`, its answer written
/// to `out` as it comes (none: only returned), after the answers nobody
/// waited for under [`WHILE_AWAY`], until it ends or `stop` says to
/// ([`Chat::turn_answering`]). An
/// empty answer is the caller's to refuse, and what a stop did is its to
/// say (the inner error). Beside the answer, what of those
/// is still to show: the caller lets it go once it has ([`Chat::shown`]).
pub async fn once(
    chat: &Chat,
    text: &str,
    out: Option<&mut dyn Screen>,
    stop: &mut tokio::sync::mpsc::Receiver<()>,
) -> anyhow::Result<Result<(Chatted, Handed), String>> {
    let mut handed = chat.handed().await?;
    let held = handed.answers.clone();
    let mut unshown = Unshown;
    let sink: &mut dyn Screen = &mut unshown;
    let out = match out {
        Some(out) => {
            show_handed(out, &held)?;
            chat.shown(std::mem::take(&mut handed)).await?;
            out
        }
        None => sink,
    };
    let _waited_on = chat.waited_on();
    // The turn may take its thread's answers itself.
    handed.locks.clear();
    let answer = match chat.turn_answering(text, out, stop, None).await? {
        Said::Answered(answer) => answer,
        Said::Stopped(told) => return Ok(Err(told)),
        // Nothing is typed meanwhile, so no command ends it.
        Said::Commanded => String::new(),
    };
    let chatted = Chatted {
        chat: chat.thread.clone(),
        message: None,
        answer,
        held,
    };
    Ok(Ok((chatted, handed)))
}

/// `text` as a terminal may show it: each line without control
/// characters (an escape that would move the cursor, set the title or
/// the clipboard), its line breaks and tabs kept.
pub fn printable(text: &str) -> String {
    link_format::clean_lines(text)
}

/// The calls of `so_far` that `out` shows: none where they're replaced
/// (`replaced`) and `out` can't take a line back, so a script reads the
/// answer alone.
fn shown_calls<'a>(
    replaced: bool,
    out: &dyn Screen,
    so_far: &'a link_connection_contract::Progress,
) -> &'a [String] {
    match replaced && !out.takes_back() {
        true => &[],
        false => &so_far.calls,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_answers_are_taken_by_their_thread_once() {
        let dir = link_test_kit::TempDir::new("chat-held");
        let held = Held::at(&dir.join("link/held.jsonl"));
        assert!(held.take("chat:mainmainmain").unwrap().is_empty());
        held.keep("chat:mainmainmain", "Stretch!").unwrap();
        held.keep("chat:qaqaqaqaqaqa", "Other.").unwrap();
        held.keep("chat:mainmainmain", "Again.").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("link/held.jsonl"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o077, 0, "{mode:o}");
        }
        assert_eq!(
            held.take("chat:mainmainmain").unwrap(),
            ["Stretch!", "Again."]
        );
        assert!(held.take("chat:mainmainmain").unwrap().is_empty());
        assert_eq!(held.take("chat:qaqaqaqaqaqa").unwrap(), ["Other."]);
        assert!(!dir.join("link/held.jsonl").exists());
    }

    #[test]
    fn answers_nobody_waited_for_show_under_their_heading() {
        let mut out = Vec::new();
        show_handed(&mut out, &[]).unwrap();
        assert!(out.is_empty());
        show_handed(&mut out, &["Stretch!".into(), "Done: test-bg".into()]).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            format!("{WHILE_AWAY}\nStretch!\n\nDone: test-bg\n\n")
        );
    }

    #[test]
    fn an_answer_shows_without_escapes() {
        assert_eq!(printable("a\x1b]52;c;x\x07b\n\tnext"), "a]52;c;xb\n\tnext");
        let mut out = Vec::new();
        let mut shown = out.answer();
        out.show(&shown.grow(&[], "I see ")).unwrap();
        out.show(&shown.grow(&[], "I see you")).unwrap();
        out.show(&shown.end(Some("I see you"))).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "I see you\n");
    }
}
