//! Typed answers of the agent, memory and task namespaces; web's are its
//! contract's (`link_web_tool_contract`), generated from its declarations.
use serde::{Deserialize, Serialize};
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shown {
    pub name: String,
    pub harness: String,
    pub model: Option<String>,
    pub window: Option<u32>,
    pub answer: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub instructions: Option<link_harness_contract::harness::identity::Identity>,
    /// With `permissions`, what this agent may do beyond its harness's
    /// home, here: its own alone, read-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Permissions>,
}
/// What an agent may do beyond its harness's home, here, as `lnk agent
/// show --permissions` lists it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Permissions {
    /// Whether it runs in its sandbox: with none, it reaches what its
    /// operating system user does, whatever `grants` say.
    pub sandbox: bool,
    pub grants: Vec<Grant>,
}
/// One thing an agent may do, as `lnk agent permission add` takes it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    /// Its flag and value, as `--internet.hosts api.openai.com`.
    pub grant: String,
    /// Whether its owner granted it (`lnk agent permission add`).
    pub yours: bool,
    /// Whether its harness said it needs it (`lnk agent harness-permission`).
    pub harness: bool,
    /// Whether it's beyond what Link's defaults allow every agent.
    pub beyond_defaults: bool,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub source: String,
    pub text: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Remembered {
    pub notes: Vec<Note>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tools {
    pub namespaces: Vec<Namespace>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Namespace {
    pub name: String,
    pub actions: Vec<String>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Send {
    pub to: String,
    pub message: String,
    pub thread: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sent {
    pub sent: Vec<Recipient>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recipient {
    pub to: String,
    pub id: String,
    /// For a teammate's message sent within tracked work: what became of
    /// it as a delegation of that work. None for one of no tracked work,
    /// and for a message to the owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegation: Option<link_interactions::runtime::ProposalState>,
    /// For a message to the owner's terminal (`cli`): kept on this
    /// computer for an open `lnk agent chat`, or the next one, rather than
    /// delivered to a service.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
    /// For a message to a teammate: what came of it while the call
    /// waited. None for a message to the owner.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply: Option<Reply>,
}
/// What came of a message to a teammate while its call waited, by its
/// kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
pub enum Reply {
    /// The teammate's answer, whole.
    Answered { answer: String },
    /// It wasn't answered, and why: refused, given up on or cancelled.
    Failed { why: String },
    /// No answer yet: it comes back to the conversation as a message
    /// from the teammate, and why.
    Later { why: String },
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schedule {
    pub prompt: String,
    pub thread: String,
    pub cron: String,
    /// The IANA time zone the cron is read in; none: the scheduler's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    #[serde(default)]
    pub recurring: Option<bool>,
    #[serde(default)]
    pub answer: Option<String>,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scheduled {
    pub id: String,
    pub kind: String,
    pub thread: String,
    pub next: String,
    pub cron: Option<String>,
    /// The time zone its cron is in, where the job names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    /// What became of a subagent's start where its harness retains
    /// delegations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delegation: Option<serde_json::Value>,
    /// Kept, but something after went wrong: not to be made again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

#[cfg(feature = "action-client")]
pub mod client;
pub mod tasks;
