//! Bytes across a call: joined both ways, watched for when they last
//! crossed, and ended when nothing has for a while.

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// How long a call may carry nothing either way before the proxy ends
/// it: a tunnel (`CONNECT`), a plain `http://` request, a hosted or
/// local model's, or a call to a connection's service.
pub const IDLE: std::time::Duration = std::time::Duration::from_secs(10 * 60);

tokio::task_local! {
    /// A test's own [`IDLE`], for the calls it runs within its scope:
    /// set only by tests, here and in the routes' programs.
    pub static TEST_IDLE: std::time::Duration;
}

/// [`IDLE`]; in a test, its own within [`TEST_IDLE`]'s scope.
pub fn idle() -> std::time::Duration {
    if let Ok(idle) = TEST_IDLE.try_with(|idle| *idle) {
        return idle;
    }
    IDLE
}

/// A call ended for carrying nothing either way for its idle time: a
/// typed error, so the wire's log says why the call ended in its own
/// words, never a request's. Shown as `ended: nothing crossed for <n>s`.
#[derive(Debug)]
pub struct Idle(pub std::time::Duration);

impl std::fmt::Display for Idle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "nothing crossed for {}s", self.0.as_secs())
    }
}

impl std::error::Error for Idle {}

/// The error a call ended idle answers with: [`Idle`], said as ended.
fn ended_idle<T>(idle: std::time::Duration) -> anyhow::Result<T> {
    Err(anyhow::Error::new(Idle(idle)).context("ended"))
}

/// `call`, over streams `activity` watches, ended once nothing crosses
/// them for [`idle`]: a slow or silent server, or client, holds none of
/// the proxy's connections for long.
pub async fn until_idle<T>(
    activity: &Activity,
    call: impl std::future::Future<Output = anyhow::Result<T>>,
) -> anyhow::Result<T> {
    until_quiet(activity, idle(), call).await
}

/// [`until_idle`] with `idle` in place of [`idle`].
pub async fn until_quiet<T>(
    activity: &Activity,
    idle: std::time::Duration,
    call: impl std::future::Future<Output = anyhow::Result<T>>,
) -> anyhow::Result<T> {
    tokio::select! {
        done = call => done,
        () = activity.idle(idle) => activity.over(idle),
    }
}

/// When anything last crossed a call's streams, as each [`Watched`] one
/// sees it: how long after `since`, in milliseconds. One timer watches
/// it, not one per read.
pub struct Activity {
    since: std::time::Instant,
    last: std::sync::atomic::AtomicU64,
    ended: std::sync::atomic::AtomicBool,
    end: tokio::sync::Notify,
}

impl Default for Activity {
    fn default() -> Self {
        Self::new()
    }
}

impl Activity {
    pub fn new() -> Self {
        Self {
            since: std::time::Instant::now(),
            last: std::sync::atomic::AtomicU64::new(0),
            ended: std::sync::atomic::AtomicBool::new(false),
            end: tokio::sync::Notify::new(),
        }
    }

    /// `stream`, noting here each time bytes cross it.
    pub fn watch<'a, S>(&'a self, stream: &'a mut S) -> Watched<'a, S> {
        Watched {
            stream,
            activity: self,
        }
    }

    fn now(&self) -> u64 {
        self.since.elapsed().as_millis() as u64
    }

    fn crossed(&self) {
        self.last
            .store(self.now(), std::sync::atomic::Ordering::Relaxed);
    }

    /// How long since anything crossed.
    pub fn quiet_for(&self) -> std::time::Duration {
        let last = self.last.load(std::sync::atomic::Ordering::Relaxed);
        std::time::Duration::from_millis(self.now().saturating_sub(last))
    }

    /// Ends the call before its quiet time, to make room for another.
    pub fn end(&self) {
        self.ended.store(true, std::sync::atomic::Ordering::Relaxed);
        self.end.notify_one();
    }

    /// Why a call that [`Activity::idle`] returned for is over.
    fn over<T>(&self, idle: std::time::Duration) -> anyhow::Result<T> {
        match self.ended.load(std::sync::atomic::Ordering::Relaxed) {
            true => Err(anyhow::anyhow!(
                "ended to make room: every connection was taken, and this one was quietest"
            )),
            false => ended_idle(idle),
        }
    }

    /// Returns once nothing has crossed for `idle`, or it's [`Activity::end`]ed.
    #[expect(clippy::disallowed_methods, reason = "the idle watch's own period")]
    pub async fn idle(&self, idle: std::time::Duration) {
        let tick = idle.min(std::time::Duration::from_secs(5));
        let idle = idle.as_millis() as u64;
        loop {
            tokio::select! {
                () = tokio::time::sleep(tick) => {}
                () = self.end.notified() => return,
            }
            let last = self.last.load(std::sync::atomic::Ordering::Relaxed);
            if self.now().saturating_sub(last) >= idle {
                return;
            }
        }
    }
}

/// A stream whose reads and writes an [`Activity`] notes.
pub struct Watched<'a, S> {
    stream: &'a mut S,
    activity: &'a Activity,
}

impl<S: tokio::io::AsyncRead + Unpin> tokio::io::AsyncRead for Watched<'_, S> {
    fn poll_read(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        let this = self.get_mut();
        let before = buf.filled().len();
        let polled = std::pin::Pin::new(&mut *this.stream).poll_read(cx, buf);
        if buf.filled().len() > before {
            this.activity.crossed();
        }
        polled
    }
}

impl<S: tokio::io::AsyncWrite + Unpin> tokio::io::AsyncWrite for Watched<'_, S> {
    fn poll_write(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        let this = self.get_mut();
        let polled = std::pin::Pin::new(&mut *this.stream).poll_write(cx, buf);
        if let std::task::Poll::Ready(Ok(n)) = &polled
            && *n > 0
        {
            this.activity.crossed();
        }
        polled
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut *self.get_mut().stream).poll_flush(cx)
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut *self.get_mut().stream).poll_shutdown(cx)
    }
}

/// Joins `a` and `b` both ways until both ends are done, or until nothing
/// has crossed either way for `idle`, or `activity` is ended.
pub async fn joined_until_idle<A, B>(
    a: A,
    b: B,
    idle: std::time::Duration,
    activity: &Activity,
) -> anyhow::Result<()>
where
    A: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
    B: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    let (mut a_in, mut a_out) = tokio::io::split(a);
    let (mut b_in, mut b_out) = tokio::io::split(b);
    let both = async {
        tokio::try_join!(
            pump(&mut a_in, &mut b_out, activity),
            pump(&mut b_in, &mut a_out, activity)
        )
    };
    tokio::select! {
        done = both => done.map(|_| ()),
        () = activity.idle(idle) => activity.over(idle),
    }
}

/// One way of [`joined_until_idle`]: `from` to `to`, each read noted in
/// `activity`.
async fn pump<R, W>(from: &mut R, to: &mut W, activity: &Activity) -> anyhow::Result<()>
where
    R: tokio::io::AsyncRead + Unpin,
    W: tokio::io::AsyncWrite + Unpin,
{
    let mut buf = vec![0u8; PIPE_BUFFER];
    loop {
        let n = from.read(&mut buf).await?;
        if n == 0 {
            link_format::Reported::reported(to.shutdown().await, "shut a stream down");
            return Ok(());
        }
        to.write_all(&buf[..n]).await?;
        activity.crossed();
    }
}

/// A TCP connection to `addr`, which sends each write at once: the proxy
/// passes on what it reads as it comes, so Nagle's algorithm would only
/// hold back a request's last bytes, or a streamed answer's. A far end
/// that's gone without a word (a laptop that slept) is found in minutes,
/// however long a quiet live one may stay.
pub async fn connect_tcp<A: tokio::net::ToSocketAddrs>(addr: A) -> std::io::Result<TcpStream> {
    let stream = TcpStream::connect(addr).await?;
    link_format::Reported::reported(stream.set_nodelay(true), "set a connection's delay");
    link_format::Reported::reported(keep_alive(&stream), "set a connection's keepalive");
    Ok(stream)
}

/// Seconds of quiet before the far end is asked whether it's there,
/// between asks, and the asks that may go unanswered.
const KEEPALIVE_IDLE: libc::c_int = 120;
const KEEPALIVE_EVERY: libc::c_int = 30;
const KEEPALIVE_ASKS: libc::c_int = 5;

#[cfg(target_vendor = "apple")]
const IDLE_OPTION: libc::c_int = libc::TCP_KEEPALIVE;
#[cfg(not(target_vendor = "apple"))]
const IDLE_OPTION: libc::c_int = libc::TCP_KEEPIDLE;

fn keep_alive(stream: &TcpStream) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    for (level, option, value) in [
        (libc::SOL_SOCKET, libc::SO_KEEPALIVE, 1),
        (libc::IPPROTO_TCP, IDLE_OPTION, KEEPALIVE_IDLE),
        (libc::IPPROTO_TCP, libc::TCP_KEEPINTVL, KEEPALIVE_EVERY),
        (libc::IPPROTO_TCP, libc::TCP_KEEPCNT, KEEPALIVE_ASKS),
    ] {
        // SAFETY: the socket is open while `stream` is, and the option
        // is an int of the size given.
        let set = unsafe {
            libc::setsockopt(
                stream.as_raw_fd(),
                level,
                option,
                std::ptr::from_ref(&value).cast(),
                size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
        if set != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

/// What each side of a [`pipe`] reads at once.
const PIPE_BUFFER: usize = 64 * 1024;

/// Copies between `a` and `b` both ways until both are done, 64 KiB at a
/// time: a download crosses two or three of these. A peer that hung up
/// ends it too ([`peer_left`]): what the other side still writes has
/// nowhere to go, and the connection is over, not failed.
pub async fn pipe<A, B>(a: &mut A, b: &mut B) -> std::io::Result<()>
where
    A: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + ?Sized,
    B: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + ?Sized,
{
    match tokio::io::copy_bidirectional_with_sizes(a, b, PIPE_BUFFER, PIPE_BUFFER).await {
        Err(err) if peer_left(&err) => Ok(()),
        piped => piped.map(|_| ()),
    }
}

/// Whether `err` says the peer hung up: written to once it closed its
/// side (`EPIPE`), or its connection reset.
pub fn peer_left(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset
    )
}

/// Whether `socket`'s peer hung up (closed it, or shut both its sides),
/// or it failed: never waits. Linux sets a Unix socket's hang-up only
/// once its peer closed it, or shut both its sides: shutting its writing
/// alone only ends what it reads.
pub fn hung_up(socket: std::os::fd::RawFd) -> bool {
    let mut poll = libc::pollfd {
        fd: socket,
        events: 0,
        revents: 0,
    };
    // SAFETY: one pollfd, valid for the call, and a timeout of 0. A
    // hang-up, an error and a closed descriptor are reported unasked.
    let ready = unsafe { libc::poll(&mut poll, 1, 0) };
    ready > 0 && poll.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0
}

/// How often a peer that shut its writing is checked for leaving.
pub const HANGUP_CHECK: std::time::Duration = std::time::Duration::from_millis(250);

/// Once `socket`'s peer hung up ([`hung_up`]), checked every
/// [`HANGUP_CHECK`].
#[expect(
    clippy::disallowed_methods,
    reason = "polls a socket's hang-up, which nothing announces"
)]
pub async fn until_hung_up(socket: std::os::fd::RawFd) {
    while !hung_up(socket) {
        tokio::time::sleep(HANGUP_CHECK).await;
    }
}

/// Returns once `client` has left, or failed: it gave up on its request.
/// It sends nothing more after the one request it makes, so whatever it
/// does send is dropped. Its end of what it sends is leaving only where
/// that can't be told from shutting its writing (a half-close, after
/// which it still reads the answer); where it can, the socket is then
/// checked, unread, until it's hung up or failed.
pub async fn left<S>(client: &mut S)
where
    S: tokio::io::AsyncRead + super::Hangup + Unpin,
{
    use tokio::io::AsyncReadExt;
    let mut buf = [0u8; 512];
    loop {
        match client.read(&mut buf).await {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => return,
        }
    }
    let Some(socket) = client.hangup_socket() else {
        return;
    };
    until_hung_up(socket).await
}

/// Whether `client` has left already ([`left`]).
pub async fn has_left<S>(client: &mut S) -> bool
where
    S: tokio::io::AsyncRead + super::Hangup + Unpin,
{
    tokio::time::timeout(std::time::Duration::ZERO, left(client))
        .await
        .is_ok()
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncWriteExt;
    use tokio::net::UnixStream;

    /// A connection the proxy opens asks a quiet far end whether it's
    /// there, so one that's gone ends in minutes.
    #[tokio::test]
    async fn a_connection_opened_keeps_alive() {
        use std::os::fd::AsRawFd;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let stream = super::connect_tcp(listener.local_addr().unwrap())
            .await
            .unwrap();
        let get = |level, option| {
            let mut value: libc::c_int = 0;
            let mut length = size_of::<libc::c_int>() as libc::socklen_t;
            // SAFETY: an int, and its size, for an open socket.
            let got = unsafe {
                libc::getsockopt(
                    stream.as_raw_fd(),
                    level,
                    option,
                    std::ptr::from_mut(&mut value).cast(),
                    &mut length,
                )
            };
            assert_eq!(got, 0);
            value
        };
        assert_eq!(get(libc::SOL_SOCKET, libc::SO_KEEPALIVE), 1);
        assert_eq!(get(libc::IPPROTO_TCP, super::IDLE_OPTION), 120);
    }

    /// A peer that hangs up ends a piped connection, never fails it: the
    /// side it left goes on writing (a harness answering a client that
    /// dropped its socket), and the bytes have nowhere to go.
    #[tokio::test]
    async fn a_peer_hanging_up_ends_a_pipe() {
        let (mut client, client_peer) = UnixStream::pair().unwrap();
        let (mut harness, mut harness_peer) = UnixStream::pair().unwrap();
        // The client hangs up; the harness, still open, says one more thing.
        drop(client_peer);
        harness_peer.write_all(b"closing").await.unwrap();
        let piped = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            super::pipe(&mut client, &mut harness),
        )
        .await
        .expect("a hang-up ends the pipe");
        assert!(piped.is_ok(), "{piped:?}");
        drop(harness_peer);
    }
}
