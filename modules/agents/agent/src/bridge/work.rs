//! What the bridge does about the agent's stops: which answers go on, a
//! deletion whose command died, and stops that were lost.

use std::collections::BTreeSet;

use link_connection_contract::work;

use super::asking::{LONGEST_WAIT, Try, due, later, where_to_ask};
use super::*;
use crate::constants::{STOPS_LOOK, STOPS_SWEEP};

/// What the owner is told of a subagent that finished once they stopped
/// the conversation it answers.
const LATE: &str = "A subagent finished after you stopped this. Its answer is kept";

/// Whether an answer goes where it's owed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Goes {
    Now,
    /// Once nothing holds its conversation.
    Later,
    /// Its owner stopped what it answers.
    Never,
}

/// When each of a bridge's looks is due.
#[derive(Default)]
pub(super) struct Looks {
    deletions: Option<Try>,
    /// None is left that a command which died didn't finish.
    deleted: bool,
    loss: Option<Try>,
    answers: Option<Instant>,
    /// The answers that waited, said once each.
    said: BTreeSet<String>,
    sweep: Option<Instant>,
}

impl WayIn {
    /// Whether an answer of conversation `thread`, owed as `owed` says,
    /// goes now.
    pub(super) fn goes(&self, thread: &str, owed: &Owed) -> anyhow::Result<Goes> {
        let Some(news) = work::news(&self.endpoint, thread)? else {
            return Ok(Goes::Now);
        };
        Ok(if owed.number.is_some_and(|number| number < news.stopped) {
            Goes::Never
        } else if news.paused || news.archived || news.deleting.is_some() {
            Goes::Later
        } else {
            Goes::Now
        })
    }

    /// Tells the owner that a subagent's answer, handed over in their chat
    /// `thread` as `owed` says, came once they had stopped it.
    pub(super) fn tell_late(&self, thread: &str, owed: &Owed) {
        if !owed.from.starts_with("task:") {
            return;
        }
        let told = self.goes(thread, owed).and_then(|goes| match goes {
            Goes::Never => self.deliver(thread, LATE),
            Goes::Now | Goes::Later => Ok(()),
        });
        if let Err(err) = told {
            link_format::daemon::warn!("telling the owner of a late answer: {err:#}");
        }
    }

    /// Looks after the agent's stops until `stop` says.
    pub(super) fn keep_stops(&self, agent: &str, stop: &AtomicBool) {
        let owners = self.owner_threads();
        // Whoever asks the owner looks first whether a chat can.
        let _there = (!owners.is_empty()).then(|| self.there(agent)).flatten();
        let mut looks = Looks::default();
        while !stop.load(Ordering::Relaxed) {
            self.look_at_stops(&owners, &mut looks, Instant::now());
            if sleep_unless(STOPS_LOOK, stop) {
                return;
            }
        }
    }

    /// Says that `agent`'s owner can be asked, for as long as it's held.
    fn there(&self, agent: &str) -> Option<link_interactions::presence::Presence> {
        let presences = self.presences.as_ref()?;
        match presences.presence(&format!("agent:{agent}"), None) {
            Ok(there) => Some(there),
            Err(err) => {
                link_format::daemon::warn!("saying that its owner can be asked: {err:#}");
                None
            }
        }
    }

    /// Says that the owner reads `lnk agent chat`'s `thread`, for as long as
    /// it's held.
    pub(crate) fn read_live(&self, thread: &str) -> Option<link_interactions::presence::Presence> {
        let key = super::chats::live_chat(&self.endpoint.agent);
        match self.presences.as_ref()?.presence(&key, Some(thread)) {
            Ok(live) => Some(live),
            Err(err) => {
                link_format::daemon::warn!("saying that its owner reads this chat: {err:#}");
                None
            }
        }
    }

    /// One look, at `at`, each part of it done where it's due.
    pub(super) fn look_at_stops(
        &self,
        owners: &BTreeMap<String, Vec<String>>,
        looks: &mut Looks,
        at: Instant,
    ) {
        let warn = |what: &str, err: anyhow::Error| link_format::daemon::warn!("{what}: {err:#}");
        if !looks.deleted && due(looks.deletions.as_ref(), at) {
            match link_runtime::block_on(work::finish_deletions(&self.endpoint)) {
                Ok(over) => looks.deleted = over,
                Err(err) => warn("finishing what its owner deleted", err),
            }
            looks.deletions = Some(later(looks.deletions.as_ref(), at, LONGEST_WAIT));
        }
        if due(looks.loss.as_ref(), at) {
            looks.loss = match self.tell_loss(owners) {
                Ok(()) => None,
                Err(err) => {
                    warn("telling its owner that its stops were lost", err);
                    Some(later(looks.loss.as_ref(), at, LONGEST_WAIT))
                }
            };
        }
        if looks.answers.is_none_or(|next| at >= next) {
            looks.answers = Some(at + way_in::ASK_AGAIN);
            if let Err(err) = link_runtime::block_on(self.retry_where(|_| true, &mut looks.said)) {
                warn("sending the answers that waited", err);
            }
        }
        if looks.sweep.is_none_or(|next| at >= next) {
            looks.sweep = Some(at + STOPS_SWEEP);
            if let Err(err) = work::sweep(&self.endpoint) {
                warn("sweeping its stops", err);
            }
        }
    }

    /// Tells the owner, in each of their chats, that the agent's stops were
    /// lost, once: noted when one chat has it. With no chat, their
    /// terminal says it.
    fn tell_loss(&self, owners: &BTreeMap<String, Vec<String>>) -> anyhow::Result<()> {
        let Some(lost) = work::untold_loss(&self.endpoint)? else {
            return Ok(());
        };
        let words = work::lost_words(&self.endpoint.agent);
        let mut failed = None;
        let mut told = false;
        for chat in where_to_ask(owners, &[]) {
            match self.deliver(&chat, &words) {
                Ok(()) => told = true,
                Err(err) => failed = Some(err),
            }
        }
        match (told, failed) {
            (true, failed) => {
                if let Some(err) = failed {
                    link_format::daemon::warn!("one of its owner's chats wasn't told: {err:#}");
                }
                work::told_lost(&self.endpoint, lost)
            }
            (false, Some(err)) => Err(err),
            (false, None) => Ok(()),
        }
    }
}
