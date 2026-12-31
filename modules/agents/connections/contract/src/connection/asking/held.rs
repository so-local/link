//! Messages held for the agent while it moved, kept in a file of its own
//! until their conversation takes them, each handed over once.

use super::*;
use crate::acp::NotStarted;
use crate::connection::threads::Turn;
use crate::connection::waiting::Begun;
use crate::connection::work::{self, waiting};
use link_interactions::stops::{Holds, Number};

/// A message [`ask_held`] asks, which its caller keeps.
pub struct Older<'a> {
    pub text: &'a str,
    /// Who sent it, when it isn't the owner.
    pub from: Option<Speaker<'a>>,
    /// The number it has: a stop since ends it.
    pub number: Option<Number>,
    /// Whether an earlier one of its conversation still waits, so only what
    /// a pause doesn't hold goes.
    pub behind: bool,
    /// Marks it as begun where it's kept, right before its harness gets it
    /// (an error, and it doesn't), and again once the harness said it took
    /// it and keeps its answer.
    pub begin: std::sync::Arc<dyn Fn(Begun) -> anyhow::Result<()> + Send + Sync>,
}

/// What came of a message [`ask_held`] was to ask.
pub enum Gave {
    /// It's over: its answer, or why there's none, though its harness may
    /// have done some of it.
    Over(anyhow::Result<Asked>),
    /// Its conversation takes none now, and nobody has it but the caller,
    /// who asks again later.
    Waits {
        /// What its sender is told of that, unless it ends by itself.
        told: Option<String>,
        /// Whether its harness was asked, and gave it back.
        asked: bool,
    },
}

/// Asks `older` on `thread`: one its conversation holds is its caller's
/// still, and no harness is woken for it. An error, and no harness has it.
pub async fn ask_held(
    bridge: &Bridge,
    thread: &str,
    older: Older<'_>,
    progress: &tokio::sync::watch::Sender<Progress>,
) -> anyhow::Result<Gave> {
    let owners = older.from.is_none();
    let over = |said: String| Ok(Gave::Over(Ok(Asked::Answer(said))));
    // The owner's command may be what ends the hold, and the reply to a
    // question isn't the agent's to read.
    if !(owners && work::is_command(older.text)) {
        let holds = work::holds(bridge, thread, owners, older.number)?;
        if holds == Some(Holds::Stopped) {
            return over(waiting::STOPPED.into());
        }
        use crate::connection::questions::{caught, or_said};
        if owners && let Some(heard) = or_said(caught(bridge, thread, older.text)) {
            return over(heard.told().into());
        }
        if older.behind || holds.is_some() {
            return Ok(Gave::Waits {
                told: holds.and_then(|holds| waiting::words(&holds, owners)),
                asked: false,
            });
        }
    }
    let turn = Turn::elsewhere(older.number, older.begin);
    let asked = turn
        .clone()
        .over(given(bridge, thread, older.text, older.from, progress));
    match asked.await {
        Err(err) if turn.is_handed() => Ok(Gave::Over(Err(err))),
        gave => gave,
    }
}

/// What the chat of a message that its harness keeps, to start by itself
/// later, is told: none where it isn't kept, or its owner ended it.
pub fn kept_words(why: &NotStarted) -> Option<String> {
    match why {
        NotStarted::Unsettled => Some(waiting::UNSETTLED.into()),
        NotStarted::Kept(holds) => waiting::words(holds, true),
        NotStarted::Held(_) | NotStarted::NotYet | NotStarted::NeverMade => None,
    }
}

async fn given(
    bridge: &Bridge,
    thread: &str,
    text: &str,
    from: Option<Speaker<'_>>,
    progress: &tokio::sync::watch::Sender<Progress>,
) -> anyhow::Result<Gave> {
    let owners = from.is_none();
    let mut accepted = ask_accepted(bridge, thread, text, from, None, None).await?;
    // Taken out, so this program doesn't keep it too.
    let message = match &mut accepted.taken {
        Taken::Taking(handed) => handed.again.take(),
        Taken::Answered(_) => None,
    };
    let outcome = accepted.answer_received(progress).await?;
    let (Some(why), Some(message)) = (outcome.not_started, message) else {
        return Ok(Gave::Over(Ok(outcome.asked)));
    };
    if why.again() {
        return Ok(Gave::Waits {
            told: match &why {
                NotStarted::Held(holds) => waiting::words(holds, owners),
                _ => None,
            },
            asked: true,
        });
    }
    Ok(match waiting::becomes(bridge, &message, why)? {
        waiting::Becomes::Said(said) | waiting::Becomes::Waits(said) => {
            Gave::Over(Ok(Asked::Answer(said)))
        }
        waiting::Becomes::Again => Gave::Waits {
            told: None,
            asked: true,
        },
    })
}

/// What [`held_first`] says of the messages held in one conversation: the
/// first that waits, and whether one before it is at work.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeldFirst {
    /// The number it has, once it was tried ([`Older::number`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<Number>,
    pub owners: bool,
    pub at_work: bool,
}

link_files::specification!(HeldFirst, include_str!("held-first.schema.toml"));

/// Where a [`HeldFirst`] says that messages held for agent `agent` while it moved still wait
/// in conversation `thread`, in its folder with what else is kept for it
/// alone: what's sent there since goes after them.
pub fn held_first(agent: &str, thread: &str) -> std::path::PathBuf {
    let name: String = thread.bytes().map(|byte| format!("{byte:02x}")).collect();
    link_files::layout::Hidden::Agents
        .path()
        .join(agent)
        .join("held-first")
        .join(name)
}

/// Waits until those held before what's `sent` on `thread` were handed
/// over: at most [`crate::constants::HELD_FIRST`] beside what one of them is
/// at work for, and never while the conversation holds it, or them.
#[expect(
    clippy::disallowed_methods,
    reason = "looks for a mark that another program takes away"
)]
pub(super) async fn after_older(
    bridge: &Bridge,
    thread: &str,
    sent: &Sent<'_>,
) -> anyhow::Result<()> {
    if bridge.agent.is_empty() || Turn::current().is_elsewhere() {
        return Ok(());
    }
    let mark = held_first(&bridge.agent, thread);
    let mut since = tokio::time::Instant::now();
    let mut tells = Some(since);
    loop {
        let first = match std::fs::read(&mark) {
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            read => read
                .map_err(anyhow::Error::from)
                .and_then(|first| link_files::saved::parse_json::<HeldFirst>(&first)),
        };
        let first = match first {
            Ok(first) => first,
            Err(err) => {
                // Only the order is lost.
                crate::warn(&format!("a message goes ahead of those held: {err:#}"));
                return Ok(());
            }
        };
        if work::holds(bridge, thread, sent.from.is_none(), Some(sent.number))?.is_some()
            || work::holds(bridge, thread, first.owners, first.number)?.is_some()
        {
            return Ok(());
        }
        if first.at_work {
            since = tokio::time::Instant::now();
            // Once, as it may be long.
            if tells.is_some_and(|came| came.elapsed() >= crate::constants::HELD_FIRST) {
                tells = None;
                Turn::current().tells(crate::constants::WAITS_BEHIND);
            }
        }
        if since.elapsed() >= crate::constants::HELD_FIRST {
            crate::warn("a message goes ahead of those held before it, which take too long");
            return Ok(());
        }
        tokio::time::sleep(crate::constants::ARRIVING_LOOK).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// What's sent waits as long as one held before it is at work, and only
    /// so long for one that isn't. Its sender is told of a long one, once.
    #[tokio::test(start_paused = true)]
    async fn what_is_sent_waits_out_a_long_turn_before_it() {
        for at_work in [true, false] {
            let agent = format!("after-older-{at_work}");
            let bridge = Bridge {
                agent: agent.clone(),
                ..Default::default()
            };
            let mark = held_first(&agent, "telegram:42");
            let first = HeldFirst {
                number: None,
                owners: true,
                at_work,
            };
            let first = link_files::saved::print_json(&first).unwrap();
            link_files::write_private(&mark, &first).unwrap();
            let sent = Sent::default();
            let told = std::sync::Mutex::new(Vec::new());
            let turn = Turn::default();
            let tell = |words| {
                told.lock().unwrap().push(words);
                std::future::ready(Ok(()))
            };
            let waits = after_older(&bridge, "telegram:42", &sent);
            let waits = turn.clone().over(turn.telling(waits, tell));
            tokio::pin!(waits);
            let long = tokio::time::timeout(Duration::from_secs(600), &mut waits).await;
            assert_eq!(long.is_err(), at_work);
            let says: &[&str] = match at_work {
                true => &[crate::constants::WAITS_BEHIND],
                false => &[],
            };
            assert_eq!(*told.lock().unwrap(), says);
            if at_work {
                std::fs::remove_file(&mark).unwrap();
                waits.await.unwrap();
            }
        }
    }
}
