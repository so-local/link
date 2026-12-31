//! What Link adds to ACP, the session protocol between a bridge and an
//! agent's harness: where a harness takes ACP connections, and what
//! Link says beside a session's requests, in their `_meta` under
//! [`META`]. Both sides read the one type, [`Said`].

use agent_client_protocol::schema::v1::SessionId;
use agent_client_protocol::{self as sdk, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse};
use link_interactions::stops::{Holds, News, Number};
use serde::{Deserialize, Serialize};

pub(super) mod client;
mod embedded;
pub(super) mod relay;
mod turns;
pub use client::{Answered, exported, imported, stopping};
pub(super) use client::{conversations, told};
#[cfg(any(test, feature = "test-support"))]
pub mod fake;

/// A WebSocket to a harness's ACP, as a bridge opens it.
pub type Socket =
    tokio_tungstenite::WebSocketStream<hyper_util::rt::TokioIo<hyper::upgrade::Upgraded>>;

/// The name Link Harness gives itself as it's initialized.
pub const LINK_HARNESS: &str = "link-harness";

/// The session of a message that names no thread.
pub const DEFAULT_THREAD: &str = "default";

/// Told by the harness as soon as it has taken a prompt's message, its
/// answer still to come: a webhook's sender is answered then, not once
/// the turn ends. A message that joins a running turn, or a command,
/// is taken when its prompt answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonRpcNotification)]
#[notification(method = "_link/taken")]
#[serde(rename_all = "camelCase")]
pub struct Taken {
    pub session_id: SessionId,
}

/// A turn that failed as its model was refused, as the error that ends it
/// carries it in its `data`. Whoever tells a person writes the words from
/// `refusal`, by who that is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Failed {
    /// What the harness said of it, for the log: it may quote a provider.
    pub why: String,
    pub refusal: link_model_contract::chat::refusal::Refusal,
    /// Whether what the turn said before it was its model's answer, which
    /// its chat is shown first.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub answered: bool,
}

impl Failed {
    /// The refusal `err` carries, if it has one.
    pub fn of(err: &sdk::Error) -> Option<Self> {
        // Any other data is a failure of another kind.
        Self::deserialize(err.data.as_ref()?).ok()
    }

    /// What `err` says, in the harness's words.
    pub fn said(err: &sdk::Error) -> String {
        match &err.data {
            Some(serde_json::Value::String(why)) => why.clone(),
            Some(data) => data.to_string(),
            None => err.message.clone(),
        }
    }
}

impl From<Failed> for sdk::Error {
    fn from(failed: Failed) -> Self {
        sdk::Error::internal_error().data(serde_json::json!(failed))
    }
}

/// The method a bridge asks a harness for the answers of turns it
/// finished after a crash, which nobody waited for: [`crate::Recover`]
/// asked, [`RecoveredAnswers`] answered.
pub const RECOVER: &str = "_link/recover";

/// The JSON-RPC error a harness refuses a prompt with whose delivery
/// ([`Said::delivery`]) it took before, and answered or may have made a
/// call for: asked again, it would do the work twice.
pub const REPEATED: i32 = -32090;

/// A message refused as [`REPEATED`].
#[derive(Debug)]
pub struct Repeated;

impl std::fmt::Display for Repeated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the agent took this message before, and may have acted on it: not run again")
    }
}

impl std::error::Error for Repeated {}

/// What [`RECOVER`] answers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonRpcResponse)]
pub struct RecoveredAnswers {
    pub answers: Vec<crate::Recovered>,
    /// The conversations a turn runs in, as it was before the answers were
    /// read, so one that ended since has its answer among them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub running: Vec<String>,
}

/// Tells a harness what its owner did to `thread`, once that's written
/// and no call is halfway out. The harness ends each turn there whose
/// number is below the stop, and any at all while it's paused, archived
/// or being deleted. It erases the conversation where
/// [`News::deleting`] asks it to, starts nothing there that this holds,
/// and goes on with what waited once nothing does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonRpcRequest)]
#[request(method = "_link/stops", response = Heard)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Stopping {
    pub thread: String,
    pub news: News,
}

/// What came of [`Stopping`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonRpcResponse)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Heard {
    /// Whether no turn that was to end runs there any more. One that
    /// doesn't end in time is still asked to.
    pub ended: bool,
    /// The deletion whose log is erased, by its number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub erased: Option<Number>,
    /// Whether nothing was there for it to erase.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
    /// Whether nothing was there for it to end: no turn, no message that
    /// waited for one, and no goal.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub idle: bool,
}

/// The call that made a subagent or a schedule, as its job names it. The
/// message that starts one brings it, so Link Harness starts only what
/// its own log says was made.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Made {
    /// The conversation the call was made in.
    pub thread: String,
    /// Its own name, as the call said it
    /// ([`link_agent_identity::access::CALL_META`]).
    pub call: String,
    /// The job's ID, which the call's answer names.
    pub job: String,
}

/// Why a prompt started no turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotStarted {
    /// Its conversation is held, and the harness doesn't keep it. Unless
    /// it's stopped for good, whoever handed it over does so again once
    /// nothing holds it.
    Held(Holds),
    /// Its conversation is held. The harness has it in its log, and starts
    /// it by itself once nothing holds it.
    Kept(Holds),
    /// The harness has it in its log. A call before it was cut off, so it
    /// waits until the owner writes in that conversation.
    Unsettled,
    /// The call that made it wasn't answered yet: asked again in a
    /// moment, it may be.
    NotYet,
    /// Its call ended and never named it, so whoever made it never heard
    /// of it. It never starts.
    NeverMade,
}

impl NotStarted {
    /// Whether whoever handed the message over does so again, later: its
    /// harness doesn't keep it, and nothing ended it.
    pub fn again(&self) -> bool {
        match self {
            Self::Held(holds) => !holds.for_good(),
            Self::NotYet => true,
            Self::Kept(_) | Self::Unsettled | Self::NeverMade => false,
        }
    }
}

/// Where a harness takes ACP connections, on its endpoint's port: a
/// WebSocket, one JSON-RPC message to a text frame, opened with the
/// agent's headers and its endpoint key as any request to it is.
pub const ACP_PATH: &str = "/acp";

/// The key of `_meta` Link's words are under.
pub const META: &str = "link";

/// What Link says beside a request: on `session/new`, the thread the
/// session is ([`crate::acp::Said::thread`]'s); on `session/prompt`, who the
/// message is from when it isn't the owner ([`crate::acp::Said::from`]),
/// their name, how many messages led to it ([`crate::acp::Said::hops`]),
/// the tools the conversation narrows to ([`crate::acp::Said::tools`]) and a
/// subagent's parent conversation ([`crate::acp::Said::parent`]). On a
/// prompt's answer, that it joined a turn already running, or is one its
/// chat is shown already.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Said {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub receipts: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery: Option<link_interactions_contract::TransportEventId>,
    /// On a prompt's answer, asked for with [`Self::receipts`]: what lets
    /// go of each answer in it, kept until each went where it goes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub result_receipts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrence: Option<link_interactions_contract::ScheduledOccurrence>,
    /// A subagent's prompt (`from` `task:<id>`): the conversation that
    /// started it, which a harness keeping its work in a store of its own
    /// records as the subagent's lineage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_name: Option<String>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hops: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
    /// The most a firing's message stands, as the conversation that made
    /// its schedule or subagent stood: its standing is `from`'s at most
    /// this ([`link_agent_identity::access::Standing::at_most`]). None: as
    /// `from` says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standing: Option<link_agent_identity::access::Standing>,
    /// The model its conversation runs on from now on, a model or an
    /// alias: a subagent's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// On a tool call's update: whether the chat shows it, as its
    /// conversation chose (`/chat:verbose`) in place of the spec's
    /// `[connections] activity`. None: as the spec says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<bool>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub steered: bool,
    /// Beside [`Self::steered`], whether it was handed over before, and what
    /// came of it then is all there is: nothing answers it now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub repeated: bool,
    /// The number the message was made under: taken as its connection
    /// received it, before any wait. A message that says none has the
    /// lowest.
    #[serde(default, skip_serializing_if = "is_unnumbered")]
    pub number: Number,
    /// What holds in its conversation, as whoever hands it over read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stops: Option<News>,
    /// A subagent's or a firing's: the call that made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<Made>,
    /// On a prompt's answer: why it started no turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_started: Option<NotStarted>,
    /// On a prompt's answer: the answer to another message that answers the
    /// prompt too, and its chat is shown already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub along: Option<String>,
    /// On a prompt's answer whose chat is shown some of it already, as the
    /// answers to other messages: the rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<String>,
    /// On a prompt's answer: it also read what a person said in the
    /// conversation's chat, which is shown it wherever else it goes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub for_chat: bool,
}

/// The most bytes a call's or a job's name is.
const NAMED_MAX: usize = 256;

/// Whether `thread` can name a conversation: short, and nothing a
/// terminal would read as more than text.
fn is_thread(thread: &str) -> bool {
    !thread.is_empty() && thread.len() <= 128 && link_format::clean(thread) == thread
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

pub(crate) fn is_unnumbered(number: &Number) -> bool {
    *number == Number::default()
}

/// A request's `_meta`, as JSON-RPC carries it.
pub type Meta = serde_json::Map<String, serde_json::Value>;

impl Said {
    /// `meta` with it under [`META`], or without it when it says nothing.
    pub fn into_meta(self, mut meta: Meta) -> Meta {
        match serde_json::to_value(&self) {
            Ok(value) if self != Self::default() => {
                meta.insert(META.into(), value);
            }
            _ => {
                meta.remove(META);
            }
        }
        meta
    }

    /// What `meta` says, checked: refused, and why, when it names a
    /// sender that isn't one, a name beside anyone but a person, or
    /// tools that aren't a list of tools' names. Nothing, from no
    /// `_meta` or none of Link's.
    pub fn of(meta: Option<&Meta>) -> anyhow::Result<Self> {
        let Some(said) = meta.and_then(|m| m.get(META)) else {
            return Ok(Self::default());
        };
        let said: Self = serde_json::from_value(said.clone())
            .map_err(|err| anyhow::anyhow!("its _meta.link isn't Link's: {err}"))?;
        anyhow::ensure!(
            said.delivery.is_none() || said.from.is_some(),
            "delivery correlation needs source provenance"
        );
        if let Some(occurrence) = &said.occurrence {
            anyhow::ensure!(
                said.from
                    .as_deref()
                    .is_some_and(|f| f.starts_with("schedule:"))
                    && occurrence.revision > 0
                    && !occurrence.schedule.0.is_empty(),
                "occurrence requires authenticated schedule provenance"
            );
        }
        if let Some(parent) = &said.parent {
            anyhow::ensure!(
                said.from.as_deref().is_some_and(|f| f.starts_with("task:")),
                "a parent conversation comes only with a subagent's message"
            );
            anyhow::ensure!(is_thread(parent), "that parent isn't a thread");
        }
        if let Some(made) = &said.made {
            anyhow::ensure!(
                said.from
                    .as_deref()
                    .is_some_and(|f| f.starts_with("task:") || f.starts_with("schedule:")),
                "only a subagent's or a schedule's message says which call made it"
            );
            anyhow::ensure!(is_thread(&made.thread), "that call's thread isn't a thread");
            let named = |name: &str| !name.is_empty() && name.len() <= NAMED_MAX;
            anyhow::ensure!(
                named(&made.call) && named(&made.job),
                "a call and its job are each named"
            );
        }
        if let Some(thread) = &said.thread {
            anyhow::ensure!(is_thread(thread), "that thread isn't a thread");
        }
        if let Some(from) = &said.from {
            anyhow::ensure!(crate::is_from(from), "that from isn't a sender");
        }
        if let Some(name) = &said.from_name {
            anyhow::ensure!(
                said.from
                    .as_deref()
                    .is_some_and(|from| crate::is_sender_name(from, name)),
                "that fromName isn't its sender's name: a person's beside a chat member, a \
                 teammate's beside an agent"
            );
        }
        if let Some(tools) = &said.tools {
            anyhow::ensure!(
                crate::tools_of(&tools.join(",")).is_some_and(|t| t.len() == tools.len()),
                "those tools aren't a list of tools' names"
            );
        }
        if let Some(model) = &said.model {
            anyhow::ensure!(
                crate::is_model_name(model),
                "that model isn't a model's name"
            );
        }
        Ok(said)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A subagent's message names the conversation that started it; a
    /// parent beside any other sender, or one that isn't a thread, is
    /// refused.
    #[test]
    fn a_parent_comes_only_with_a_subagents_message() {
        let said = Said {
            from: Some("task:a1b2c3d4e5f6".into()),
            parent: Some("chat:mainmainmain".into()),
            ..Said::default()
        };
        let meta = said.clone().into_meta(Meta::new());
        assert_eq!(
            serde_json::Value::Object(meta.clone()),
            serde_json::json!({"link": {"from": "task:a1b2c3d4e5f6", "parent": "chat:mainmainmain"}})
        );
        assert_eq!(Said::of(Some(&meta)).unwrap(), said);
        let refused = |link: serde_json::Value| {
            let meta = serde_json::json!({ "link": link }).as_object().cloned();
            Said::of(meta.as_ref()).is_err()
        };
        assert!(refused(
            serde_json::json!({"from": "member:telegram:42", "parent": "chat:mainmainmain"})
        ));
        assert!(refused(serde_json::json!({"parent": "chat:mainmainmain"})));
        assert!(refused(
            serde_json::json!({"from": "task:a1b2c3d4e5f6", "parent": ""})
        ));
        assert!(refused(
            serde_json::json!({"from": "task:a1b2c3d4e5f6", "parent": "a\u{1b}[2Jb"})
        ));
    }

    #[test]
    fn what_link_says_is_under_meta_and_checked() {
        let said = Said {
            from: Some("member:telegram:42".into()),
            from_name: Some("Ada".into()),
            hops: 2,
            tools: Some(vec!["memory__search".into()]),
            ..Said::default()
        };
        let meta = said.clone().into_meta(Meta::new());
        assert_eq!(
            serde_json::Value::Object(meta.clone()),
            serde_json::json!({"link": {"from": "member:telegram:42", "fromName": "Ada",
                "hops": 2, "tools": ["memory__search"]}})
        );
        assert_eq!(Said::of(Some(&meta)).unwrap(), said);
        assert_eq!(Said::of(None).unwrap(), Said::default());
        assert!(Said::default().into_meta(meta).is_empty());
        let refused = |link: serde_json::Value| {
            let meta = serde_json::json!({ "link": link }).as_object().cloned();
            Said::of(meta.as_ref()).is_err()
        };
        assert!(refused(serde_json::json!({"from": "nobody"})));
        assert!(refused(
            serde_json::json!({"from": "webhook:daily", "fromName": "Ada"})
        ));
        // A teammate's name is the name its team gives it, a reply's
        // address, never a person's.
        assert!(!refused(
            serde_json::json!({"from": "agent:a1b2c3d4e5f6", "fromName": "cfo"})
        ));
        assert!(refused(
            serde_json::json!({"from": "agent:a1b2c3d4e5f6", "fromName": "Ada Ng"})
        ));
        assert!(refused(serde_json::json!({"tools": ["not a tool"]})));
        assert!(refused(serde_json::json!({"teleport": true})));
        assert!(!refused(
            serde_json::json!({"from": "webhook:daily", "hops": 1})
        ));
    }
}
