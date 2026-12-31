//! Connections a route's bridge keeps open between calls to the one host
//! a route reaches (a hosted model's provider, a secret's service: a
//! bot's API), so a model's turn or a bot's call doesn't pay for DNS, TCP
//! and TLS each time, and how an answer is read on one.
//!
//! Each is dialed as any other ([`super::dial::dial_out`]), and belongs to
//! the one caller it was opened for and the upstream it left through
//! ([`WayOut`]), so no two callers' secrets or answers ever share one. One
//! goes back to the pool only when its service is sure to have read its
//! request whole ([`carries_another`]) and its answer was read to its end,
//! with nothing after it; the program's own connection still closes after
//! each answer, as its head says.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::http::{AnswerHead, RequestHead, read_answer_head};
use anyhow::{bail, ensure};
use link_sandbox_bridge::Identity;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// How long a connection waits in the pool, below what providers keep an
/// idle one open.
const IDLE_FOR: Duration = Duration::from_secs(30);
/// The most connections kept for one caller to one host.
const MAX_IDLE: usize = 4;

/// The longest line of a chunked body (a chunk's size, a trailer).
const MAX_LINE: usize = 4096;
/// What an answer's body is read in.
const CHUNK: usize = 64 * 1024;

/// A connection kept: TLS to a route's host.
pub type Kept = tokio_rustls::client::TlsStream<super::dial::Dialed>;

/// Whose a call's connection is, and how it leaves: one is kept for this
/// alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WayOut {
    /// The caller's user on this machine, for a bridge that serves more
    /// than one (the keeper's), whose agents may be named alike.
    user: Option<u32>,
    caller: Identity,
    /// The upstream it leaves through, as a call says it.
    upstream: String,
}

impl WayOut {
    /// `caller`'s, through `upstream`, of a bridge that serves one user.
    pub fn new(caller: &Identity, upstream: &str) -> Self {
        Self {
            user: None,
            caller: caller.clone(),
            upstream: upstream.to_owned(),
        }
    }

    /// It for the caller of user `uid`.
    pub fn of_user(self, uid: u32) -> Self {
        Self {
            user: Some(uid),
            ..self
        }
    }
}

/// A connection kept: whose, to which host, since when.
struct Idle<O> {
    way: WayOut,
    host: String,
    since: Instant,
    conn: O,
}

impl<O> Idle<O> {
    fn is(&self, way: &WayOut, host: &str) -> bool {
        self.host == host && self.way == *way
    }
}

/// Open connections, each its caller's to one host ([`WayOut`]), newest
/// last.
pub struct Pool<O> {
    idle: Mutex<Vec<Idle<O>>>,
}

impl<O: AsyncRead + Unpin> Default for Pool<O> {
    fn default() -> Self {
        Self::new()
    }
}

impl<O: AsyncRead + Unpin> Pool<O> {
    pub const fn new() -> Self {
        Self {
            idle: Mutex::new(Vec::new()),
        }
    }

    /// An open connection to `host` kept for `way`, the newest, if one is
    /// still up.
    pub fn take(&self, way: &WayOut, host: &str) -> Option<O> {
        let mut idle = self.idle.lock().ok()?;
        fresh(&mut idle);
        while let Some(i) = idle.iter().rposition(|kept| kept.is(way, host)) {
            let mut kept = idle.remove(i);
            if still_open(&mut kept.conn) {
                return Some(kept.conn);
            }
        }
        None
    }

    /// Keeps `conn`, to `host`, for `way`'s next call; the oldest of its
    /// own goes when there are [`MAX_IDLE`].
    pub fn put(&self, way: WayOut, host: &str, conn: O) {
        let Ok(mut idle) = self.idle.lock() else {
            return;
        };
        fresh(&mut idle);
        if idle.iter().filter(|kept| kept.is(&way, host)).count() >= MAX_IDLE
            && let Some(i) = idle.iter().position(|kept| kept.is(&way, host))
        {
            idle.remove(i);
        }
        idle.push(Idle {
            way,
            host: host.to_owned(),
            since: Instant::now(),
            conn,
        });
    }
}

/// Closes those kept as long as one is.
fn fresh<O>(idle: &mut Vec<Idle<O>>) {
    let now = Instant::now();
    idle.retain(|kept| now.duration_since(kept.since) < IDLE_FOR);
}

/// Whether an idle connection is still open: nothing to read, and not
/// closed by the other end.
fn still_open<O: AsyncRead + Unpin>(conn: &mut O) -> bool {
    let mut byte = [0u8; 1];
    let mut buf = tokio::io::ReadBuf::new(&mut byte);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    std::pin::Pin::new(conn)
        .poll_read(&mut cx, &mut buf)
        .is_pending()
}

/// A request's body length, from its head: Some when the head says it
/// once (a single `Content-Length`, or none and no `Transfer-Encoding`);
/// None when it doesn't, and the request is the last on its connection.
pub fn request_length(head: &[u8]) -> Option<u64> {
    let request = RequestHead::parse(head).ok()?;
    let mut length = None;
    for header in &request.headers {
        match header.name.as_str() {
            "transfer-encoding" => return None,
            "content-length" => {
                let value = header.value;
                if length.is_some()
                    || value.is_empty()
                    || !value.bytes().all(|b| b.is_ascii_digit())
                {
                    return None;
                }
                length = Some(value.parse().ok()?);
            }
            _ => {}
        }
    }
    Some(length.unwrap_or(0))
}

/// Whether a connection may carry another request after the one `head`
/// starts: its body's length said once ([`request_length`]), and none on
/// a method a service may give no body to. A service that answers a `GET`
/// without reading its body takes what's left for the next request, one
/// the program wrote.
pub fn carries_another(head: &[u8]) -> bool {
    let takes_a_body = RequestHead::parse(head)
        .is_ok_and(|request| matches!(request.method, "POST" | "PUT" | "PATCH"));
    match request_length(head) {
        Some(0) => true,
        Some(_) => takes_a_body,
        None => false,
    }
}

/// Copies exactly `length` bytes of a request's body to `origin`: `rest`
/// (what came with its head) and then what `client` sends. Anything
/// after them is never sent.
pub async fn send_body<C, O>(
    client: &mut C,
    origin: &mut O,
    rest: &[u8],
    length: u64,
) -> anyhow::Result<()>
where
    C: AsyncRead + Unpin,
    O: AsyncWrite + Unpin,
{
    let first = rest
        .len()
        .min(usize::try_from(length).unwrap_or(usize::MAX));
    origin.write_all(&rest[..first]).await?;
    let mut left = length - first as u64;
    let mut buf = vec![0u8; CHUNK];
    while left > 0 {
        let want = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        let n = client.read(&mut buf[..want]).await?;
        ensure!(n > 0, "the connection closed mid-body");
        origin.write_all(&buf[..n]).await?;
        left -= n as u64;
    }
    origin.flush().await?;
    Ok(())
}

/// How an answer's body ends.
#[derive(Debug, PartialEq)]
enum Body {
    None,
    Length(u64),
    Chunked,
    /// When the connection closes.
    Close,
}

/// An answer's head, read.
#[derive(Debug)]
struct Head {
    /// A 1xx, which another head follows.
    informational: bool,
    body: Body,
    /// Whether the connection may carry another request after it.
    keep_alive: bool,
    /// The head for the program: its connection closes after the answer.
    for_client: Vec<u8>,
}

/// `head`, an answer's to a request that's a `HEAD` when `headless`: its
/// answer has no body, whatever length its head names.
fn parse_head(head: &[u8], headless: bool) -> anyhow::Result<Head> {
    let answer = AnswerHead::parse(head).map_err(anyhow::Error::msg)?;
    let (status, version, code) = (answer.status, answer.version, answer.code);
    if code == 101 {
        bail!("an answer switching protocols, never asked for");
    }
    let informational = answer.informational();
    let mut keep_alive = version == "HTTP/1.1";
    let (mut length, mut chunked, mut encoded) = (None, false, false);
    let mut for_client = format!("{status}\r\n");
    for header in &answer.headers {
        let value = header.value;
        match header.name.as_str() {
            "connection" => {
                if value
                    .split(',')
                    .any(|t| t.trim().eq_ignore_ascii_case("close"))
                {
                    keep_alive = false;
                }
                continue;
            }
            "keep-alive" => continue,
            "content-length" => match (length, value.parse::<u64>()) {
                (None, Ok(n)) => length = Some(n),
                (Some(seen), Ok(n)) if seen == n => {}
                // Two lengths, or none that reads: to the connection's end.
                _ => encoded = true,
            },
            "transfer-encoding" => {
                encoded = true;
                chunked = value
                    .rsplit(',')
                    .next()
                    .is_some_and(|t| t.trim().eq_ignore_ascii_case("chunked"));
            }
            _ => {}
        }
        for_client.push_str(header.line);
        for_client.push_str("\r\n");
    }
    let body = if informational || headless || code == 204 || code == 304 {
        Body::None
    } else if chunked {
        Body::Chunked
    } else if let (Some(n), false) = (length, encoded) {
        Body::Length(n)
    } else {
        Body::Close
    };
    // A length beside an encoding, or a body to the connection's end:
    // nothing after it can be told apart.
    if encoded && !(chunked && length.is_none()) || body == Body::Close {
        keep_alive = false;
    }
    let for_client = match informational {
        true => head.to_vec(),
        false => format!("{for_client}Connection: close\r\n\r\n").into_bytes(),
    };
    Ok(Head {
        informational,
        body,
        keep_alive,
        for_client,
    })
}

/// Reads `origin`'s answer to the request `asked` starts and passes it to
/// `client` as it comes, its head saying the connection closes after it. Whether `origin` can carry
/// another request: the answer read to its end, and nothing after it.
/// When no answer comes, `client` gets a 502 saying so, and that `origin`
/// may have done what a request other than a read asked. The caller gets why.
pub async fn answer<O, C>(
    origin: &mut O,
    client: &mut C,
    host: &str,
    asked: &[u8],
) -> anyhow::Result<bool>
where
    O: AsyncRead + Unpin,
    C: AsyncWrite + Unpin,
{
    let headless = asked.starts_with(b"HEAD ");
    let mut buf = Vec::new();
    let mut first = true;
    loop {
        let (head, rest) = match read_answer_head(origin, buf).await {
            Ok(read) => read,
            Err(err) => {
                if first {
                    let next = match asked.starts_with(b"GET ") || asked.starts_with(b"HEAD ") {
                        true => "try again",
                        false => {
                            "whether it did what was asked is unknown: check before you ask again"
                        }
                    };
                    let body = format!("Link's sandbox: {host} didn't answer: {next}\n");
                    let _ = client
                        .write_all(
                            format!(
                                "HTTP/1.1 502 Bad Gateway\r\nContent-Type: text/plain\r\n\
                                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                                body.len()
                            )
                            .as_bytes(),
                        )
                        .await;
                }
                return Err(err);
            }
        };
        first = false;
        let head = parse_head(&head, headless)?;
        client.write_all(&head.for_client).await?;
        if head.informational {
            buf = rest;
            continue;
        }
        let whole = copy_body(origin, client, rest, head.body).await?;
        client.flush().await?;
        return Ok(whole && head.keep_alive);
    }
}

/// Copies an answer's body, `rest` of it read already, to `client`.
/// Whether it ended where its head said, with nothing after it.
async fn copy_body<O, C>(
    origin: &mut O,
    client: &mut C,
    rest: Vec<u8>,
    body: Body,
) -> anyhow::Result<bool>
where
    O: AsyncRead + Unpin,
    C: AsyncWrite + Unpin,
{
    match body {
        Body::None => Ok(rest.is_empty()),
        Body::Close => {
            client.write_all(&rest).await?;
            tokio::io::copy(origin, client).await?;
            Ok(false)
        }
        Body::Length(length) => {
            let first = rest
                .len()
                .min(usize::try_from(length).unwrap_or(usize::MAX));
            client.write_all(&rest[..first]).await?;
            let mut left = length - first as u64;
            let mut buf = vec![0u8; CHUNK];
            while left > 0 {
                let want = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
                let n = origin.read(&mut buf[..want]).await?;
                ensure!(n > 0, "the answer ended early");
                client.write_all(&buf[..n]).await?;
                left -= n as u64;
            }
            Ok(first == rest.len())
        }
        Body::Chunked => {
            let mut chunks = Chunks::default();
            if let Some(end) = chunks.feed(&rest)? {
                client.write_all(&rest[..end]).await?;
                return Ok(end == rest.len());
            }
            client.write_all(&rest).await?;
            // One buffer for every read: a streamed answer is many small
            // reads, and none clears 64 KiB first.
            let mut buf = vec![0u8; CHUNK];
            loop {
                let n = origin.read(&mut buf).await?;
                ensure!(n > 0, "the answer ended early");
                let data = &buf[..n];
                if let Some(end) = chunks.feed(data)? {
                    client.write_all(&data[..end]).await?;
                    return Ok(end == n);
                }
                client.write_all(data).await?;
            }
        }
    }
}

/// Where a chunked body is: in a line (a chunk's size, the end of its
/// data, a trailer), or in a chunk's data.
#[derive(Debug, Default)]
enum Part {
    #[default]
    Size,
    Data(u64),
    DataEnd,
    Trailers,
}

/// A chunked body, followed as it's read, to find its end.
#[derive(Debug, Default)]
struct Chunks {
    part: Part,
    line: Vec<u8>,
}

impl Chunks {
    /// Follows `data`, the body's next bytes: where in it the body ends,
    /// if it does.
    fn feed(&mut self, data: &[u8]) -> anyhow::Result<Option<usize>> {
        let mut i = 0;
        while i < data.len() {
            if let Part::Data(left) = &mut self.part {
                let take = (*left).min((data.len() - i) as u64);
                i += take as usize;
                *left -= take;
                if *left == 0 {
                    self.part = Part::DataEnd;
                }
                continue;
            }
            let byte = data[i];
            i += 1;
            if byte != b'\n' {
                self.line.push(byte);
                ensure!(
                    self.line.len() <= MAX_LINE,
                    "a chunked body's line over 4 KiB"
                );
                continue;
            }
            let mut line = std::mem::take(&mut self.line);
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            self.part = match self.part {
                Part::Size => {
                    let size = line.split(|b| *b == b';').next().unwrap_or_default();
                    let size = std::str::from_utf8(size).unwrap_or_default().trim();
                    ensure!(
                        !size.is_empty()
                            && size.len() <= 15
                            && size.bytes().all(|b| b.is_ascii_hexdigit()),
                        "a chunk without a size"
                    );
                    match u64::from_str_radix(size, 16)? {
                        0 => Part::Trailers,
                        n => Part::Data(n),
                    }
                }
                Part::DataEnd => {
                    ensure!(line.is_empty(), "a chunk longer than it said");
                    Part::Size
                }
                Part::Trailers if line.is_empty() => return Ok(Some(i)),
                Part::Trailers => Part::Trailers,
                Part::Data(_) => unreachable!("data is read above"),
            };
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GET: &[u8] = b"GET / HTTP/1.1\r\n\r\n";

    #[test]
    fn a_chunked_body_ends_where_it_says_however_it_arrives() {
        let body =
            b"4\r\nWiki\r\n6;ext=1\r\npedia \r\nE\r\nin \r\n\r\nchunks.\r\n0\r\nX-T: 1\r\n\r\n";
        for split in 0..body.len() {
            let mut chunks = Chunks::default();
            let (a, b) = body.split_at(split);
            let mut after = b.to_vec();
            after.extend_from_slice(b"HTTP/1.1");
            let end = match chunks.feed(a).unwrap() {
                Some(end) => end,
                None => split + chunks.feed(&after).unwrap().expect("its end"),
            };
            assert_eq!(end, body.len(), "split at {split}");
        }
        for bad in [&b"zz\r\n"[..], b"4\r\nWikiX\r\n", b"\r\n"] {
            assert!(Chunks::default().feed(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn an_answer_head_says_how_its_body_ends() {
        let head = |h: &str| parse_head(h.as_bytes(), false).unwrap();
        let got = head("HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: keep-alive\r\n\r\n");
        assert_eq!((got.body, got.keep_alive), (Body::Length(5), true));
        assert_eq!(
            got.for_client,
            b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\n"
        );
        let got = head("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n");
        assert_eq!((got.body, got.keep_alive), (Body::Chunked, true));
        let got = head("HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\n");
        assert!(!got.keep_alive);
        let got = head("HTTP/1.1 200 OK\r\n\r\n");
        assert_eq!((got.body, got.keep_alive), (Body::Close, false));
        let got =
            head("HTTP/1.1 200 OK\r\nContent-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n");
        assert_eq!((got.body, got.keep_alive), (Body::Chunked, false));
        let got = head("HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Length: 6\r\n\r\n");
        assert_eq!((got.body, got.keep_alive), (Body::Close, false));
        let got = head("HTTP/1.0 200 OK\r\nContent-Length: 5\r\n\r\n");
        assert!(!got.keep_alive);
        let got = head("HTTP/1.1 204 No Content\r\n\r\n");
        assert_eq!((got.body, got.keep_alive), (Body::None, true));
        // To a `HEAD`, what its body would have been is only said.
        for said in ["Content-Length: 5", "Transfer-Encoding: chunked"] {
            let answer = format!("HTTP/1.1 200 OK\r\n{said}\r\n\r\n");
            let got = parse_head(answer.as_bytes(), true).unwrap();
            assert_eq!((got.body, got.keep_alive), (Body::None, true), "{said}");
        }
        assert!(head("HTTP/1.1 100 Continue\r\n\r\n").informational);
        assert!(parse_head(b"HTTP/1.1 101 Switching\r\n\r\n", false).is_err());
    }

    #[test]
    fn a_request_says_its_length_once_or_is_the_last() {
        assert_eq!(request_length(b"GET / HTTP/1.1\r\nX: y\r\n\r\n"), Some(0));
        assert_eq!(
            request_length(b"POST / HTTP/1.1\r\ncontent-length: 12\r\n\r\n"),
            Some(12)
        );
        for last in [
            &b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n"[..],
            b"POST / HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 1\r\n\r\n",
            b"POST / HTTP/1.1\r\nContent-Length: +1\r\n\r\n",
            b"POST / HTTP/1.1\r\nContent-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n",
        ] {
            assert_eq!(
                request_length(last),
                None,
                "{:?}",
                String::from_utf8_lossy(last)
            );
        }
    }

    /// A connection is its caller's alone: another agent, another service
    /// or owner of its agent, another user's agent named alike, another
    /// way out and another host each open their own.
    #[test]
    fn a_kept_connection_is_its_callers_alone() {
        let who = |agent: &str, service: &str, owner: &str| Identity {
            agent: agent.into(),
            service: service.into(),
            owner: owner.into(),
            teams: Vec::new(),
        };
        let mine = WayOut::new(&who("one", "s", "me"), "direct");
        let pool = Pool::new();
        let (conn, _held) = tokio::io::duplex(8);
        pool.put(mine.clone(), "h", conn);
        for (other, host) in [
            (WayOut::new(&who("two", "s", "me"), "direct"), "h"),
            (WayOut::new(&who("one", "t", "me"), "direct"), "h"),
            (WayOut::new(&who("one", "s", "you"), "direct"), "h"),
            (
                WayOut::new(&who("one", "s", "me"), "http://10.0.0.1:3128"),
                "h",
            ),
            (mine.clone().of_user(501), "h"),
            (mine.clone(), "g"),
        ] {
            assert!(pool.take(&other, host).is_none(), "{other:?} {host}");
        }
        assert!(pool.take(&mine, "h").is_some());
        let (conn, _held) = tokio::io::duplex(8);
        pool.put(mine.clone().of_user(501), "h", conn);
        assert!(pool.take(&mine.clone().of_user(502), "h").is_none());
        assert!(pool.take(&mine.of_user(501), "h").is_some());
    }

    #[test]
    fn a_connection_carries_another_once_its_request_was_surely_read() {
        for (request, carries) in [
            ("GET / HTTP/1.1\r\n\r\n", true),
            ("DELETE / HTTP/1.1\r\nContent-Length: 0\r\n\r\n", true),
            ("POST / HTTP/1.1\r\nContent-Length: 2\r\n\r\n", true),
            ("PUT / HTTP/1.1\r\nContent-Length: 2\r\n\r\n", true),
            ("PATCH / HTTP/1.1\r\nContent-Length: 2\r\n\r\n", true),
            ("GET / HTTP/1.1\r\nContent-Length: 2\r\n\r\n", false),
            ("HEAD / HTTP/1.1\r\nContent-Length: 2\r\n\r\n", false),
            ("DELETE / HTTP/1.1\r\nContent-Length: 2\r\n\r\n", false),
            (
                "POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
                false,
            ),
        ] {
            assert_eq!(carries_another(request.as_bytes()), carries, "{request:?}");
        }
    }

    #[tokio::test]
    async fn an_answer_read_to_its_end_leaves_its_connection_for_the_next() {
        let way = WayOut::new(&Identity::default(), "direct");
        let pool = Pool::new();
        let (mut origin, mut server) = tokio::io::duplex(64 * 1024);
        server
            .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhi\r\n0\r\n\r\n")
            .await
            .unwrap();
        let mut client = Vec::new();
        assert!(answer(&mut origin, &mut client, "h", GET).await.unwrap());
        let client = String::from_utf8(client).unwrap();
        assert!(client.contains("Connection: close\r\n"), "{client}");
        assert!(client.ends_with("2\r\nhi\r\n0\r\n\r\n"), "{client}");
        pool.put(way.clone(), "h", origin);
        let origin = pool.take(&way, "h").expect("still open");
        assert!(pool.take(&way, "h").is_none());
        // Closed by the other end while it waited: never handed out.
        pool.put(way.clone(), "h", origin);
        drop(server);
        assert!(pool.take(&way, "h").is_none());
        // More than it said: not kept.
        let (mut origin, mut server) = tokio::io::duplex(64 * 1024);
        server
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhiHTTP/1.1 200 OK")
            .await
            .unwrap();
        let mut client = Vec::new();
        assert!(!answer(&mut origin, &mut client, "h", GET).await.unwrap());
        // Nothing at all: a 502 for the program.
        let (mut origin, server) = tokio::io::duplex(64);
        drop(server);
        let mut client = Vec::new();
        assert!(answer(&mut origin, &mut client, "h", GET).await.is_err());
        assert!(client.starts_with(b"HTTP/1.1 502"));
        // It took a request to do something, so it may have done it.
        let (mut origin, server) = tokio::io::duplex(64);
        drop(server);
        let mut client = Vec::new();
        let post = b"POST / HTTP/1.1\r\n\r\n";
        assert!(answer(&mut origin, &mut client, "h", post).await.is_err());
        let said = String::from_utf8(client).unwrap();
        assert!(said.contains("is unknown: check before"), "{said}");
    }

    /// A program is told that nothing answered in fixed words: how is for
    /// the caller's log.
    #[tokio::test]
    async fn no_answer_is_told_in_fixed_words() {
        struct Broken;
        impl AsyncRead for Broken {
            fn poll_read(
                self: std::pin::Pin<&mut Self>,
                _: &mut std::task::Context<'_>,
                _: &mut tokio::io::ReadBuf<'_>,
            ) -> std::task::Poll<std::io::Result<()>> {
                std::task::Poll::Ready(Err(std::io::Error::other("tls: /outside/roots.pem")))
            }
        }
        let mut told = Vec::new();
        let err = answer(&mut Broken, &mut told, "h", GET).await.unwrap_err();
        let told = String::from_utf8(told).unwrap();
        assert!(
            told.ends_with("Link's sandbox: h didn't answer: try again\n"),
            "{told}"
        );
        assert!(format!("{err:#}").contains("/outside/roots.pem"), "{err:#}");
    }
}
