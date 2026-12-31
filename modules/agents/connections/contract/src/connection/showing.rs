//! What a chat shows while its agent answers: that it's working, and the
//! answer so far. The agent is asked beside both, so neither a slow hint
//! nor a failed one holds its answer.

use std::{pin::pin, time::Duration};

use tokio::{sync::watch, time::Instant};

use super::{Progress, shown};

/// Shows an answer in a chat as it's written.
pub trait Shows: Send {
    /// Shows `so_far`; how long to wait before the next, where the
    /// connection said to.
    fn show(&mut self, so_far: String) -> impl Future<Output = Option<Duration>> + Send;
}

/// Runs `asking`, an ask whose answer so far is `seen`, to its end, and
/// returns what came of it. Beside it run `hints` ([`hints`], or nothing),
/// dropped when it ends. With `every`, `show` is given the answer so far
/// from its first word, then once each `every`, or later where it says so.
/// However long one takes, `asking` goes on beside it, and the next is
/// given the newest. One begun is always finished.
pub async fn answering<T>(
    asking: impl Future<Output = T>,
    mut seen: watch::Receiver<Progress>,
    every: Option<Duration>,
    hints: impl Future<Output = ()>,
    show: &mut impl Shows,
) -> T {
    let mut asking = pin!(asking);
    let mut hints = pin!(async {
        hints.await;
        std::future::pending::<()>().await;
    });
    // When the answer so far is next shown: none before its first word.
    let mut next = None;
    loop {
        let due = async {
            match next {
                Some(next) => tokio::time::sleep_until(next).await,
                None => started(&mut seen).await,
            }
        };
        tokio::select! {
            result = &mut asking => return result,
            () = &mut hints => {}
            () = due, if every.is_some() => {
                let so_far = shown(&seen.borrow_and_update());
                let mut look = pin!(show.show(so_far));
                let wait = tokio::select! {
                    wait = &mut look => wait,
                    result = &mut asking => {
                        look.await;
                        return result;
                    }
                    () = &mut hints => None,
                };
                let every = every.unwrap_or_default();
                next = Some(Instant::now() + wait.unwrap_or(every).max(every));
            }
        }
    }
}

/// Shows `hint` ("typing") at once and again each `every`, until the
/// answer `seen` is on its way, where `streamed` says it's shown as it
/// comes. One that takes longer than `every` is waited for before the next.
pub async fn hints<F: Future<Output = ()>>(
    every: Duration,
    seen: watch::Receiver<Progress>,
    streamed: bool,
    hint: impl Fn() -> F,
) {
    let mut again = tokio::time::interval(every);
    again.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        again.tick().await;
        if streamed && !seen.borrow().is_empty() {
            return;
        }
        hint().await;
    }
}

/// The reactions on a message: one while it's answered. They're put on
/// and taken off aside, in order, so a connection slow to take one holds
/// up neither the answer nor the next message.
#[derive(Default)]
pub struct Marks(Option<Marking>);

struct Marking {
    /// Told how the answer ended: what to mark the message with, if
    /// anything.
    ended: tokio::sync::oneshot::Sender<Option<String>>,
    shown: tokio::task::JoinHandle<()>,
}

impl Marks {
    /// Begins with `working`, if there's one. `react` puts on (true) or
    /// takes off the reaction it's given.
    pub fn begin<F>(
        &mut self,
        working: Option<String>,
        react: impl Fn(bool, String) -> F + Send + Sync + 'static,
    ) where
        F: Future<Output = ()> + Send + 'static,
    {
        let (ended, how) = tokio::sync::oneshot::channel();
        let shown = tokio::spawn(async move {
            if let Some(working) = &working {
                react(true, working.clone()).await;
            }
            // Never told: the answer was given up on, and marks nothing.
            if let Ok(Some(mark)) = how.await {
                react(true, mark).await;
            }
            if let Some(working) = working {
                react(false, working).await;
            }
        });
        self.0 = Some(Marking { ended, shown });
    }

    /// The answer ended: `mark` goes on, if there's one, and `working`
    /// off. Waits for it where `wait` says to, as a program about to end
    /// does.
    pub async fn end(self, mark: Option<String>, wait: bool) {
        let Some(Marking { ended, shown }) = self.0 else {
            return;
        };
        if ended.send(mark).is_err() {
            super::warn("a message's reactions stopped before its answer did");
        }
        if wait && let Err(err) = shown.await {
            super::warn(&format!("reacting to a message: {err}"));
        }
    }
}

/// Waits until `seen` has something to show.
async fn started(seen: &mut watch::Receiver<Progress>) {
    if seen
        .wait_for(|so_far| !shown(so_far).is_empty())
        .await
        .is_err()
    {
        // Nothing more will come: the ask is ending.
        std::future::pending::<()>().await;
    }
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "each test's clock is paused")]
mod tests;
