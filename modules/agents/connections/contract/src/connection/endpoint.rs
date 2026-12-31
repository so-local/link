use super::*;
use crate::constants::{STARTED_LOOK, STARTED_LOOK_MOST};

/// The longest wait for the next piece of what an endpoint answers a
/// request with. A turn's answer has none ([`crate::acp`]).
const ANSWER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

/// The longest wait to connect to the harness's endpoint.
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// What a message says beside its text: who it's from, with its hops,
/// the tools its conversation is narrowed to, the model it runs on, and
/// a subagent's parent conversation.
#[derive(Clone, Copy, Default)]
pub(super) struct Sent<'a> {
    pub(super) receipts: bool,
    pub(super) delivery: Option<&'a link_interactions_contract::TransportEventId>,
    pub(super) occurrence: Option<&'a link_interactions_contract::ScheduledOccurrence>,
    pub(super) parent: Option<&'a str>,
    pub(super) from: Option<Speaker<'a>>,
    pub(super) tools: Option<&'a [String]>,
    pub(super) model: Option<&'a str>,
    /// The most its message stands ([`crate::acp::Said::standing`]): a
    /// firing's, which its schedule or subagent recorded.
    pub(super) standing: Option<link_agent_identity::access::Standing>,
    /// The number the message was made under ([`crate::acp::Said::number`]).
    pub(super) number: link_interactions::stops::Number,
    /// The call that made it ([`crate::acp::Said::made`]).
    pub(super) made: Option<&'a crate::acp::Made>,
    /// What it does while a turn runs. None: as the harness's settings say.
    pub(super) busy: Option<link_agent_state_protocol::steering::Busy>,
    /// Whether whoever sends it knows others write in its conversation, or
    /// in the one that set it off ([`Bridge::shares`]).
    pub(super) shared: bool,
}

/// The body of each request on an endpoint's connection.
type Body = http_body_util::Full<hyper::body::Bytes>;

/// A WebSocket to the harness's ACP ([`crate::acp::ACP_PATH`]), on a
/// connection of its own to this machine's loopback (never through a
/// proxy): proved first, with [`Bridge::proof`], and opened with the
/// agent's headers and key on that same connection, so whatever else
/// took the port (while the harness started, or restarted) gets
/// neither. A connection closed before it opens is tried again, as a
/// refused one is: a harness starting again lets its port's connections
/// go until it's up.
#[expect(
    clippy::disallowed_methods,
    reason = "retries while what holds the port starts"
)]
pub(super) async fn upgraded(bridge: &Bridge) -> anyhow::Result<crate::acp::Socket> {
    let began = tokio::time::Instant::now();
    loop {
        match opened(bridge).await? {
            Opened::Open(socket) => return Ok(*socket),
            // A harness stopping proves itself, then lets the connection
            // go as it's opened. Nothing of a message was sent.
            Opened::Closed(_) if began.elapsed() < crate::constants::WAKING => {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            Opened::Closed(err) => anyhow::bail!("reaching the agent: {err}"),
        }
    }
}

/// What opening the harness's ACP once came to, when it wasn't refused.
enum Opened {
    Open(Box<crate::acp::Socket>),
    /// The connection closed before the harness answered: it has nothing.
    Closed(hyper::Error),
}

/// Opens the harness's ACP on one connection ([`upgraded`]).
async fn opened(bridge: &Bridge) -> anyhow::Result<Opened> {
    use tokio_tungstenite::tungstenite::{handshake::client::generate_key, protocol::Role};
    let (mut sender, endpoint) = reached(bridge, true).await?;
    let request = headed(hyper::Request::get(crate::acp::ACP_PATH), bridge, &endpoint)
        .header(hyper::header::CONNECTION, "upgrade")
        .header(hyper::header::UPGRADE, "websocket")
        .header(hyper::header::SEC_WEBSOCKET_VERSION, "13")
        .header(hyper::header::SEC_WEBSOCKET_KEY, generate_key())
        .body(Body::default())?;
    if let Err(err) = sender.ready().await {
        return Ok(Opened::Closed(err));
    }
    let mut response =
        match tokio::time::timeout(CONNECT_TIMEOUT, sender.send_request(request)).await {
            Err(_) => anyhow::bail!("the agent didn't answer"),
            Ok(Ok(response)) => response,
            Ok(Err(err)) if closed(&err) => return Ok(Opened::Closed(err)),
            Ok(Err(err)) => anyhow::bail!("reaching the agent: {err}"),
        };
    let status = response.status();
    if status != hyper::StatusCode::SWITCHING_PROTOCOLS {
        let body = match read_all(&mut response).await {
            Ok(body) => body,
            Err(err) => format!("its answer couldn't be read: {err:#}").into_bytes(),
        };
        return Err(anyhow::Error::new(Refused::of(status.as_u16(), &body)));
    }
    let upgraded = hyper::upgrade::on(response)
        .await
        .map_err(|err| anyhow::anyhow!("reaching the agent: {err}"))?;
    let socket = tokio_tungstenite::WebSocketStream::from_raw_socket(
        hyper_util::rt::TokioIo::new(upgraded),
        Role::Client,
        Some(
            tokio_tungstenite::tungstenite::protocol::WebSocketConfig::default()
                .max_message_size(Some(crate::constants::ACP_MESSAGE_MOST))
                .max_frame_size(Some(crate::constants::ACP_MESSAGE_MOST)),
        ),
    )
    .await;
    Ok(Opened::Open(Box::new(socket)))
}

/// Whether `err` is a connection that closed before its answer began.
fn closed(err: &hyper::Error) -> bool {
    use std::io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset};
    let reset = std::error::Error::source(err)
        .and_then(|source| source.downcast_ref::<std::io::Error>())
        .is_some_and(|err| matches!(err.kind(), BrokenPipe | ConnectionAborted | ConnectionReset));
    reset || err.is_canceled() || err.is_closed() || err.is_incomplete_message()
}

/// A connection to the harness's endpoint, on this machine's loopback
/// (never through a proxy): with [`Bridge::proof`], one that first
/// proved it's the harness ([`prove`]), so the key and the message go on
/// that same connection and whatever else took the port (while the
/// harness started, or restarted) gets neither. A connection closed
/// before it answers is tried again, as a refused one is: a harness
/// starting again lets its port's connections go until it's up. With
/// `upgrades`, it may be upgraded to another protocol.
#[expect(
    clippy::disallowed_methods,
    reason = "retries while what holds the port starts"
)]
async fn reached(
    bridge: &Bridge,
    upgrades: bool,
) -> anyhow::Result<(hyper::client::conn::http1::SendRequest<Body>, Endpoint)> {
    let endpoint = endpoint_parts(&bridge.endpoint)?;
    let (authority, port) = (&endpoint.authority, endpoint.reach.to_string());
    let started = tokio::time::Instant::now();
    let sender = loop {
        let stream = tokio::time::timeout(CONNECT_TIMEOUT, connect_starting(&endpoint.reach))
            .await
            .map_err(|_| anyhow::anyhow!("reaching the agent: no answer on {port}"))?
            .map_err(unreached)?;
        let (mut sender, connection) =
            hyper::client::conn::http1::handshake::<_, Body>(hyper_util::rt::TokioIo::new(stream))
                .await
                .map_err(|err| anyhow::anyhow!("reaching the agent: {err}"))?;
        // Driven while the message is answered; it ends when `sender` and
        // the answer are dropped.
        tokio::spawn(async move {
            let _ = match upgrades {
                true => connection.with_upgrades().await,
                false => connection.await,
            };
        });
        if !bridge.proof {
            break sender;
        }
        match prove(&mut sender, authority, bridge, &port).await? {
            Asked::Proved => break sender,
            // What held the port let the connection go unanswered: a
            // sandbox's proxy with no harness behind it yet, or a harness
            // ending as another starts. The next connection may reach it,
            // and nothing was sent, so it has as long as one woken.
            Asked::Closed if started.elapsed() < crate::constants::WAKING => {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            Asked::Closed => anyhow::bail!(
                "what answers on the agent's {port} couldn't prove it's its harness: each \
                 connection closed unanswered, and nothing was sent to it"
            ),
        }
    };
    Ok((sender, endpoint))
}

/// That nothing listens at the agent's endpoint: its connection refused,
/// or its socket not there, once a harness starting has had its time. The
/// agent isn't running, so a caller names the start that runs it.
#[derive(Debug)]
pub struct Unreached(pub std::io::Error);

impl std::fmt::Display for Unreached {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "reaching the agent: {}", self.0)
    }
}

impl std::error::Error for Unreached {}

/// That what answers on the agent's port, named here, couldn't prove it
/// holds the agent's key: another program's, or the harness of a start that
/// ended before this key was made. The next start gives both sides one.
#[derive(Debug)]
pub struct Unproved(pub String);

impl std::fmt::Display for Unproved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "what answers on the agent's {} isn't its harness (it couldn't prove it holds the \
             agent's key): nothing was sent to it",
            self.0
        )
    }
}

impl std::error::Error for Unproved {}

/// What the endpoint answers, as JSON, when it won't open the harness's
/// ACP: `{"error": {"message", "told"?}}`. A harness says only why; what
/// relays to a harness on another machine says too what the person in the
/// chat is told when it can't reach it. Both sides read and write this
/// one shape.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refusal {
    pub error: Refused,
}

/// Why the endpoint wouldn't open the harness's ACP, with its status:
/// `message` for the bridge's log, and `told`, when the endpoint says it,
/// what the person in the chat is told ([`crate::couldnt_answer`]):
/// what failed, whose fault it is and what to do.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refused {
    /// The answer's HTTP status, as the bridge read it.
    #[serde(skip)]
    pub status: u16,
    /// Why, for the bridge's log.
    pub message: String,
    /// What the person in the chat is told; none, the bridge's own words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub told: Option<String>,
}

impl Refused {
    /// The endpoint's refusal with `status` and `body`: a [`Refusal`],
    /// or why in its own words, cleaned, when it isn't one.
    fn of(status: u16, body: &[u8]) -> Self {
        match serde_json::from_slice::<Refusal>(body) {
            Ok(Refusal { error }) => Self {
                status,
                message: link_format::clean(&error.message),
                told: error
                    .told
                    .map(|told| {
                        link_format::clean(&told)
                            .chars()
                            .take(crate::constants::TOLD_MAX)
                            .collect()
                    })
                    .filter(|told: &String| !told.trim().is_empty()),
            },
            Err(_) => Self {
                status,
                message: link_format::clean(&String::from_utf8_lossy(body))
                    .chars()
                    .take(crate::constants::TOLD_MAX)
                    .collect(),
                told: None,
            },
        }
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let reason = hyper::StatusCode::from_u16(self.status)
            .ok()
            .and_then(|status| status.canonical_reason())
            .unwrap_or_default();
        write!(f, "the agent answered {} {reason}", self.status)?;
        match self.message.trim() {
            "" => Ok(()),
            message => write!(f, " {message}"),
        }
    }
}

impl std::error::Error for Refused {}

/// A failed connection to the endpoint, an [`Unreached`] where nothing
/// listens there.
fn unreached(err: std::io::Error) -> anyhow::Error {
    match err.kind() {
        std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound => {
            anyhow::Error::new(Unreached(err))
        }
        _ => anyhow::anyhow!("reaching the agent: {err}"),
    }
}

/// `request` with what every request to the endpoint carries: its host,
/// the agent's name and ID, and its key.
fn headed(
    mut request: hyper::http::request::Builder,
    bridge: &Bridge,
    endpoint: &Endpoint,
) -> hyper::http::request::Builder {
    request = request.header(hyper::header::HOST, &endpoint.authority);
    if !bridge.agent.is_empty() {
        request = request.header(AGENT_HEADER, &bridge.agent);
    }
    let identity = bridge.identity();
    if !identity.agent.is_empty() {
        request = request.header(AGENT_ID_HEADER, &identity.agent);
    }
    if !bridge.key.is_empty() {
        let bearer = bridge.key.expose_map(|key| format!("Bearer {key}"));
        request = request.header(hyper::header::AUTHORIZATION, bearer.expose().as_str());
    }
    request
}

/// What a challenge on a connection came to, when it wasn't refused.
enum Asked {
    /// The harness proved it holds the key.
    Proved,
    /// The connection closed before any answer: nothing was proved, and
    /// nothing but the challenge was sent.
    Closed,
}

/// Asks what answers on `sender`'s connection to prove it holds the
/// bridge's key, for its agent: a random challenge, answered with
/// [`crate::harness::endpoint_proof`]. An error, before anything else is
/// sent, when an answer comes without it.
async fn prove(
    sender: &mut hyper::client::conn::http1::SendRequest<Body>,
    authority: &str,
    bridge: &Bridge,
    port: &str,
) -> anyhow::Result<Asked> {
    let key = &bridge.key;
    let challenge = link_files::random_token()?;
    let mut request = hyper::Request::get(crate::harness::PROOF_PATH)
        .header(hyper::header::HOST, authority)
        .header(crate::harness::CHALLENGE_HEADER, &challenge);
    if !bridge.agent.is_empty() {
        request = request.header(AGENT_HEADER, &bridge.agent);
    }
    let identity = bridge.identity();
    if !identity.agent.is_empty() {
        request = request.header(AGENT_ID_HEADER, &identity.agent);
    }
    let request = request.body(Body::default())?;
    let asked = async {
        let Ok(mut response) = sender.send_request(request).await else {
            return anyhow::Ok(None);
        };
        let proof = response
            .headers()
            .get(crate::harness::PROOF_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        // Read whole, so the connection is ready for the message.
        read_all(&mut response).await?;
        anyhow::Ok(Some(proof.filter(|_| response.status().is_success())))
    };
    // An agent asleep is woken by its door, which holds this connection
    // until its harness answers or `WAKING` passes, then closes it: its
    // answer is waited for as long, never taken for an impostor's sooner.
    let proof = match tokio::time::timeout(crate::constants::WAKING, asked).await {
        Ok(Ok(None)) => return Ok(Asked::Closed),
        answered => answered.ok().and_then(Result::ok).flatten().flatten(),
    };
    if !proof.is_some_and(|proof| crate::harness::proof_matches(key, &challenge, &proof)) {
        return Err(Unproved(port.to_string()).into());
    }
    Ok(Asked::Proved)
}

/// A connection to the agent's endpoint, tried again while it's
/// refused: an agent woken from idle is starting, its port let go by the
/// bridge a moment before its harness takes it. The caller bounds how
/// long ([`CONNECT_TIMEOUT`]).
#[expect(
    clippy::disallowed_methods,
    reason = "retries while what holds the port starts"
)]
async fn connect_starting(reach: &Reach) -> std::io::Result<Box<dyn Stream>> {
    use tokio::io::AsyncWriteExt;
    let started = std::time::Instant::now();
    loop {
        let connected: std::io::Result<Box<dyn Stream>> = match reach {
            Reach::Port(port) => tokio::net::TcpStream::connect(("127.0.0.1", *port))
                .await
                .map(|s| Box::new(s) as Box<dyn Stream>),
            Reach::Socket { path, port } => match connect_socket(path).await {
                // A sandbox's `in.sock` takes the port inside first.
                Ok(mut socket) => match port {
                    Some(port) => socket.write_u16(*port).await.map(|()| socket),
                    None => Ok(socket),
                }
                .map(|s| Box::new(s) as Box<dyn Stream>),
                Err(err) => Err(err),
            },
        };
        match connected {
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound
                ) && started.elapsed() < STARTING =>
            {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            connected => return connected,
        }
    }
}

/// A connection to the endpoint's socket at `path`, as that socket
/// itself: never through a link put in its place, only to a socket owned
/// by its folder's owner, and only when what listens on it runs as that
/// owner (its peer's credentials). Whoever writes the socket's folder (a
/// sandbox's own, say) could otherwise point a connection, and the key
/// and message after it, at any socket the caller may reach. Linux opens
/// the path without following it and connects through the open file, so
/// nothing swapped in between is reached.
async fn connect_socket(path: &std::path::Path) -> std::io::Result<tokio::net::UnixStream> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let not_its = || {
        std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!("{} isn't the endpoint's socket", path.display()),
        )
    };
    let folder = path.parent().ok_or_else(not_its)?;
    let owner = std::fs::metadata(folder)?.uid();
    #[cfg(target_os = "linux")]
    let stream = {
        use std::os::fd::{AsRawFd, FromRawFd};
        let c_path =
            std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).map_err(|_| not_its())?;
        // SAFETY: a NUL-ended path; the descriptor it gives is owned below.
        let fd = unsafe {
            libc::open(
                c_path.as_ptr(),
                libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: `fd` was just opened, and is this file's alone.
        let file = unsafe { std::fs::File::from_raw_fd(fd) };
        let meta = file.metadata()?;
        if !meta.file_type().is_socket() || meta.uid() != owner {
            return Err(not_its());
        }
        tokio::net::UnixStream::connect(format!("/proc/self/fd/{}", file.as_raw_fd())).await?
    };
    #[cfg(not(target_os = "linux"))]
    let stream = {
        let meta = std::fs::symlink_metadata(path)?;
        if !meta.file_type().is_socket() || meta.uid() != owner {
            return Err(not_its());
        }
        tokio::net::UnixStream::connect(path).await?
    };
    if stream.peer_cred()?.uid() != owner {
        return Err(not_its());
    }
    Ok(stream)
}

/// A connection to an endpoint, over TCP or a Unix socket.
trait Stream: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}

impl<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> Stream for S {}

/// How long a refused connection to an agent is tried again: what holds
/// its port, a door or a sandbox's proxy, takes it within that. One closed
/// unanswered has [`crate::constants::WAKING`].
const STARTING: std::time::Duration = std::time::Duration::from_secs(5);

/// The longest answer read whole (an error's, or one not streamed), and
/// the longest streamed answer, or line of one.
pub(super) const MAX_WHOLE: usize = 16 << 20;

/// The rest of `response`'s body, at most [`MAX_WHOLE`] bytes.
pub(super) async fn read_all(
    response: &mut hyper::Response<hyper::body::Incoming>,
) -> anyhow::Result<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(chunk) = next_chunk(response).await? {
        anyhow::ensure!(
            body.len() + chunk.len() <= MAX_WHOLE,
            "the agent's answer is over {} MB",
            MAX_WHOLE >> 20
        );
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// The next piece of `response`'s body, waiting at most
/// [`ANSWER_TIMEOUT`] for it; none at its end.
pub(super) async fn next_chunk(
    response: &mut hyper::Response<hyper::body::Incoming>,
) -> anyhow::Result<Option<hyper::body::Bytes>> {
    use http_body_util::BodyExt;
    loop {
        let frame = tokio::time::timeout(ANSWER_TIMEOUT, response.body_mut().frame())
            .await
            .map_err(|_| anyhow::anyhow!("the agent stopped answering"))?;
        match frame {
            None => return Ok(None),
            Some(frame) => {
                if let Ok(data) = frame?.into_data() {
                    return Ok(Some(data));
                }
            }
        }
    }
}

/// An endpoint reached over a Unix socket in place of a port on this
/// machine's loopback: `unix:<path>`, the socket at `<path>` speaking
/// HTTP itself, or `unix:<path>:<port>`, a sandbox's `in.sock` (in its
/// proxy's folder), told `<port>`, the endpoint's port inside, first
/// (two bytes), as its proxy would. Requests go to the same paths
/// (`/v1/chat/completions`), and no port on this machine's loopback is
/// used. The socket is reached as itself, never through a link, and
/// only when it and what listens on it are its folder's owner's
/// (`connect_socket`).
pub const UNIX_ENDPOINT: &str = "unix:";

/// Where an endpoint is reached.
enum Reach {
    /// This machine's loopback, at this port.
    Port(u16),
    /// A Unix socket, told the port inside first when there is one.
    Socket {
        path: std::path::PathBuf,
        port: Option<u16>,
    },
}

impl std::fmt::Display for Reach {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Reach::Port(port) => write!(f, "port {port}"),
            Reach::Socket { path, port: None } => write!(f, "socket {}", path.display()),
            Reach::Socket {
                path,
                port: Some(port),
            } => write!(f, "port {port}, through {}", path.display()),
        }
    }
}

/// An endpoint, from its address: where it's reached, and its
/// `host:port`.
struct Endpoint {
    reach: Reach,
    authority: String,
}

/// An endpoint's parts, from its address
/// ([`crate::harness::endpoint_port`], or [`UNIX_ENDPOINT`]'s).
fn endpoint_parts(url: &str) -> anyhow::Result<Endpoint> {
    if let Some(rest) = url.strip_prefix(UNIX_ENDPOINT) {
        let (path, port) = match rest.rsplit_once(':') {
            Some((path, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
                let port: u16 = port
                    .parse()
                    .map_err(|_| anyhow::anyhow!("{url:?} has no port"))?;
                anyhow::ensure!(port >= 1024, "{url:?} isn't an unprivileged port");
                (path, Some(port))
            }
            _ => (rest, None),
        };
        anyhow::ensure!(
            path.starts_with('/') && !path.chars().any(char::is_control),
            "{url:?} isn't a socket's absolute path (unix:/<path>[:<port>])"
        );
        let authority = port.map_or("localhost".to_string(), |port| format!("127.0.0.1:{port}"));
        return Ok(Endpoint {
            reach: Reach::Socket {
                path: path.into(),
                port,
            },
            authority,
        });
    }
    let port = crate::harness::endpoint_port(url)?;
    let rest = url.strip_prefix("http://").unwrap_or(url);
    let authority = &rest[..rest.find('/').unwrap_or(rest.len())];
    Ok(Endpoint {
        reach: Reach::Port(port),
        authority: authority.to_string(),
    })
}

/// Waits, up to a minute, until the harness's endpoint answers HTTP (a
/// sandbox's port may take connections before the harness does), until
/// it has once in this process: a connection hands over what came while the
/// bridge was off as soon as it starts, often before the harness
/// answers, and a bridge asks for each thread at once.
#[expect(
    clippy::disallowed_methods,
    reason = "polls until the endpoint answers"
)]
pub(super) async fn started(bridge: &Bridge) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    static UP: AtomicBool = AtomicBool::new(false);
    if UP.load(Ordering::Relaxed) {
        return;
    }
    let Ok(endpoint) = endpoint_parts(&bridge.endpoint) else {
        return;
    };
    let answers = || async {
        let mut stream = connect_starting(&endpoint.reach).await?;
        stream.write_all(b"HEAD / HTTP/1.0\r\n\r\n").await?;
        let mut byte = [0u8; 1];
        stream.read(&mut byte).await
    };
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        let answered = tokio::time::timeout(Duration::from_secs(2), answers()).await;
        if matches!(answered, Ok(Ok(1))) {
            UP.store(true, Ordering::Relaxed);
            return;
        }
        tokio::time::sleep(look_again(start.elapsed())).await;
    }
}

/// How long to wait before looking again for an endpoint waited for
/// `waited`: a tenth of that, so what a look comes late by stays small
/// beside the start itself.
fn look_again(waited: std::time::Duration) -> std::time::Duration {
    (waited / 10).clamp(STARTED_LOOK, STARTED_LOOK_MOST)
}

#[cfg(test)]
mod tests;
