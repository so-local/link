mod given_up;
use super::*;
use anyhow::Context;
pub use given_up::{GivenUp, WayInAction, give_up, shortened};

mod held;
mod lines;

pub use held::{Gave, HeldFirst, Older, ask_held, held_first, kept_words};
pub use lines::shown;

/// Sends `text`, the owner's new message on `thread`, to the harness's
/// endpoint, streamed: `progress` holds the answer so far while it's
/// written (a connection shows it), and the whole answer is returned. Only
/// the new message is sent: remembering the thread is the harness's.
/// With [`Bridge::proof`], only to a connection that proved it's the
/// harness ([`send`]).
pub async fn ask(
    bridge: &Bridge,
    thread: &str,
    text: &str,
    progress: &tokio::sync::watch::Sender<Progress>,
) -> anyhow::Result<String> {
    match ask_for(bridge, thread, text, progress).await? {
        Asked::Answer(answer) => Ok(answer),
        // Its chat is shown it once, as the other message's.
        Asked::Steered | Asked::Along(_) => Ok(String::new()),
    }
}

/// The most characters a sender's name ([`crate::acp::Said::from_name`]) keeps.
pub const NAME_MAX: usize = 64;

/// A connection's name, as `lnk agent connect <connection>` takes it and its
/// module is `lnk-<name>`: lowercase letters, digits and `-`, starting
/// with a letter, at most 32. Any connection's, Link's or another's.
pub use link_agent_identity::access::is_name;

/// The prefix of the variables connection `name`'s `connect` reads its
/// secrets from: `LNK_<NAME>_`, `-` as `_` (`LNK_TELEGRAM_`).
pub fn env_prefix(name: &str) -> String {
    format!("LNK_{}_", name.to_ascii_uppercase().replace('-', "_"))
}

/// Whether `from` names a sender a message may be from: `schedule:`,
/// `task:`, `agent:` or `run:` (a background command of the agent's,
/// telling it how it ended), then an ID; a connection's user,
/// `member:<connection>:<user id>` ([`crate::access::ChatMember`]); or
/// `webhook:` then the name of one of the agent's webhooks (`lnk agent
/// webhook`), a stranger's post.
pub use link_agent_identity::access::is_from;

/// `name` as a [`crate::acp::Said::from_name`]: made safe to show ([`crate::clean`]:
/// no control character, nothing invisible or turning text around), cut
/// to [`NAME_MAX`] characters, and each byte a header can't hold (and
/// `%`) written `%XX`, so any name in any script is sent as it is.
pub fn name_header(name: &str) -> String {
    let name: String = link_format::clean(name).chars().take(NAME_MAX).collect();
    let mut header = String::with_capacity(name.len());
    for byte in name.trim().bytes() {
        match byte {
            b' '..=b'~' if byte != b'%' => header.push(byte as char),
            _ => header.push_str(&format!("%{byte:02X}")),
        }
    }
    header
}

/// The name a [`crate::acp::Said::from_name`] holds: none for one that isn't
/// [`name_header`]'s writing (a byte it would have escaped, a `%` not
/// followed by two hex digits, bytes that aren't UTF-8), that isn't safe
/// to show as it is ([`crate::clean`]), or is empty or longer than
/// [`NAME_MAX`].
pub fn name_of(header: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(header.len());
    let mut rest = header.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        match byte {
            b'%' => {
                let hex = std::str::from_utf8(after.get(..2)?).ok()?;
                bytes.push(u8::from_str_radix(hex, 16).ok()?);
                rest = &after[2..];
            }
            b' '..=b'~' => {
                bytes.push(byte);
                rest = after;
            }
            _ => return None,
        }
    }
    let name = String::from_utf8(bytes).ok()?;
    is_person_name(&name).then_some(name)
}

/// Whether `name` may be a person's name on their connection
/// ([`crate::acp::Said::from_name`]): 1 to [`NAME_MAX`] characters, nothing a
/// terminal or the model would read as more than text, nothing around
/// it.
pub fn is_person_name(name: &str) -> bool {
    let chars = name.chars().count();
    chars > 0 && chars <= NAME_MAX && link_format::clean(name) == name && name.trim() == name
}

/// Whether `name` may ride beside a message from `from`
/// ([`crate::acp::Said::from_name`]): a person's name on their connection
/// ([`is_person_name`]) beside a chat member's message
/// ([`crate::access::ChatMember`]), or a teammate's name as its team
/// names it ([`is_name`]), the name a reply to it is addressed to, beside
/// a message from `agent:<its ID>`. Any other sender carries no name.
pub fn is_sender_name(from: &str, name: &str) -> bool {
    if from.parse::<crate::access::ChatMember>().is_ok() {
        return is_person_name(name);
    }
    matches!(from.split_once(':'), Some(("agent", _))) && is_name(name)
}

/// Whether `name` could be a model's name ([`crate::acp::Said::model`]),
/// or an alias for one: 1 to 128 letters, digits and `-._:/@`, as
/// providers name theirs (`claude-opus-5-6`, `qwen3:8b`,
/// `anthropic/claude-haiku-5-5`).
pub fn is_model_name(name: &str) -> bool {
    (1..=128).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-._:/@".contains(c))
}

/// Who a message is from when it isn't the owner ([`crate::acp::Said::from`]), the
/// name they go by when their connection gives one, or a teammate's
/// name on its team ([`crate::acp::Said::from_name`], [`is_sender_name`]),
/// and how many messages led to it ([`crate::acp::Said::hops`]).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Speaker<'a> {
    pub from: &'a str,
    pub name: Option<&'a str>,
    pub hops: u32,
}

/// A message for the agent from someone who isn't its owner, handed to
/// its bridge's way in ([`way_in`]) as a bridge's call's action
/// ([`crate::bridge`], [`fire`]): proved as the agent's whose scheduler or
/// tool hands it, and answered with one line ([`Fired`]) once the answer
/// went where it goes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Firing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<link_interactions_contract::TransportEventId>,
    /// Exact scheduled occurrence, preserved through delivery retries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrence: Option<link_interactions_contract::ScheduledOccurrence>,
    /// A subagent's (`thread` `task-<id>`): the conversation that started
    /// it, as its scheduler keeps it ([`crate::acp::Said::parent`]). A
    /// harness hosting its work in a store of its own records it as the
    /// subagent's lineage before taking the message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The conversation it's in (`telegram:42`, `task-<id>`).
    pub thread: String,
    /// Who it's from ([`crate::acp::Said::from`]).
    pub from: String,
    pub text: String,
    /// Where the answer goes.
    pub answer: AnswerTo,
    /// How many messages led to it ([`crate::acp::Said::hops`]).
    #[serde(default)]
    pub hops: u32,
    /// The tools its conversation may use from now on ([`crate::acp::Said::tools`]):
    /// a subagent's, its parent's or fewer. None: it keeps what it has.
    /// Refused for a harness that doesn't keep a conversation's tools.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
    /// The most its message stands ([`crate::acp::Said::standing`]): the
    /// standing of the conversation that made its schedule or subagent,
    /// which the scheduler records, or its sender's own. Every firing has
    /// one, so none fires as more than the conversation that made it.
    pub standing: link_agent_identity::access::Standing,
    /// The model its conversation runs on from now on
    /// ([`crate::acp::Said::model`]): a subagent's, as it was started
    /// with, a model or an alias. None: it keeps its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The number it was made under, its agent's
    /// ([`crate::acp::Said::number`]). Another agent's message says none:
    /// the way in gives it one of its own agent's as it takes it.
    #[serde(default, skip_serializing_if = "crate::acp::is_unnumbered")]
    pub number: link_interactions::stops::Number,
    /// The call that made its job ([`crate::acp::Said::made`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<crate::acp::Made>,
}

impl Firing {
    /// Whether anyone but the owner writes where this is said, as `shares`
    /// tells of a conversation. A schedule's own, or a subagent's, answers
    /// the one that set it off: others who write there may have worded it.
    pub fn shared(&self, shares: impl Fn(&str) -> bool) -> bool {
        let answered = match &self.answer {
            AnswerTo::Thread(thread) | AnswerTo::OwnerThread(thread) => Some(thread),
            AnswerTo::Chat | AnswerTo::Connection(_) | AnswerTo::Nowhere => None,
        };
        [Some(&self.thread), self.parent.as_ref(), answered]
            .into_iter()
            .flatten()
            .any(|thread| shares(thread))
    }

    /// It, numbered as the way in that reaches its harness by `bridge`
    /// takes it. A subagent's and a schedule's say their number, and so does
    /// whatever a call of this agent's own caused, once it has one. Any
    /// other is as new as it comes: a teammate's, a webhook's.
    pub fn numbered(self, bridge: &Bridge) -> Self {
        let says_its = ["task:", "schedule:"]
            .iter()
            .any(|own| self.from.starts_with(own));
        if says_its || self.number != Default::default() {
            return self;
        }
        // One that can't be read is said on the log.
        let number = super::work::number(bridge).unwrap_or_default();
        Firing { number, ..self }
    }

    /// It, as another agent's: with none of what only this agent's own
    /// tools say of their work, a number of its stops among it. One of
    /// another owner's (not `same_owner`) never says it's this one's word.
    pub fn of_another(self, same_owner: bool) -> Self {
        use link_agent_identity::access::Standing;
        let most = match same_owner {
            true => Standing::Owner,
            false => Standing::Member,
        };
        Firing {
            standing: self.standing.at_most(most),
            number: Default::default(),
            made: None,
            ..self
        }
    }
}

/// The number of the turn a tool call was made in, as its `_meta` says
/// ([`link_agent_identity::access::NUMBER_META`]): none said, the lowest.
/// Refused when what it says is no number.
pub fn number_of(meta: &serde_json::Value) -> anyhow::Result<link_interactions::stops::Number> {
    use link_agent_identity::access::NUMBER_META;
    match meta.get(NUMBER_META) {
        None | Some(serde_json::Value::Null) => Ok(Default::default()),
        Some(said) => serde_json::from_value(said.clone())
            .with_context(|| format!("this call's number ({NUMBER_META}) isn't one")),
    }
}

/// For a test: a firing with nothing said, standing as a stranger, the
/// least. No program builds one this way: a firing says its standing.
#[cfg(any(test, feature = "test-support"))]
impl Default for Firing {
    fn default() -> Self {
        Firing {
            delivery: None,
            occurrence: None,
            parent: None,
            thread: String::new(),
            from: String::new(),
            text: String::new(),
            answer: AnswerTo::default(),
            hops: 0,
            tools: None,
            standing: link_agent_identity::access::Standing::Stranger,
            model: None,
            number: Default::default(),
            made: None,
        }
    }
}

/// Where an answer nobody waits for goes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnswerTo {
    /// The chat its thread is (`telegram:42`: Telegram chat 42).
    #[default]
    Chat,
    /// Deliver directly to this owner chat while work retains its own conversation.
    OwnerThread(String),
    /// Another conversation of the agent's, as a message from the same
    /// sender: a subagent's answer to its parent's.
    Thread(String),
    /// The owner's direct chat on a connected service, or the CLI inbox.
    Connection(String),
    /// Nowhere: it's kept in its conversation only.
    Nowhere,
}

/// What a bridge's way in answers a [`Firing`] with, once it went where
/// it goes; the error envelope ([`crate::bridge::Failure`]) when it
/// didn't.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Fired {
    /// The agent's answer, as it went.
    pub answer: String,
    /// Why it started no turn ([`crate::acp::Said::not_started`]), from a
    /// harness that says so: there's no answer then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_started: Option<crate::acp::NotStarted>,
    /// Whether its turn was stopped before it finished: the answer is as far
    /// as it got.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stopped: bool,
    /// Whether its harness had it before and answers nothing now: what came
    /// of it then is how it ended.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeated: bool,
}

impl Outcome {
    fn of(asked: Asked) -> Self {
        Self {
            asked,
            receipts: Vec::new(),
            own: None,
            for_chat: false,
            not_started: None,
            stopped: false,
            repeated: false,
        }
    }
}

/// Hands `firing` to the way in at `socket` as `agent`'s, proved
/// ([`crate::bridge`]), and waits for its answer, once it went where it
/// goes: an error when it didn't, the way in's [`crate::bridge::Failure`]
/// when it said why, so a refusal ([`crate::bridge::Why::Refused`]) is
/// told from a failure worth trying again.
pub fn fire(
    socket: &std::path::Path,
    agent: &crate::bridge::Binding,
    firing: &Firing,
) -> anyhow::Result<Fired> {
    crate::bridge::call_at(socket, agent, firing, 16 << 20).map_err(|err| {
        match err.downcast::<crate::bridge::Failure>() {
            // The way in took it, and says why it didn't go.
            Ok(failure) => anyhow::Error::new(failure),
            Err(err) => err.context("handing the message to the agent's bridge"),
        }
    })
}

/// Whether [`fire`] failed with `err` as nothing listens at the way in: its
/// agent isn't running, and nobody had the message.
pub fn unanswered(err: &anyhow::Error) -> bool {
    use std::io::ErrorKind::{ConnectionRefused, NotFound};
    err.chain()
        .filter_map(|cause| cause.downcast_ref::<std::io::Error>())
        .any(|err| matches!(err.kind(), ConnectionRefused | NotFound))
}

/// The conversation of an agent's with teammate `agent` (its ID), where
/// that teammate's messages land: `agent-<id>`.
pub fn teammates_thread(agent: &str) -> String {
    format!("agent-{agent}")
}

/// The conversation of an agent's with its team `team` (the team's ID),
/// where a message to the whole team lands: `team-<id>`.
pub fn teams_thread(team: &str) -> String {
    format!("team-{team}")
}

/// Where agent `agent`'s bridge listens for messages from others: a
/// Unix socket in its folder of the runtime folder
/// (`<runtime>/lnk/agent/running/<agent>/way-in.sock`), which no sandbox
/// is granted and only the user reaches.
pub fn way_in(agent: &str) -> std::path::PathBuf {
    link_files::layout::Runtime::AgentRunning
        .path()
        .join(agent)
        .join("way-in.sock")
}

pub use link_harness_wire::message::Asked;

/// [`ask`], telling an answer from a message that joined a running
/// turn.
pub async fn ask_for(
    bridge: &Bridge,
    thread: &str,
    text: &str,
    progress: &tokio::sync::watch::Sender<Progress>,
) -> anyhow::Result<Asked> {
    ask_from(bridge, thread, text, None, progress).await
}

/// [`ask_for`], the message from `from` ([`Speaker`]) when it isn't the
/// owner's.
pub async fn ask_from(
    bridge: &Bridge,
    thread: &str,
    text: &str,
    from: Option<Speaker<'_>>,
    progress: &tokio::sync::watch::Sender<Progress>,
) -> anyhow::Result<Asked> {
    ask_with(bridge, thread, text, from, None, progress).await
}

/// [`ask_from`], narrowing the conversation to `tools`
/// ([`crate::acp::Said::tools`]) when some are given: only for a harness whose
/// contract says it keeps them.
pub async fn ask_with(
    bridge: &Bridge,
    thread: &str,
    text: &str,
    from: Option<Speaker<'_>>,
    tools: Option<&[String]>,
    progress: &tokio::sync::watch::Sender<Progress>,
) -> anyhow::Result<Asked> {
    ask_accepted(bridge, thread, text, from, tools, None)
        .await?
        .answer(progress)
        .await
}

/// [`ask_with`] up to the moment the endpoint has taken the message: its
/// answer's headers came back a success. Its answer, still to come, is
/// read with [`Accepted::answer`]. A refusal (a status that isn't a
/// success), or an endpoint that can't be reached, is an error here,
/// before anything was taken. For a caller that answers its own sender
/// once the agent has a message, not once its turn is done (a webhook's
/// post). `model`, the model its conversation runs on from now on: a
/// subagent's ([`Firing::model`]).
pub async fn ask_accepted(
    bridge: &Bridge,
    thread: &str,
    text: &str,
    from: Option<Speaker<'_>>,
    tools: Option<&[String]>,
    model: Option<&str>,
) -> anyhow::Result<Accepted> {
    accepted(
        bridge,
        thread,
        text,
        &[],
        Sent {
            from,
            tools,
            model,
            ..Default::default()
        },
    )
    .await
}

/// Asks `firing`, a message nobody typed, with all it brings, from teammate
/// `name` when it's one's. `shared`: whether anyone but the owner writes in
/// its conversation, or in the one that set it off ([`Bridge::shares`]).
pub async fn ask_occurrence(
    bridge: &Bridge,
    firing: &Firing,
    name: Option<&str>,
    shared: bool,
) -> anyhow::Result<Accepted> {
    handed(
        bridge,
        &firing.thread,
        &firing.text,
        &[],
        Sent {
            from: Some(Speaker {
                from: &firing.from,
                name,
                hops: firing.hops,
            }),
            tools: firing.tools.as_deref(),
            model: firing.model.as_deref(),
            standing: Some(firing.standing),
            occurrence: firing.occurrence.as_ref(),
            parent: firing.parent.as_deref(),
            delivery: firing.delivery.as_ref(),
            receipts: true,
            number: firing.number,
            made: firing.made.as_ref(),
            busy: None,
            shared,
        },
        &[],
    )
    .await
}

/// [`ask_accepted`], the message's `text` with `parts`, its images and
/// documents ([`ask_holding`]), as a prompt on the harness's ACP.
pub(super) async fn accepted(
    bridge: &Bridge,
    thread: &str,
    text: &str,
    parts: &[Part],
    mut sent: Sent<'_>,
) -> anyhow::Result<Accepted> {
    let owner = sent.from.is_none();
    // The number it was received under, or one from now where nothing took
    // it.
    let command = (owner && parts.is_empty()).then_some(text);
    let turn = super::threads::Turn::current();
    if turn.is_queued() {
        sent.busy = Some(link_agent_state_protocol::steering::Busy::Queue);
    }
    let received = turn.received();
    let received = received.or_now(bridge, thread, command);
    sent.number = received.number.unwrap_or_default();
    if received.is_command() {
        turn.doing()?;
    }
    match super::work::come(bridge, thread, &received).await {
        None => {}
        Some(super::work::Came::Said(said)) => return Ok(Accepted::said(said)),
        Some(super::work::Came::Ask(ask)) => {
            sent.busy = ask.busy;
            let asked = handed(bridge, &ask.thread, &ask.text, &[], sent, &[]);
            let mut accepted = asked.await?;
            accepted.above = ask.above;
            return Ok(accepted);
        }
        Some(super::work::Came::GoesOn(said, threads)) => {
            let mut accepted = Accepted::said(String::new());
            accepted.above = Some(said);
            accepted.then = Some(GoingOn {
                bridge: link_secretive::Duplicate::duplicate(bridge),
                threads: threads.into(),
                number: sent.number,
            });
            return Ok(accepted);
        }
    }
    // The owner's reply with a question's code answers it, on a chat it
    // was asked on, and never reaches the agent.
    if owner
        && parts.is_empty()
        && let Some(heard) =
            super::questions::or_said(super::questions::caught(bridge, thread, text))
    {
        return Ok(Accepted::said(heard.told().into()));
    }
    // The owner addressing one of its agent's teams, `@<team>` or
    // `@<team>/<member>`: through the owner's team chat, never this
    // agent's own turn.
    if owner
        && parts.is_empty()
        && !bridge.identity.teams.is_empty()
        && let Some(said) = super::addressing::said(text).await
    {
        return Ok(Accepted::said(said));
    }
    let late = turn.came_late().map(|late| format!("{late}\n\n{text}"));
    handed(
        bridge,
        thread,
        late.as_deref().unwrap_or(text),
        parts,
        sent,
        &[],
    )
    .await
}

/// [`accepted`], of a message that's the harness's to answer, which holds
/// what's kept in `with` too.
async fn handed(
    bridge: &Bridge,
    thread: &str,
    text: &str,
    parts: &[Part],
    sent: Sent<'_>,
    with: &[super::waiting::Place],
) -> anyhow::Result<Accepted> {
    let owner = sent.from.is_none();
    started(bridge).await;
    held::after_older(bridge, thread, &sent).await?;
    anyhow::ensure!(
        parts.is_empty() || bridge.parts,
        "the agent reads text only"
    );
    // While a turn a person started on a chat is under way, the owner's
    // or a member's, its questions are asked on that connection.
    let person = owner
        || sent
            .from
            .is_some_and(|from| from.from.parse::<crate::access::ChatMember>().is_ok());
    let turn = (person && bridge.chains != super::Chains::Nowhere)
        .then(|| super::questions::turn(&bridge.agent, thread))
        .flatten();
    // A person spoke: the agents' chain in this conversation starts again.
    if person && !bridge.identity.agent.is_empty() {
        let ended = bridge.chains.kept().and_then(|kept| match kept {
            Some(chains) => chains.person_spoke(&bridge.identity.agent, thread),
            None => Ok(()),
        });
        if let Err(err) = ended {
            link_format::daemon::warn!("ending a conversation's chain: {err:#}");
        }
    }
    super::work::ready(bridge, thread).await?;
    // What waited while this was held goes first.
    let ahead = match owner {
        true => super::work::waiting::ahead(bridge, thread),
        false => None,
    };
    // What a resume lets go on may have gone with a message meanwhile.
    if ahead.is_none() && text.is_empty() && parts.is_empty() {
        return Ok(Accepted::said(String::new()));
    }
    let mut before = match &ahead {
        Some(waited) => waited.begin()?,
        None => Vec::new(),
    };
    for place in with {
        place.begin()?;
    }
    before.extend_from_slice(with);
    let own = super::threads::Turn::current().hands();
    let own = own.filter(|_| !text.is_empty() || !parts.is_empty());
    let all = ahead.as_ref().map(|waited| waited.before(text, parts));
    let (text, parts) = match &all {
        Some((text, parts)) => (&**text, &**parts),
        None => (text, parts),
    };
    let again = person.then(|| {
        super::work::waiting::Message::of(thread, text, parts, &sent, before.clone(), own)
    });
    let went = ahead.as_ref().map(|waited| waited.handed());
    let asked = acp::client::asked(bridge, thread, text, parts, sent, went.unwrap_or_default());
    let taking = asked.await?;
    // This turn's message stands for them all from here on.
    if taking.not_started.is_none() {
        before.iter().for_each(super::waiting::Place::over);
    }
    Ok(Accepted {
        taken: Taken::Taking(Box::new(Handed {
            taking,
            again,
            bridge: link_secretive::Duplicate::duplicate(bridge),
            _turn: turn,
        })),
        above: None,
        then: None,
    })
}

/// A message the harness has taken ([`ask_accepted`]), its answer still
/// to read; or the owner's answer to a question, which it never saw.
pub struct Accepted {
    taken: Taken,
    /// What the owner is told above the answer.
    above: Option<String>,
    /// What's handed over after it, whose answers go below.
    then: Option<GoingOn>,
}

/// The conversations whose kept messages a resume lets go on, one after
/// another, each handed over as the answer before it is in.
struct GoingOn {
    bridge: Bridge,
    threads: std::collections::VecDeque<String>,
    /// The resume's number.
    number: link_interactions::stops::Number,
}

impl GoingOn {
    /// What the next one's kept messages were handed over as, or why they
    /// weren't, where they wait on: none when all are.
    async fn next(&mut self) -> Option<Accepted> {
        let thread = self.threads.pop_front()?;
        let sent = Sent {
            number: self.number,
            shared: self.bridge.shares(&thread),
            ..Sent::default()
        };
        let handed = Box::pin(handed(&self.bridge, &thread, "", &[], sent, &[])).await;
        Some(handed.unwrap_or_else(|err| {
            Accepted::said(match super::work::waiting::waits(&self.bridge, &thread) {
                true => format!(
                    "What waited there still waits, and goes with your next message: {err:#}"
                ),
                false => format!("What waited there was sent, and no answer came: {err:#}"),
            })
        }))
    }
}

enum Taken {
    Taking(Box<Handed>),
    Answered(String),
}

impl Taken {
    /// Its answer, read to its end.
    async fn outcome(
        self,
        progress: &tokio::sync::watch::Sender<Progress>,
    ) -> anyhow::Result<Outcome> {
        let mut taken = self;
        loop {
            let Handed {
                taking,
                bridge,
                again,
                _turn,
            } = match taken {
                Taken::Answered(said) => return Ok(Outcome::of(Asked::Answer(said))),
                Taken::Taking(handed) => *handed,
            };
            let outcome = answered(taking, progress).await?;
            let (Some(why), Some(message)) = (&outcome.not_started, again) else {
                return Ok(outcome);
            };
            use super::work::waiting::{Becomes, becomes};
            let turn = super::threads::Turn::current();
            match becomes(&bridge, &message, why.clone())? {
                Becomes::Said(said) => {
                    message
                        .before()
                        .iter()
                        .for_each(super::waiting::Place::over);
                    return Ok(Outcome::of(Asked::Answer(said)));
                }
                Becomes::Waits(said) => {
                    turn.waits(message.waits(), message.is_own());
                    return Ok(Outcome::of(Asked::Answer(said)));
                }
                // Handed over once more, when its deletion is done.
                Becomes::Again => {
                    message.back();
                    if message.is_own() {
                        turn.back();
                    }
                    let handed = handed(
                        &bridge,
                        &message.thread,
                        &message.text,
                        &message.parts,
                        message.sent(),
                        message.before(),
                    );
                    taken = Box::pin(handed).await?.taken;
                }
            }
        }
    }
}

/// A message the harness has, and what hands it over again.
struct Handed {
    taking: acp::client::Taking,
    bridge: Bridge,
    /// The message, when a person sent it.
    again: Option<super::work::waiting::Message>,
    _turn: Option<link_interactions::presence::Presence>,
}

impl Accepted {
    fn said(said: String) -> Self {
        Self {
            taken: Taken::Answered(said),
            above: None,
            then: None,
        }
    }

    /// Its answer, read to its end, each piece told `progress` as it
    /// comes: whole, or that it joined a turn already running.
    pub async fn answer(
        self,
        progress: &tokio::sync::watch::Sender<Progress>,
    ) -> anyhow::Result<Asked> {
        self.answer_received(progress)
            .await
            .map(|ending| ending.asked)
    }

    /// A host-kept response is acknowledged only after its destination accepted delivery.
    pub async fn answer_received(
        self,
        progress: &tokio::sync::watch::Sender<Progress>,
    ) -> anyhow::Result<Outcome> {
        let Self { taken, above, then } = self;
        let Some(mut then) = then else {
            return Ok(taken.outcome(progress).await?.below(above));
        };
        let alone = then.threads.len() == 1;
        let mut said = above;
        while let Some(accepted) = then.next().await {
            let outcome = match accepted.taken.outcome(progress).await {
                Err(err) if !alone => Outcome::of(Asked::Answer(format!("{err:#}"))),
                outcome => outcome?,
            };
            if let Asked::Answer(all) = outcome.below(said.take()).asked {
                said = Some(all);
            }
        }
        Ok(Outcome::of(Asked::Answer(said.unwrap_or_default())))
    }

    /// Why it started no turn, where its harness said so at once.
    pub fn not_started(&self) -> Option<&crate::acp::NotStarted> {
        match &self.taken {
            Taken::Taking(handed) => handed.taking.not_started.as_ref(),
            Taken::Answered(_) => None,
        }
    }
}

/// What came of a message the harness took.
pub struct Outcome {
    pub asked: Asked,
    /// What to say its answer went by, from a harness that keeps it until
    /// then: one for each answer in it.
    pub receipts: Vec<String>,
    /// Whether it also answers what a person said in the conversation's
    /// chat ([`Said::for_chat`](crate::acp::Said::for_chat)).
    pub for_chat: bool,
    /// What of it the conversation's chat isn't shown yet, where that's
    /// less than all of it ([`Said::own`](crate::acp::Said::own)).
    pub own: Option<String>,
    /// Why it started no turn, from a harness that says so.
    pub not_started: Option<crate::acp::NotStarted>,
    /// Whether its turn was stopped, so its answer is as far as it got.
    pub stopped: bool,
    /// Whether its harness had it before, and answers nothing now.
    pub repeated: bool,
}

impl Outcome {
    /// It, with what the owner is told `above` it.
    fn below(mut self, above: Option<String>) -> Self {
        if let Some(above) = above {
            self.asked = Asked::Answer(match self.asked {
                Asked::Answer(answer) | Asked::Along(answer) if !answer.is_empty() => {
                    format!("{above}\n\n{answer}")
                }
                _ => above,
            });
        }
        self
    }
}

/// A message's answer on ACP, each piece told `progress` as it comes. It's
/// waited for until the turn ends, however long it's quiet: its
/// connection ends once the harness is gone or stuck.
async fn answered(
    mut taking: acp::client::Taking,
    progress: &tokio::sync::watch::Sender<Progress>,
) -> anyhow::Result<Outcome> {
    let (mut answer, mut called) = (String::new(), Vec::new());
    // Where the text ended at its last call.
    let mut at = 0;
    let look = taking.look.clone();
    while let Some(streamed) = taking.streamed.recv().await {
        match streamed {
            acp::client::Streamed::Moved => {}
            acp::client::Streamed::TooLong => {
                anyhow::bail!("the agent's answer is over {} MB", MAX_WHOLE >> 20)
            }
            acp::client::Streamed::Called(tool) => {
                let line = lines::line(&tool, &look);
                called.push(tool);
                at = answer.len();
                progress.send_modify(|so_far| so_far.calls.push(line));
            }
            acp::client::Streamed::Piece(piece) => {
                answer.push_str(&piece);
                progress.send_modify(|so_far| so_far.text.push_str(&piece));
            }
        }
    }
    let ended = taking
        .ended
        .await
        .map_err(|_| anyhow::anyhow!("the agent's connection ended before its answer"))?;
    let kept = |answer: String| match taking.keep {
        true => lines::kept(&called, &answer, &look),
        false => answer,
    };
    let ended = match ended {
        Ok(ended) => ended,
        Err(mut err) => {
            if let Some(refused) = err.downcast_mut::<acp::Answered>()
                && let Some(failed) = &refused.failed
                && failed.answered
                && let Some(answer) = failed.refusal.answer_in(&answer, at)
            {
                refused.answer = Some(kept(answer.to_string()));
            }
            return Err(err);
        }
    };
    Ok(Outcome {
        asked: match ended.along {
            Some(text) => Asked::Along(text),
            _ if ended.steered => Asked::Steered,
            _ => Asked::Answer(kept(answer)),
        },
        receipts: ended.receipts,
        for_chat: ended.for_chat,
        not_started: ended.not_started,
        stopped: ended.stopped,
        repeated: ended.repeated,
        own: ended.own,
    })
}

/// What a bridge `POST`s to [`crate::acp::RECOVER`], or asks as
/// [`crate::acp::RECOVER`].
#[derive(
    Clone, Debug, Default, PartialEq, Serialize, Deserialize, agent_client_protocol::JsonRpcRequest,
)]
#[request(method = "_link/recover", response = crate::acp::RecoveredAnswers)]
pub struct Recover {
    /// Each answer kept, with its `id`, until it's said done.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub two_phase: bool,
    /// The answers that went where they go, by `id`: forgotten.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub done: Vec<String>,
}

/// An answer of a turn finished after a crash: nobody waited for it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Recovered {
    /// Its conversation (`telegram:42`).
    pub thread: String,
    pub text: String,
    /// What to say it went by ([`Recover::done`]), when it was asked for
    /// with [`Recover::two_phase`]; none, it was handed over once, from
    /// a harness that keeps nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// It read what a person said in the conversation's chat, which is
    /// shown it wherever else it goes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub for_chat: bool,
    /// It was written before it read a person's message that had come: that
    /// message's own answer comes after it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unread: bool,
    /// Its chat is shown it already, as the answer to a person's message:
    /// it goes only where the firing it answers says, if that's elsewhere.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub along: bool,
    /// Who sent the last message it read that no person did (a
    /// schedule, a webhook, an agent), whose answer it is too.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

/// The answers `bridge`'s harness finished after a crash and hasn't been
/// told went where they go ([`crate::acp::RECOVER`]), asked for in two phases:
/// say each one that went with [`recovered_done`].
pub async fn recovered(bridge: &Bridge) -> anyhow::Result<Vec<Recovered>> {
    Ok(recovered_beside(bridge).await?.answers)
}

/// [`recovered`], with the conversations its harness runs a turn in.
pub async fn recovered_beside(bridge: &Bridge) -> anyhow::Result<acp::RecoveredAnswers> {
    let asked = Recover {
        two_phase: true,
        ..Recover::default()
    };
    acp::client::recover(bridge, asked).await
}

/// Tells `bridge`'s harness the recovered answers `done` (their ids) went
/// where they go: it forgets them.
pub async fn recovered_done(bridge: &Bridge, done: Vec<String>) -> anyhow::Result<()> {
    if done.is_empty() {
        return Ok(());
    }
    let said = Recover {
        done,
        ..Recover::default()
    };
    acp::client::recover(bridge, said).await.map(drop)
}

#[cfg(test)]
mod tests;
