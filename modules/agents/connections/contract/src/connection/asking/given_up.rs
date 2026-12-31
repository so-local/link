//! A schedule given up on, as its runner tells its agent's way in.

use serde::{Deserialize, Serialize};

use super::{AnswerTo, Fired, Firing};

/// A schedule's firing its runner has given up on: nothing is asked, and
/// its owner is told, where its answer would have gone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GivenUp {
    /// The conversation it was in ([`Firing::thread`]).
    pub thread: String,
    /// The schedule ([`Firing::from`]).
    pub from: String,
    /// What it asked.
    pub text: String,
    /// Where its answer would have gone.
    pub answer: AnswerTo,
    /// Why, as its owner reads it.
    pub why: String,
}

impl GivenUp {
    /// What its owner is told.
    pub fn told(&self) -> String {
        format!(
            "A schedule failed, and isn't tried again: {}. If it repeats, it still runs at its \
             next time. It was asked: {}",
            link_format::clean(&self.why).trim_end_matches('.'),
            shortened(&self.text)
        )
    }
}

/// How much of what it was asked is told of a firing.
const ASKED_MOST: usize = 120;

/// The start of what a firing was `asked`, its first line at most.
pub fn shortened(asked: &str) -> String {
    let first = asked.lines().next().unwrap_or_default();
    let mut said: String = first.chars().take(ASKED_MOST).collect();
    if said.len() < asked.trim_end().len() {
        said.push_str("...");
    }
    said
}

/// What a runner hands its agent's own way in: a firing, or that it has
/// given one up (`{"given_up": <GivenUp>}`).
#[derive(Clone, Debug, PartialEq)]
pub enum WayInAction {
    Firing(Box<Firing>),
    GivenUp(GivenUp),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SaidGivenUp {
    given_up: GivenUp,
}

impl<'de> Deserialize<'de> for WayInAction {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let said = serde_json::Value::deserialize(from)?;
        match said.get("given_up").is_some() {
            true => serde_json::from_value(said)
                .map(|SaidGivenUp { given_up }| WayInAction::GivenUp(given_up)),
            false => serde_json::from_value(said).map(WayInAction::Firing),
        }
        .map_err(D::Error::custom)
    }
}

/// Tells the way in at `socket`, as `agent`, that a firing is given up on:
/// done once its owner was told.
pub fn give_up(
    socket: &std::path::Path,
    agent: &crate::bridge::Binding,
    given_up: &GivenUp,
) -> anyhow::Result<()> {
    let said = SaidGivenUp {
        given_up: given_up.clone(),
    };
    crate::bridge::call_at::<_, Fired>(socket, agent, &said, 16 << 20).map(drop)
}
