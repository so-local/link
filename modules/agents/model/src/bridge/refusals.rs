//! What each agent's last model calls came to, so whoever ran a turn that
//! failed can ask whether a refusal ended it. Harnesses pass a provider's
//! refusal on in words of their own, or in none. Kept in memory alone.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use anyhow::ensure;
use link_format::WithinExt;
use link_model_contract::chat::refusal::{self, Refusal, Refused};
use link_model_contract::chat::{Failure, wait};
use link_model_contract::route::refusal::asked;
use link_sandbox_route::http::RequestHead;
use link_sandbox_route::{Verdict, Verdicts};
use tokio::io::{AsyncWrite, AsyncWriteExt};

/// The most agents kept, and the most chats of each: past it, the one
/// that asked longest ago goes.
const AGENTS: usize = 1024;
const CHATS: usize = 64;

/// How a chat's last call ended.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Came {
    Answered,
    /// Refused for a reason that a person can be told.
    Refused(Refusal),
    /// Refused for any other reason.
    Failed,
}

/// A chat's calls, as far as they're kept.
struct Calls {
    /// How the last one ended, and when.
    came: Came,
    at: Instant,
    /// When one was last answered.
    answered: Option<Instant>,
}

/// The last calls of every agent.
#[derive(Default)]
pub(super) struct Refusals(Mutex<HashMap<String, HashMap<String, Calls>>>);

impl Refusals {
    /// The bridge's own.
    pub(super) fn shared() -> &'static Self {
        static SHARED: std::sync::LazyLock<Refusals> = std::sync::LazyLock::new(Refusals::default);
        &SHARED
    }

    /// A call of `agent`'s in `chat` came to `came`, `now`.
    pub(super) fn keep(&self, agent: &str, chat: &str, came: Came, now: Instant) {
        let mut agents = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        make_room(&mut agents, agent, AGENTS, |chats| {
            chats.values().map(|calls| calls.at).max()
        });
        let chats = agents.entry(agent.to_owned()).or_default();
        make_room(chats, chat, CHATS, |calls| Some(calls.at));
        let answered = match came {
            Came::Answered => Some(now),
            _ => chats.get(chat).and_then(|calls| calls.answered),
        };
        let at = now;
        chats.insert(chat.to_owned(), Calls { came, at, answered });
    }

    /// The refusal that ended `agent`'s work in the time `within` before
    /// `now`. A harness asks in other chats too, for a title or a part of
    /// the work. So every refused chat says the same reason, and no other
    /// chat's call ended after it: else whose refusal it was can't be told,
    /// and there's none.
    pub(super) fn ended(&self, agent: &str, within: Duration, now: Instant) -> Refused {
        let agents = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let then = |at: Instant| now.saturating_duration_since(at) <= within;
        let recent = || {
            let chats = agents.get(agent).into_iter().flat_map(HashMap::values);
            chats.filter(|calls| then(calls.at))
        };
        let (mut refused, mut others) = (Vec::new(), Vec::new());
        for calls in recent() {
            match &calls.came {
                Came::Refused(refusal) => refused.push((calls.at, refusal)),
                Came::Answered | Came::Failed => others.push(calls.at),
            }
        }
        refused.sort_by_key(|(at, _)| *at);
        let (Some((first, one)), Some((_, last))) = (refused.first(), refused.last()) else {
            return Refused::default();
        };
        let words = refused.iter().flat_map(|(_, one)| &one.known_by);
        let mut known_by: Vec<_> = words.cloned().collect();
        known_by.sort();
        known_by.dedup();
        if refused.iter().any(|(_, other)| !same(one, other)) || others.iter().any(|at| at > first)
        {
            return Refused {
                known_by,
                ..Refused::default()
            };
        }
        // The harness may tell any of them, so all are known, or none is.
        let mut refusal = (*last).clone();
        refusal.known_by = match refused.iter().any(|(_, one)| one.known_by.is_empty()) {
            true => Vec::new(),
            false => known_by.clone(),
        };
        Refused {
            refusal: Some(refusal),
            alone: others.is_empty(),
            answered: recent().any(|calls| calls.answered.is_some_and(then)),
            known_by,
        }
    }
}

/// Answers `agent`'s own question of what ended its work
/// ([`link_model_contract::route::refusal`]).
pub(super) async fn answer<S>(mut stream: S, head: &[u8], agent: &str) -> anyhow::Result<()>
where
    S: AsyncWrite + Verdicts + Unpin,
{
    let read = || {
        let request = RequestHead::parse(head).map_err(anyhow::Error::msg)?;
        ensure!(request.method == "GET", "it's only read");
        asked(request.target).within("no time was asked about")
    };
    let within = match read() {
        Ok(within) => within,
        Err(why) => {
            let to = String::new();
            return super::local::refuse(&mut stream, to, &format!("{why:#}")).await;
        }
    };
    let refused = Refusals::shared().ended(agent, within, Instant::now());
    let refused = serde_json::to_vec(&refused)?;
    stream.say(&Verdict::allowed("model")).await?;
    super::actions::json_answer(&mut stream, "200 OK", &refused).await?;
    stream.shutdown().await?;
    Ok(())
}

/// What a provider's refusal of `status`, with its headers looked up by
/// name in lower case, came to.
pub(super) fn came<'a>(
    provider: &str,
    status: u16,
    header: impl Fn(&str) -> Option<&'a str>,
    body: &[u8],
) -> Came {
    let now = SystemTime::now();
    // One that isn't JSON is told by its status alone.
    let body = serde_json::from_slice(body).unwrap_or_default();
    match refusal::read(status, &body, wait::said(provider, header, now), now) {
        Some((kind, limited)) => {
            let mut refusal = Refusal::new(kind, limited);
            refusal.said = body["error"]["message"]
                .as_str()
                .and_then(refusal::own_words);
            refusal.known_by = refusal::known_by(&body);
            Came::Refused(refusal)
        }
        None if status == 401 => {
            let mut refusal = Refusal::new(Failure::Unauthorized, Default::default());
            refusal.known_by = refusal::known_by(&body);
            Came::Refused(refusal)
        }
        None => Came::Failed,
    }
}

impl Came {
    /// Refused as `kind`, with nothing more known.
    pub(super) fn of(kind: Failure) -> Self {
        Came::Refused(Refusal::new(kind, Default::default()))
    }
}

/// Whether two refusals are for one reason, though their times to try
/// again may be a moment apart.
fn same(one: &Refusal, other: &Refusal) -> bool {
    one.kind == other.kind
        && one.limited.kind == other.limited.kind
        && one.limited.more == other.limited.more
}

/// Room for `name` in `kept`, which holds at most `most`.
fn make_room<T>(
    kept: &mut HashMap<String, T>,
    name: &str,
    most: usize,
    at: impl Fn(&T) -> Option<Instant>,
) {
    if kept.len() < most || kept.contains_key(name) {
        return;
    }
    let oldest = kept.iter().min_by_key(|(_, kept)| at(kept));
    if let Some(oldest) = oldest.map(|(name, _)| name.clone()) {
        kept.remove(&oldest);
    }
}

#[cfg(test)]
mod tests;
