//! What reads with an embedding model on this machine, and how far each
//! is: asked of the modules that answer [`QUESTION`] once a model is
//! installed, so its owner knows a search by meaning covers only part
//! until the rest is read.

use serde::{Deserialize, Serialize};

/// `model.readers`: what reads with a model.
pub const QUESTION: link_core::answers::Question<ReadersAsk, Readers> =
    link_core::answers::Question::new("model.readers", include_str!("readers/question.toml"));

/// What [`QUESTION`] asks: the model, as its owner named it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadersAsk {
    pub model: String,
}

/// What a module answers [`QUESTION`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Readers {
    /// Each agent with passages the model hasn't read.
    #[serde(default)]
    pub reading: Vec<Reader>,
    /// Why others can't be told, a line each.
    #[serde(default)]
    pub unread: Vec<String>,
}

/// An agent whose memory reads with the model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reader {
    pub agent: String,
    /// The passages of its notes and conversations.
    pub passages: u64,
    /// Those that can be searched by meaning so far.
    pub embedded: u64,
}

/// Whether `named` is the model `wanted` asks for: the same name, or that
/// name with a tag (`qwen3-embedding:0.6b`).
pub fn is_same(named: &str, wanted: &str) -> bool {
    named == wanted
        || named
            .strip_prefix(wanted)
            .is_some_and(|rest| rest.starts_with(':'))
}
