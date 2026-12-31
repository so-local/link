//! An `https://` request through its owner's proxy, which opens a tunnel to
//! the host first. The HTTP client says only that the proxy didn't open it,
//! so the proxy is asked once more by hand, and its reason read.

use std::io::Write;
use std::net::TcpStream;
use std::time::Instant;

use super::*;
use link_sandbox_contract::owner_network::OwnerNetwork;
use reqwest::blocking::{Client, RequestBuilder, Response};
use reqwest::header::AUTHORIZATION;

/// Why a request got no answer.
pub(super) enum Unanswered {
    Failed(reqwest::Error),
    Refused(Refusal),
}

/// A proxy's refusal to open a tunnel.
#[derive(Debug, PartialEq)]
pub(super) struct Refusal {
    status: reqwest::StatusCode,
    /// The proxy's own words, where they say more than the status.
    said: Option<String>,
    /// How many seconds it asks to be left for.
    wait: Option<u64>,
}

impl Refusal {
    /// The refusal as an error of the tool's, `doing` what failed, through
    /// the proxy shown as `proxy`: the proxy's words fenced as its own.
    pub(super) fn error(&self, doing: &str, proxy: &str) -> anyhow::Error {
        let status = match self.said {
            Some(_) => self.status.as_str().to_string(),
            None => self.status.to_string(),
        };
        let wait = crate::said::again_in(self.wait);
        let words =
            format!("{doing} through your proxy {proxy}, which refused it ({status}){wait}");
        match &self.said {
            Some(said) => crate::said::error(&format!("{words}. It said"), proxy, said),
            None => anyhow::anyhow!("{words}"),
        }
    }
}

/// Sends `request` to `url` by `deadline`. Where the proxy it goes through
/// didn't open the way, nothing of it was sent: the proxy is asked why, and
/// where it would open it now, the request is sent once more, and never
/// again.
pub(super) fn send(
    request: RequestBuilder,
    url: &Url,
    deadline: Instant,
) -> Result<Response, Unanswered> {
    let (client, request) = request.build_split();
    let request = request.map_err(Unanswered::Failed)?;
    let again = request.try_clone();
    let failed = match client.execute(request) {
        Ok(response) => return Ok(response),
        Err(err) if without_url(&err).contains("tunnel error") => err,
        Err(err) => return Err(Unanswered::Failed(err)),
    };
    match asked(&client, url, deadline) {
        Ok(Some(refusal)) => Err(Unanswered::Refused(refusal)),
        Ok(None) => match (again, left(deadline)) {
            (Some(mut again), Some(left)) => {
                *again.timeout_mut() = Some(left);
                client.execute(again).map_err(Unanswered::Failed)
            }
            _ => Err(Unanswered::Failed(failed)),
        },
        // The first error stands: this one is only of asking why.
        Err(err) => {
            link_format::aside_failed("ask your proxy why it refused", &format!("{err:#}"));
            Err(Unanswered::Failed(failed))
        }
    }
}

/// The time left until `deadline`, where there's any.
fn left(deadline: Instant) -> Option<Duration> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
}

/// Asks `url`'s proxy for the tunnel to its host and port, as the HTTP
/// client does, and closes it: its refusal, or none where it opened it.
fn asked(client: &Client, url: &Url, deadline: Instant) -> anyhow::Result<Option<Refusal>> {
    let host = url.host_str().context("the URL names no host")?;
    let port = url
        .port_or_known_default()
        .context("the URL names no port")?;
    let network = OwnerNetwork::here();
    let proxy = network
        .proxy_for(url.scheme(), host)
        .context("no proxy is set")?;
    let proxy = match proxy.contains("://") {
        true => proxy.to_string(),
        false => format!("http://{proxy}"),
    };
    let proxy = Url::parse(&proxy).context("the proxy's address doesn't read")?;
    ensure!(proxy.scheme() == "http", "only an http:// proxy is asked");
    let deadline = deadline.min(Instant::now() + crate::limits().connect());
    let time = || left(deadline).context("the proxy took too long to say");
    let name = proxy
        .host_str()
        .context("the proxy's address has no host")?;
    let at = crate::fetching::resolved(
        name.trim_start_matches('[').trim_end_matches(']'),
        proxy
            .port_or_known_default()
            .context("the proxy has no port")?,
        time()?,
    )?;
    let mut stream = reached(&at, deadline)?;
    // The login in its address, as the client itself makes a header of it.
    let login = client
        .get(proxy)
        .build()?
        .headers_mut()
        .remove(AUTHORIZATION);

    stream.set_write_timeout(Some(time()?))?;
    let mut head =
        format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n").into_bytes();
    head.extend_from_slice(format!("User-Agent: {USER_AGENT}\r\n").as_bytes());
    if let Some(login) = &login {
        head.extend_from_slice(b"Proxy-Authorization: ");
        head.extend_from_slice(login.as_bytes());
        head.extend_from_slice(b"\r\n");
    }
    head.extend_from_slice(b"\r\n");
    stream.write_all(&head)?;

    let most = crate::limits().proxy_head_bytes;
    let mut answer = Vec::new();
    let mut chunk = [0; 1024];
    while answer.len() < most && !answer.windows(4).any(|end| end == b"\r\n\r\n") {
        stream.set_read_timeout(Some(time()?))?;
        match stream.read(&mut chunk)? {
            0 => break,
            n => answer.extend_from_slice(&chunk[..n]),
        }
    }
    read(&String::from_utf8_lossy(&answer))
}

/// A connection to the first of `addresses` that takes one by `deadline`,
/// each given its share of the time left.
fn reached(addresses: &[SocketAddr], deadline: Instant) -> anyhow::Result<TcpStream> {
    let mut failed = None;
    for (n, at) in addresses.iter().enumerate() {
        let left = left(deadline).context("the proxy took too long to answer")?;
        match TcpStream::connect_timeout(at, left / (addresses.len() - n) as u32) {
            Ok(stream) => return Ok(stream),
            Err(err) => failed = Some(err),
        }
    }
    Err(failed.map_or_else(
        || anyhow::anyhow!("the proxy resolves to no address"),
        |err| anyhow::Error::from(err).context("reaching the proxy"),
    ))
}

/// The refusal an answer's `head` is, or none where it's no refusal.
fn read(head: &str) -> anyhow::Result<Option<Refusal>> {
    let mut lines = head.lines();
    let mut line = lines.next().unwrap_or_default().splitn(3, ' ');
    ensure!(
        line.next()
            .is_some_and(|version| version.starts_with("HTTP/1.")),
        "the proxy's answer isn't HTTP"
    );
    let status: reqwest::StatusCode = line.next().unwrap_or_default().parse()?;
    if status.is_success() {
        return Ok(None);
    }
    let said = link_format::clean(line.next().unwrap_or_default().trim());
    let said = (!said.is_empty() && status.canonical_reason() != Some(&said)).then_some(said);
    let wait = lines
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("retry-after"))
        // A date is passed over: the refusal is said without it.
        .and_then(|(_, wait)| wait.trim().parse().ok());
    Ok(Some(Refusal { status, said, wait }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A proxy whose name gives an address nothing answers at, as
    /// `localhost` gives `::1`, is reached at its next one.
    #[test]
    fn a_proxys_next_address_is_tried() {
        let dead = link_test_kit::net::HeldNumber::port();
        let dead = SocketAddr::from(([127, 0, 0, 1], dead.port_number()));
        let live = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let live = live.local_addr().map(|at| (at, live)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let stream = reached(&[dead, live.0], deadline).unwrap();
        assert_eq!(stream.peer_addr().unwrap(), live.0);
        assert!(reached(&[dead], deadline).is_err());
        assert!(reached(&[], deadline).is_err());
    }

    /// A proxy's status, its words where they add to it, and its wait are
    /// read, and what isn't an answer is no refusal.
    #[test]
    fn a_proxys_refusal_reads() {
        let refused = |status: u16, said: Option<&str>, wait| {
            Some(Refusal {
                status: reqwest::StatusCode::from_u16(status).unwrap(),
                said: said.map(str::to_string),
                wait,
            })
        };
        let read = |head: &str| super::read(head).unwrap();
        assert_eq!(
            read("HTTP/1.1 429 Too Many Requests\r\nretry-after: 9\r\n\r\n"),
            refused(429, None, Some(9))
        );
        assert_eq!(
            read("HTTP/1.0 403 Not \u{1b}[1mthis host\r\n"),
            refused(403, Some("Not [1mthis host"), None)
        );
        assert_eq!(
            read("HTTP/1.1 503\r\nRetry-After: Wed, 21 Oct 2026 07:28:00 GMT\r\n\r\n"),
            refused(503, None, None)
        );
        assert_eq!(read("HTTP/1.1 200 Connection established\r\n\r\n"), None);
        assert!(super::read("SSH-2.0-x\r\n").is_err());
        assert!(super::read("").is_err());
    }
}
