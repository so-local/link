//! The pushed way in's connections: so many at once, each counted from
//! when it's let in, and none held open by a request that never comes
//! whole.

use std::{
    io,
    net::SocketAddr,
    pin::Pin,
    sync::{Arc, Mutex, MutexGuard, Weak},
    task::{Context, Poll, Waker, ready},
    time::Duration,
};

use axum::{
    extract::{ConnectInfo, Request, connect_info::Connected},
    middleware::Next,
    response::Response,
    serve::{IncomingStream, Listener},
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::{TcpListener, TcpStream},
    sync::{Notify, OwnedSemaphorePermit, Semaphore},
    time::{Instant, Sleep},
};

/// How long a connection that asked once may wait before it asks again.
const IDLE: Duration = Duration::from_secs(60);

/// A listener letting in `places` connections at once, the rest waiting:
/// one in hand, and the others in the system's queue. One with no request
/// being answered is closed once it waited `wait` for the head of its
/// first, or [`IDLE`] for the next one's, and sooner when another waits
/// for its place, the one idle longest first.
pub(super) struct Limited {
    listener: TcpListener,
    places: Arc<Semaphore>,
    wait: Duration,
    /// Those let in and not closed yet.
    open: Vec<Weak<Mutex<Waits>>>,
    /// Told when a connection has no more request being answered.
    idle: Arc<Notify>,
}

impl Limited {
    pub(super) fn new(listener: TcpListener, places: usize, wait: Duration) -> Self {
        Self {
            listener,
            places: Arc::new(Semaphore::new(places)),
            wait,
            open: Vec::new(),
            idle: Arc::default(),
        }
    }

    /// Closes the connection idle longest, if one asked and is idle.
    fn close_idlest(&mut self) {
        self.open.retain(|waits| waits.strong_count() > 0);
        let open: Vec<_> = self.open.iter().filter_map(Weak::upgrade).collect();
        // One is making room already.
        if open.iter().any(|waits| lock(waits).closing) {
            return;
        }
        let idlest = open
            .iter()
            .filter_map(|waits| Some((lock(waits).idle_since()?, waits)))
            .min_by_key(|(since, _)| *since);
        if let Some((_, waits)) = idlest {
            let mut waits = lock(waits);
            waits.closing = true;
            if let Some(waker) = waits.waker.take() {
                waker.wake();
            }
        }
    }
}

fn lock(waits: &Mutex<Waits>) -> MutexGuard<'_, Waits> {
    waits.lock().unwrap_or_else(|e| e.into_inner())
}

impl Listener for Limited {
    type Io = Connection;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Connection, SocketAddr) {
        let (stream, from) = Listener::accept(&mut self.listener).await;
        let place = loop {
            if let Ok(place) = self.places.clone().try_acquire_owned() {
                break place;
            }
            self.close_idlest();
            tokio::select! {
                place = self.places.clone().acquire_owned() => {
                    break place.expect("the places are never closed");
                }
                () = self.idle.notified() => {}
            }
        };
        let waits = Arc::new(Mutex::new(Waits {
            answering: 0,
            asked: false,
            since: Instant::now(),
            closing: false,
            waker: None,
        }));
        self.open.push(Arc::downgrade(&waits));
        let connection = Connection {
            stream,
            requests: Requests {
                waits,
                idle: self.idle.clone(),
            },
            wait: self.wait,
            looking: Box::pin(tokio::time::sleep_until(Instant::now() + self.wait)),
            _place: place,
        };
        (connection, from)
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }
}

/// What a connection waits for.
struct Waits {
    /// How many of its requests are being answered, and since when none is.
    answering: usize,
    since: Instant,
    /// Whether it has asked one.
    asked: bool,
    /// Whether it's to make room for another.
    closing: bool,
    /// Wakes it, to see that it is.
    waker: Option<Waker>,
}

impl Waits {
    /// Until when it may wait; none while a request of its is being
    /// answered.
    fn until(&self, wait: Duration) -> Option<Instant> {
        let wait = if self.asked { IDLE } else { wait };
        match self.answering {
            0 if self.closing => Some(self.since),
            0 => Some(self.since + wait),
            _ => None,
        }
    }

    /// Since when it has been idle, if it asked and isn't closing yet.
    fn idle_since(&self) -> Option<Instant> {
        (self.asked && self.answering == 0 && !self.closing).then_some(self.since)
    }
}

/// A connection's requests.
#[derive(Clone)]
pub(super) struct Requests {
    waits: Arc<Mutex<Waits>>,
    idle: Arc<Notify>,
}

impl Connected<IncomingStream<'_, Limited>> for Requests {
    fn connect_info(stream: IncomingStream<'_, Limited>) -> Self {
        stream.io().requests.clone()
    }
}

/// A request being answered, until dropped.
struct Answering(Requests);

impl Answering {
    fn new(requests: Requests) -> Self {
        let mut waits = lock(&requests.waits);
        waits.answering += 1;
        waits.asked = true;
        drop(waits);
        Self(requests)
    }
}

impl Drop for Answering {
    fn drop(&mut self) {
        let mut waits = lock(&self.0.waits);
        waits.answering -= 1;
        waits.since = Instant::now();
        drop(waits);
        self.0.idle.notify_one();
    }
}

/// Marks `request` as being answered: its head came, and what's left of
/// it has limits of its own.
pub(super) async fn answering(
    ConnectInfo(requests): ConnectInfo<Requests>,
    request: Request,
    next: Next,
) -> Response {
    let _answering = Answering::new(requests);
    next.run(request).await
}

/// A connection let in, holding its place until it's closed.
pub(super) struct Connection {
    stream: TcpStream,
    requests: Requests,
    wait: Duration,
    /// When to look next whether it waited too long.
    looking: Pin<Box<Sleep>>,
    _place: OwnedSemaphorePermit,
}

impl Connection {
    /// `done`, or an error once it waited too long.
    fn or_late<T>(
        &mut self,
        done: Poll<io::Result<T>>,
        cx: &mut Context<'_>,
    ) -> Poll<io::Result<T>> {
        if done.is_ready() {
            return done;
        }
        loop {
            let now = Instant::now();
            let mut waits = lock(&self.requests.waits);
            waits.waker = Some(cx.waker().clone());
            let until = waits.until(self.wait).unwrap_or(now + self.wait);
            drop(waits);
            if until <= now {
                return Poll::Ready(Err(io::ErrorKind::TimedOut.into()));
            }
            // Looked at again no later than then, or once it's woken.
            if self.looking.deadline() != until && self.looking.deadline() > now {
                self.looking.as_mut().reset(until);
            }
            ready!(self.looking.as_mut().poll(cx));
            self.looking.as_mut().reset(until);
        }
    }
}

impl AsyncRead for Connection {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let read = Pin::new(&mut self.stream).poll_read(cx, buf);
        self.or_late(read, cx)
    }
}

impl AsyncWrite for Connection {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let wrote = Pin::new(&mut self.stream).poll_write(cx, buf);
        self.or_late(wrote, cx)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let flushed = Pin::new(&mut self.stream).poll_flush(cx);
        self.or_late(flushed, cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let shut = Pin::new(&mut self.stream).poll_shutdown(cx);
        self.or_late(shut, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const WAIT: Duration = Duration::from_secs(10);
    const GET: &[u8] = b"GET / HTTP/1.1\r\nhost: a\r\n\r\n";

    /// A server letting in `places` at once, each answered "ok".
    async fn serving(places: usize) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = listener.local_addr().unwrap();
        let app = axum::Router::new()
            .route("/", axum::routing::get(|| async { "ok" }))
            .layer(axum::middleware::from_fn(answering))
            .into_make_service_with_connect_info::<Requests>();
        let listener = Limited::new(listener, places, WAIT);
        tokio::spawn(async move { axum::serve(listener, app).await });
        at
    }

    /// Asks on `stream`, and reads its whole answer.
    async fn asks(stream: &mut TcpStream) {
        stream.write_all(GET).await.unwrap();
        let mut answer = Vec::new();
        while !answer.ends_with(b"\r\n\r\nok") {
            let read = stream.read_buf(&mut answer).await.unwrap();
            assert!(read > 0, "closed: {}", String::from_utf8_lossy(&answer));
        }
        assert!(answer.starts_with(b"HTTP/1.1 200"));
    }

    /// A request whose head never ends is given up on once it waited, and
    /// the next is let in.
    #[tokio::test(start_paused = true)]
    async fn a_half_sent_request_is_given_up_on() {
        let at = serving(2).await;
        let start = Instant::now();
        let mut half = Vec::new();
        for _ in 0..2 {
            let mut stream = TcpStream::connect(at).await.unwrap();
            stream.write_all(&GET[..20]).await.unwrap();
            half.push(stream);
        }
        let mut real = TcpStream::connect(at).await.unwrap();
        asks(&mut real).await;
        assert!(Instant::now() >= start + WAIT);
        for mut stream in half {
            assert_eq!(stream.read_to_end(&mut Vec::new()).await.unwrap(), 0);
        }
    }

    /// One that asked before may ask again within a minute, and is closed
    /// after.
    #[tokio::test(start_paused = true)]
    #[expect(clippy::disallowed_methods, reason = "its clock is paused")]
    async fn a_connection_that_asked_may_stay() {
        let at = serving(2).await;
        let mut stream = TcpStream::connect(at).await.unwrap();
        for _ in 0..3 {
            asks(&mut stream).await;
            tokio::time::sleep(3 * WAIT).await;
        }
        let start = Instant::now();
        assert_eq!(stream.read_to_end(&mut Vec::new()).await.unwrap(), 0);
        assert!(Instant::now() <= start + 6 * WAIT);
    }

    /// With no place left, the one idle longest makes room at once, and one
    /// that ends its request while another waits.
    #[tokio::test]
    async fn an_idle_connection_makes_room() {
        let at = serving(2).await;
        let both = async {
            let mut first = TcpStream::connect(at).await.unwrap();
            asks(&mut first).await;
            let mut second = TcpStream::connect(at).await.unwrap();
            asks(&mut second).await;
            let mut third = TcpStream::connect(at).await.unwrap();
            asks(&mut third).await;
            assert_eq!(first.read_to_end(&mut Vec::new()).await.unwrap(), 0);
            asks(&mut second).await;
        };
        tokio::time::timeout(Duration::from_secs(5), both)
            .await
            .expect("no room was made");
    }
}
