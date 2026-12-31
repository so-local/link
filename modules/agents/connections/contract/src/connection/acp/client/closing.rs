//! How a bridge's connection to the harness is closed.

use std::future::Future;
use std::sync::Arc;

use futures_util::SinkExt;
use tokio_tungstenite::tungstenite::Message;

/// A socket's sending half, whose close finishes WebSocket's closing
/// handshake: its close frame sent, then until its reading half heard
/// the harness's ([`Heard`]), or the socket failed, or
/// [`crate::constants::CLOSE_WAIT`] passed. A bridge that let the socket
/// go at once would leave the harness's close frame nowhere to go: the
/// harness would read a reset, and the relay into its sandbox a closed
/// pipe.
pub(super) struct Handshaken<S> {
    pub sink: S,
    /// Whether its close frame went.
    pub sent: bool,
    pub heard: Arc<Heard>,
    pub wait: Option<std::pin::Pin<Box<tokio::time::Sleep>>>,
}

/// Whether a socket's reading half heard the harness's close frame (or
/// the socket failed), told to its sending half's close ([`Handshaken`]).
#[derive(Default)]
pub(super) struct Heard {
    closed: std::sync::atomic::AtomicBool,
    waker: futures_util::task::AtomicWaker,
}

impl Heard {
    pub fn close(&self) {
        self.closed
            .store(true, std::sync::atomic::Ordering::Release);
        self.waker.wake();
    }

    /// Whether it's closed, else `cx` woken once it is.
    fn closed(&self, cx: &std::task::Context<'_>) -> bool {
        self.waker.register(cx.waker());
        self.closed.load(std::sync::atomic::Ordering::Acquire)
    }
}

impl<S> futures_util::Sink<Message> for Handshaken<S>
where
    S: futures_util::Sink<Message, Error = std::io::Error> + Unpin,
{
    type Error = std::io::Error;

    fn poll_ready(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        self.sink.poll_ready_unpin(cx)
    }

    fn start_send(mut self: std::pin::Pin<&mut Self>, item: Message) -> std::io::Result<()> {
        self.sink.start_send_unpin(item)
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        self.sink.poll_flush_unpin(cx)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "bounds the wait for a close frame a harness that's gone never sends"
    )]
    fn poll_close(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        use std::task::Poll;
        if !self.sent {
            match self.sink.poll_close_unpin(cx) {
                Poll::Ready(Ok(())) => self.sent = true,
                other => return other,
            }
        }
        if self.heard.closed(cx) {
            return Poll::Ready(Ok(()));
        }
        let wait = self
            .wait
            .get_or_insert_with(|| Box::pin(tokio::time::sleep(crate::constants::CLOSE_WAIT)));
        wait.as_mut().poll(cx).map(Ok)
    }
}
