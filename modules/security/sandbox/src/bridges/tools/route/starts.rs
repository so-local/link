//! Whose turn it is among a sandbox's servers that start.

use std::time::Duration;

use tokio::sync::Semaphore;

/// How long a server may wait for its turn before it is refused: a harness
/// connecting to all its tools at once gets them all, `tool_starts` at a
/// time.
const WAIT: Duration = Duration::from_secs(60);
/// How long a start keeps its turn: well past what one takes with nothing
/// to download, and short enough that ten that hang are past within
/// [`WAIT`].
const TURN: Duration = Duration::from_secs(10);
/// The starts of one sandbox that may go on past their turn at once: with
/// more, each keeps its turn, so no sandbox has hundreds starting outside.
const SLOW: usize = 16;

/// A sandbox's servers starting at once, its own, so one sandbox starting
/// many never keeps another's waiting.
pub(super) struct Starts {
    /// The settings' `tool_starts`.
    pub(super) turns: Semaphore,
    slow: Semaphore,
}

impl Starts {
    pub(super) fn new(at_once: usize) -> Self {
        Self {
            turns: Semaphore::new(at_once),
            slow: Semaphore::new(SLOW),
        }
    }

    /// What `start` comes to, begun once it's its turn, or none where no
    /// turn came within its wait. One slower than its turn goes on without
    /// it, so a server that hangs or downloads never holds up the others.
    #[expect(clippy::disallowed_methods, reason = "a start's own turn")]
    pub(super) async fn run<T>(&self, start: impl Future<Output = T>) -> Option<T> {
        let Ok(Ok(turn)) = tokio::time::timeout(WAIT, self.turns.acquire()).await else {
            return None;
        };
        let mut start = std::pin::pin!(start);
        let past_its_turn = async {
            tokio::time::sleep(TURN).await;
            self.slow.acquire().await
        };
        Some(tokio::select! {
            came = &mut start => came,
            Ok(_slow) = past_its_turn => {
                drop(turn);
                start.await
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    /// `count` starts that never end, each begun or waiting its turn.
    async fn hanging(starts: &Arc<Starts>, count: usize) -> tokio::task::JoinSet<Option<()>> {
        let mut hung = tokio::task::JoinSet::new();
        for _ in 0..count {
            let starts = starts.clone();
            hung.spawn(async move { starts.run(std::future::pending()).await });
        }
        tokio::task::yield_now().await;
        hung
    }

    #[tokio::test(start_paused = true)]
    async fn servers_that_hang_never_hold_up_the_next() {
        let starts = Arc::new(Starts::new(2));
        let _hung = hanging(&starts, 10).await;
        assert_eq!(starts.run(async { "started" }).await, Some("started"));
    }

    #[tokio::test(start_paused = true)]
    #[expect(clippy::disallowed_methods, reason = "a paused clock")]
    async fn only_so_many_go_on_past_their_turn() {
        let starts = Arc::new(Starts::new(2));
        let mut hung = hanging(&starts, 10).await;
        tokio::time::sleep(WAIT).await;
        let _more = hanging(&starts, SLOW + 2 - 10).await;
        tokio::time::sleep(WAIT * 2).await;
        assert_eq!(starts.run(async { "started" }).await, None);
        // One that ends makes room again.
        hung.shutdown().await;
        assert_eq!(starts.run(async { "started" }).await, Some("started"));
    }
}
