//! What ends a thread's turns, and what keeps one from starting: the
//! owner's `/stop` sent as a message, and what Link tells of the stops,
//! pauses, archives and deletions written for a conversation
//! ([`Stopping`](link_connection_contract::acp::Stopping), and each
//! prompt's own [`Said::stops`]). The hub keeps what it heard only while
//! it runs, asks nothing of anyone, and waits on nothing while idle.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use agent_client_protocol::schema::v1::{
    CancelNotification, DeleteSessionRequest, PromptResponse, SessionId, StopReason,
};
use agent_client_protocol::{self as sdk, ConnectionTo};
use link_connection_contract::acp::{Heard, Meta, NotStarted, Said};
use link_connection_contract::constants::{ANSWERING, NOTHING_TO_STOP};
use link_format::{aside_failed, cmd, sentence};
use link_interactions::stops::{Holds, News, Number, Work};
use tokio::time::Instant;

use crate::Hub;
use crate::activity::Stopping;
use crate::harness::{Up, lock};

/// What the hub heard of each thread that was ever stopped, since it
/// started.
#[derive(Default)]
pub(crate) struct Stops(Mutex<HashMap<String, Known>>);

#[derive(Clone, Default)]
struct Known {
    news: News,
    /// The last deletion erased here.
    erased: Option<Number>,
}

impl Stops {
    /// `news` of `thread` merged with what was heard, and the result.
    fn hear(&self, thread: &str, news: News) -> News {
        let mut kept = lock(&self.0);
        // One that was never stopped is as any other, so it's not kept.
        if news.changed == Number::default() && !kept.contains_key(thread) {
            return news;
        }
        let known = kept.entry(thread.to_string()).or_default();
        known.news = std::mem::take(&mut known.news).newest(news);
        known.news.clone()
    }

    fn known(&self, thread: &str) -> Known {
        lock(&self.0).get(thread).cloned().unwrap_or_default()
    }

    /// The number of `thread`'s last stop.
    pub(crate) fn stopped(&self, thread: &str) -> Number {
        self.known(thread).news.stopped
    }

    fn erased(&self, thread: &str, number: Number) {
        lock(&self.0).entry(thread.to_string()).or_default().erased = Some(number);
    }

    /// Why the message `said` came with may not start in `thread`, if it
    /// may not.
    pub(crate) fn holds(&self, thread: &str, said: &Said) -> Option<Holds> {
        self.known(thread).news.holds(work(said))
    }
}

/// What came of erasing a deleted conversation.
enum Erased {
    Now,
    /// Nothing of it was there.
    Gone,
    /// It isn't.
    Not,
}

/// What a prompt asks for.
pub(crate) fn work(said: &Said) -> Work {
    Work {
        number: said.number,
        // A firing stands as its owner, and isn't their message.
        owners: said.from.is_none(),
    }
}

/// The answer to a prompt that started no turn.
pub(crate) fn not_started(why: Holds) -> PromptResponse {
    let said = Said {
        not_started: Some(NotStarted::Held(why)),
        ..Said::default()
    };
    PromptResponse::new(StopReason::Cancelled).meta(said.into_meta(Meta::new()))
}

impl Hub {
    /// Takes in the news a prompt brought of `thread`, and ends the turn
    /// under way there that it ends.
    pub(crate) fn brought(&self, thread: &str, said: &Said) {
        if let Some(news) = &said.stops {
            let news = self.stops.hear(thread, news.clone());
            self.end(thread, &news);
        }
    }

    /// Asks the turn of `thread` under way to end, if `news` ends it.
    fn end(&self, thread: &str, news: &News) -> Option<Stopping> {
        let stopping = self.activity.end(thread, news);
        if stopping.is_some() {
            self.tell(thread, stopping.as_ref());
        }
        stopping
    }

    /// Ends what `news` ends in `thread`, waits for it, and erases the
    /// conversation where it's being deleted.
    pub(crate) async fn stopping(self: Arc<Self>, thread: String, news: News) -> Heard {
        let by = Instant::now() + self.ending;
        let deleting = news.deleting;
        let news = self.stops.hear(&thread, news);
        let idle = !self.activity.busy(&thread);
        let ended = match self.end(&thread, &news) {
            Some(stopping) => tokio::time::timeout_at(by, stopping.ended()).await.is_ok(),
            None => true,
        };
        let (erased, gone) = match deleting {
            Some(number) if ended => {
                // Whoever told it waits this much longer: half is for this.
                let by = by + ANSWERING / 2;
                self.erased_by(thread, number, by).await
            }
            _ => (None, false),
        };
        Heard {
            ended,
            erased,
            gone,
            idle,
        }
    }

    /// `number` once the deletion it names is erased, waited for until
    /// `by`, and whether nothing was there. One that takes longer goes on,
    /// and is told the next time.
    async fn erased_by(
        self: Arc<Self>,
        thread: String,
        number: Number,
        by: Instant,
    ) -> (Option<Number>, bool) {
        let erasing = tokio::spawn(async move {
            let erased = self.erase(&thread, number).await;
            if let Err(error) = &erased {
                crate::warned(
                    sentence!("A deleted conversation couldn't be erased."),
                    error,
                );
            }
            erased.unwrap_or(Erased::Not)
        });
        match tokio::time::timeout_at(by, erasing).await {
            Ok(Ok(Erased::Now)) => (Some(number), false),
            Ok(Ok(Erased::Gone)) => (Some(number), true),
            Ok(Ok(Erased::Not)) => (None, false),
            Ok(Err(error)) => {
                aside_failed("erase a deleted conversation", &error);
                (None, false)
            }
            Err(_) => {
                aside_failed("erase a deleted conversation in time", &"it goes on");
                (None, false)
            }
        }
    }

    /// Erases what's kept of `thread` for the deletion `number`: its
    /// session in the harness, where the harness can, the hub's link to
    /// it, and its portable history. An older one than what's known, or one
    /// that's over, erases nothing.
    async fn erase(&self, thread: &str, number: Number) -> anyhow::Result<Erased> {
        let _operation = self.activity.enter(thread).await;
        let known = self.stops.known(thread);
        if known.erased == Some(number) {
            return Ok(Erased::Now);
        }
        if known.erased > Some(number) || known.news.deleting != Some(number) {
            return Ok(Erased::Not);
        }
        let mut erased = Erased::Gone;
        if let Some(session) = self.sessions.of(thread)? {
            let up = self.up().await?;
            erased = self.deleted(&up, &session).await?;
            self.sessions.forget(thread)?;
            up.forget(&session);
        }
        if let Some(archive) = &self.continuity {
            archive.erase(thread)?;
        }
        self.stops.erased(thread, number);
        Ok(erased)
    }

    /// Has the harness `up` delete `session`, where it can. One it has no
    /// more is gone: an earlier try may have ended before it was noted.
    async fn deleted(&self, up: &Up, session: &str) -> anyhow::Result<Erased> {
        let can = &up.initialized.agent_capabilities.session_capabilities;
        if can.delete.is_none() {
            return Ok(Erased::Now);
        }
        let asked = DeleteSessionRequest::new(SessionId::new(session));
        let asked = up.cx.send_request(asked).block_task();
        let Err(refused) = tokio::time::timeout(self.harness.calls, asked)
            .await
            .map_err(|_| anyhow::anyhow!("the harness didn't delete its session in time"))?
        else {
            return Ok(Erased::Now);
        };
        if can.list.is_some() {
            let has = tokio::time::timeout(self.harness.calls, up.has(session))
                .await
                .map_err(|_| anyhow::anyhow!("the harness didn't list its sessions in time"))??;
            if !has {
                return Ok(Erased::Gone);
            }
        }
        Err(refused.into())
    }

    /// The owner's stop of `thread`'s turns, sent as a message: cancelled
    /// now, rather than after the turn it would wait behind, and answered
    /// here, whatever commands the harness knows. Said to have ended only
    /// once they have.
    pub(crate) async fn stop(
        &self,
        thread: &str,
        session: SessionId,
        to: &ConnectionTo<sdk::Client>,
    ) -> anyhow::Result<PromptResponse> {
        let stopping = self.cancel(thread);
        crate::serving::taken(to, &session);
        let say = |text: String| crate::serving::told_client(to, &session, text);
        let Some(stopping) = stopping else {
            say(NOTHING_TO_STOP.into());
            return Ok(PromptResponse::new(StopReason::EndTurn));
        };
        say("Asked it to stop.".into());
        let stop_all = match &self.agent {
            Some(agent) => cmd!("lnk agent stop --agent {}", agent),
            None => cmd!("lnk agent stop --agent <agent>"),
        };
        let came = match tokio::time::timeout(self.ending, stopping.ended()).await {
            Ok(()) => sentence!(
                "Its turn has ended. Anything it left running in the background goes on until {}.",
                stop_all
            ),
            Err(_) => sentence!("It hasn't stopped yet. {} stops all of it now.", stop_all),
        };
        say(format!(" {came}"));
        Ok(PromptResponse::new(StopReason::EndTurn))
    }

    /// Asks every turn of `thread` so far to end: one the harness runs is
    /// cancelled there, and one it hasn't been sent never is. None when
    /// there was none.
    pub(crate) fn cancel(&self, thread: &str) -> Option<Stopping> {
        // Marked first: a turn sent after this looks at the mark, and one
        // sent before it is reached by the cancel.
        let stopping = self.activity.stop(thread);
        self.tell(thread, stopping.as_ref());
        stopping
    }

    /// Has the harness end what it runs of `thread`, for `stopping`.
    fn tell(&self, thread: &str, stopping: Option<&Stopping>) {
        match self.sessions.of(thread) {
            Ok(Some(id)) => {
                if let Some(up) = self.harness.running().filter(|up| up.opened(&id)) {
                    self.activity.tell(thread, stopping, || cancelled(&up, id));
                }
            }
            Ok(None) => {}
            Err(err) => crate::warned(sentence!("A stop couldn't find its session."), &err),
        }
    }
}

/// Tells `session`'s turn to end, in the harness `up`.
pub(crate) fn cancelled(up: &Up, session: String) {
    link_format::Reported::reported(
        up.cx
            .send_notification(CancelNotification::new(SessionId::new(session))),
        "tell the harness to stop its answer",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_thread_that_was_stopped_is_remembered() {
        let stops = Stops::default();
        let never = News {
            number: Number(5),
            ..News::default()
        };
        assert_eq!(stops.hear("telegram:1", never.clone()), never);
        assert!(lock(&stops.0).is_empty());
        let stopped = News {
            changed: Number(6),
            stopped: Number(6),
            number: Number(6),
            ..News::default()
        };
        stops.hear("telegram:1", stopped);
        // One that comes late changes nothing.
        stops.hear("telegram:1", never);
        assert_eq!(stops.stopped("telegram:1"), Number(6));
    }
}
