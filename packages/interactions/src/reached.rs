//! What an agent's harness and its scheduler ask of its approvals: what
//! its owner stopped, and what became of a call. They ask little: a
//! message brings what holds in its conversation, and each call is looked
//! at by the bridge that makes it.
//!
//! One that runs outside a sandbox opens the approvals folder itself. A
//! sandbox reaches no approvals, so there each question goes through the
//! agent's own proxy, which answers as the agent it proved and no other
//! ([`serve`]). Nothing here gives an answer to a question or lifts a
//! stop, so a program in a sandbox can at most give up calls of its own
//! agent.

use std::path::{Path, PathBuf};
use std::time::Instant;

use link_secretive::Secret;
use serde::{Deserialize, Serialize};

use crate::constants::*;
use crate::questions::{Call, Fate, Questions};
use crate::stops::{Holds, News, Stops, Work};

mod route;
#[cfg(test)]
mod tests;

use route::Route;

/// The approvals protocol, which each request and answer states.
pub static PROTOCOL: std::sync::LazyLock<link_version::Protocol> = std::sync::LazyLock::new(|| {
    link_version::Protocol::shipped(include_str!("reached/protocol.toml"))
});

/// One agent's approvals, as its harness or its scheduler reaches them.
#[derive(Clone, Debug)]
pub enum Approvals {
    /// The folder itself, and the agent's ID.
    Folder { approvals: PathBuf, agent: String },
    /// Through the agent's proxy.
    Route(Route),
}

/// What's asked.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case", deny_unknown_fields)]
pub enum Ask {
    /// What holds in each of these conversations: [`Told::News`].
    News { conversations: Vec<String> },
    /// Why a piece of work may not go on in a conversation, if it may
    /// not: [`Told::Looked`].
    Look { conversation: String, work: Work },
    /// What became of a call that's given up from here on:
    /// [`Told::Fate`].
    GiveUp { call: Call },
    /// Lets go of a call given up, whose end its harness wrote down:
    /// [`Told::LetGo`].
    LetGo { call: Call },
}

/// What it's answered.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "told", rename_all = "snake_case", deny_unknown_fields)]
pub enum Told {
    /// In the order they were asked in.
    News {
        news: Vec<News>,
    },
    Looked {
        holds: Option<Holds>,
        news: News,
    },
    Fate {
        fate: Fate,
    },
    LetGo,
    /// It couldn't be said, and why.
    Refused {
        why: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    protocol: u32,
    ask: Ask,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    protocol: u32,
    told: Told,
}

impl Approvals {
    /// Those of `agent`, by its ID, from the variables `get` finds: the
    /// folder where [`STORE_VAR`] names it by an absolute path, else the
    /// route at [`WORK_URL_VAR`]. Neither, none: nothing stops its work
    /// but its own harness.
    pub fn of(get: impl Fn(&str) -> Option<String>, agent: &str) -> anyhow::Result<Option<Self>> {
        if let Some(approvals) = get(STORE_VAR)
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
        {
            let agent = agent.into();
            return Ok(Some(Self::Folder { approvals, agent }));
        }
        get(WORK_URL_VAR)
            .map(|url| Route::at(Secret::new(url)).map(Self::Route))
            .transpose()
    }

    /// What holds in each of `conversations`, in their order.
    pub fn news(&self, conversations: &[String]) -> anyhow::Result<Vec<News>> {
        if conversations.is_empty() {
            return Ok(Vec::new());
        }
        let conversations: Vec<String> = conversations.into();
        let asked = conversations.len();
        match self.ask(Ask::News { conversations })? {
            Told::News { news } if news.len() == asked => Ok(news),
            other => unexpected(&other),
        }
    }

    /// Why `work` may not go on in `conversation`, if it may not, and what
    /// holds there.
    pub fn look(&self, conversation: &str, work: Work) -> anyhow::Result<(Option<Holds>, News)> {
        let conversation = conversation.into();
        match self.ask(Ask::Look { conversation, work })? {
            Told::Looked { holds, news } => Ok((holds, news)),
            other => unexpected(&other),
        }
    }

    /// Gives `call` up, and says what became of it.
    pub fn give_up(&self, call: &Call) -> anyhow::Result<Fate> {
        match self.ask(Ask::GiveUp { call: call.clone() })? {
            Told::Fate { fate } => Ok(fate),
            other => unexpected(&other),
        }
    }

    /// Lets go of `call`, given up before: its harness wrote down how it
    /// ended, so it's never made now.
    pub fn let_go(&self, call: &Call) -> anyhow::Result<()> {
        match self.ask(Ask::LetGo { call: call.clone() })? {
            Told::LetGo => Ok(()),
            other => unexpected(&other),
        }
    }

    fn ask(&self, ask: Ask) -> anyhow::Result<Told> {
        match self {
            Self::Folder { approvals, agent } => tell(approvals, agent, ask),
            Self::Route(route) => route.ask(ask),
        }
    }
}

fn unexpected<T>(told: &Told) -> anyhow::Result<T> {
    anyhow::bail!("the approvals answered something else than was asked: {told:?}")
}

/// What `ask` comes to, among the approvals of `agent`, by its ID.
fn tell(approvals: &Path, agent: &str, ask: Ask) -> anyhow::Result<Told> {
    let stops = || {
        let stops = Stops::of(approvals, agent)?;
        stops.make()?;
        Ok::<_, anyhow::Error>(stops)
    };
    Ok(match ask {
        Ask::News { conversations } => {
            let stops = stops()?;
            let news = conversations.iter().map(|name| stops.news(name));
            Told::News {
                news: news.collect::<anyhow::Result<_>>()?,
            }
        }
        Ask::Look { conversation, work } => {
            let (holds, news) = stops()?.look(&conversation, work)?;
            Told::Looked { holds, news }
        }
        Ask::GiveUp { call } => {
            let until = Instant::now() + GIVE_UP_WAIT;
            let fate = Questions::of(approvals, agent)?.give_up(&call, until)?;
            Told::Fate { fate }
        }
        Ask::LetGo { call } => {
            if let Some(questions) = Questions::if_any(approvals, agent)? {
                questions.let_go(&call)?;
            }
            Told::LetGo
        }
    })
}

/// The answer to `body`, a request of the agent its route proved, by its
/// ID, among this machine's approvals. An error says why it was refused.
pub fn serve(approvals: &Path, agent: &str, body: &[u8]) -> Vec<u8> {
    let told = read::<Request>(body, "whoever asks")
        .and_then(|request| tell(approvals, agent, request.ask))
        .unwrap_or_else(|err| Told::Refused {
            why: format!("{err:#}"),
        });
    let answer = Answer {
        protocol: PROTOCOL.current,
        told,
    };
    serde_json::to_vec(&answer).expect("an answer is plain data")
}

/// `bytes` as a `T`, once the version it states is one this Link speaks.
fn read<T: serde::de::DeserializeOwned>(bytes: &[u8], peer: &str) -> anyhow::Result<T> {
    #[derive(Deserialize)]
    struct Head {
        protocol: u32,
    }
    let head: Head = serde_json::from_slice(bytes)?;
    PROTOCOL.read(peer, head.protocol)?;
    Ok(serde_json::from_slice(bytes)?)
}
