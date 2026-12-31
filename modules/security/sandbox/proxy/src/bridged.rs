//! A route's call, handed to its bridge ([`link_sandbox_route`]): the
//! proxy reaches the bridge (starting it if nothing listens), proves who
//! calls ([`Calling::caller`]), sends the call ([`link_sandbox_route::Call`])
//! and what the client sends after it as it comes, reads the bridge's
//! verdict for its log, and carries the bridge's answer back as it comes.
//! A client that leaves (hangs up, where that can be told from shutting
//! its writing) ends the call, and the bridge's connection with it.

use std::sync::{Mutex, MutexGuard};

use anyhow::Context;
use link_sandbox_binding::{Failure, Why};
use link_sandbox_route::Call;
use link_sandbox_route::Outcome;
use link_sandbox_route::Route;
use link_sandbox_route::To;
use link_sandbox_route::Verdict;
use link_sandbox_route::io::Activity;
use link_sandbox_route::io::until_hung_up;
use link_sandbox_route::io::until_idle;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::filter::Filter;
use crate::http::reply;
use crate::routes::Client;
use crate::wire::Ending;

/// Who a proxy's route calls are from, and what each says of its
/// sandbox: the same for every call it carries, and as long-lived.
#[derive(Debug)]
pub struct Calling {
    /// Who calls, proved to each bridge.
    pub caller: link_sandbox_binding::Binding,
    /// The sandbox's name on its wire.
    pub sandbox: String,
    /// Where the bridges' own connections for its calls leave from.
    pub upstream: String,
    /// The socket into the sandbox's own network (Linux).
    pub inbound: Option<link_sandbox_route::Inbound>,
}

/// The call `route`'s bridge is handed for `to`: `listed` unless the
/// sandbox reaches every public host, so a sandbox with no internet is
/// never taken for one that reaches any.
fn call_of(route: &Route, calling: &Calling, filter: &Filter, to: To) -> Call {
    Call {
        route: route.name.clone(),
        sandbox: calling.sandbox.clone(),
        upstream: calling.upstream.clone(),
        listed: !filter.every_host(),
        given: route.given.duplicate(),
        to,
        inbound: calling.inbound.clone(),
    }
}

/// The most of what a client sent that is kept to send again, should its
/// bridge be busy: a call past it is answered busy at once.
const KEPT_MAX: usize = 64 * 1024;

/// What a client sent, kept until its bridge's verdict.
struct Sent {
    bytes: Vec<u8>,
    /// Whether `bytes` is all of it, so its call can be made again.
    whole: bool,
    /// Whether the client shut its writing.
    ended: bool,
}

impl Sent {
    fn new(early: Vec<u8>) -> Self {
        Self {
            whole: early.len() <= KEPT_MAX,
            bytes: early,
            ended: false,
        }
    }

    fn keep(&mut self, more: &[u8]) {
        if self.bytes.len() + more.len() > KEPT_MAX {
            self.let_go();
        }
        if self.whole {
            self.bytes.extend_from_slice(more);
        }
    }

    fn let_go(&mut self) {
        self.bytes = Vec::new();
        self.whole = false;
    }
}

/// How one try of a call ended, when its bridge didn't take it.
struct Turned {
    err: anyhow::Error,
    /// The bridge was never reached: nothing listens, or it never took
    /// the call's opening.
    unreached: bool,
}

/// Serves one call on `route` from `client`: `to` what, `early` what came
/// with it already. Logged in `call` by the bridge's verdict. A bridge
/// that is busy did nothing, so the call is made again, as
/// [`link_sandbox_binding::retrying`]'s are, while the client waits and
/// all it sent is kept.
#[expect(
    clippy::disallowed_methods,
    reason = "backs off while the bridge is busy"
)]
pub async fn serve<S>(
    mut client: S,
    route: &'static Route,
    to: To,
    early: Vec<u8>,
    filter: Filter,
    call: &mut crate::wire::Call,
) -> anyhow::Result<()>
where
    S: Client,
{
    let Some(calling) = filter.calling else {
        reply(&mut client, "403 Forbidden").await;
        return Err(ending("this proxy calls no routes".into()).context("refused"));
    };
    let action = call_of(route, calling, &filter, to);
    let hangup = client.hangup_socket();
    let left = || async move {
        match hangup {
            Some(socket) => until_hung_up(socket).await,
            None => std::future::pending().await,
        }
    };
    let (mut from_client, mut to_client) = tokio::io::split(client);
    let activity = Activity::new();
    let sent = Mutex::new(Sent::new(early));
    let mut tries = 0;
    let carried = async {
        loop {
            let tried = tokio::select! {
                // The client left: the call ends, the bridge's with it.
                () = left() => return Err(ending("the client left".into())),
                tried = attempt(
                    route,
                    calling,
                    &action,
                    &sent,
                    (&mut from_client, &mut to_client),
                    &activity,
                    call,
                ) => tried?,
            };
            let turned = match tried {
                Ok(outcome) => return Ok(outcome),
                Err(turned) => turned,
            };
            if why_of(&turned.err) == Some(Why::Busy)
                && tries < link_sandbox_binding::BUSY_TRIES
                && kept(&sent).whole
            {
                tries += 1;
                tokio::select! {
                    () = left() => return Err(ending("the client left".into())),
                    () = tokio::time::sleep(link_sandbox_binding::busy_wait(tries)) => {}
                }
                continue;
            }
            let said = match turned.unreached {
                true => {
                    unreachable(&mut to_client, route, &turned.err).await;
                    "couldn't be reached"
                }
                false => {
                    refused(&mut to_client, &turned.err).await;
                    unanswered(&turned.err)
                }
            };
            return Err(turned
                .err
                .context(Ending(format!("the {} route's bridge {said}", route.name))));
        }
    };
    match until_idle(&activity, carried).await? {
        Outcome::Allowed => Ok(()),
        Outcome::Refused => {
            Err(ending(format!("by the {} route's bridge", route.name)).context("refused"))
        }
        Outcome::Failed => Err(ending(format!(
            "the {} route's bridge couldn't reach it",
            route.name
        ))),
    }
}

fn kept(sent: &Mutex<Sent>) -> MutexGuard<'_, Sent> {
    sent.lock().unwrap_or_else(|e| e.into_inner())
}

/// One try of a call: its bridge reached, what the client `sent` and
/// sends handed to it, and its answer carried back; or the bridge's
/// failure in place of a verdict, nothing said to the client yet.
async fn attempt<R, W>(
    route: &Route,
    calling: &Calling,
    action: &Call,
    sent: &Mutex<Sent>,
    (from_client, to_client): (&mut R, &mut W),
    activity: &Activity,
    call: &mut crate::wire::Call,
) -> anyhow::Result<Result<Outcome, Turned>>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let mut bridge = match open(route, &calling.caller, action).await {
        Ok(bridge) => bridge,
        Err(err) => {
            return Ok(Err(Turned {
                err,
                unreached: true,
            }));
        }
    };
    let (mut from_bridge, mut to_bridge) = bridge.split();
    let upload = async {
        // A bridge that refuses answers and closes before reading the
        // rest: the write fails, and its answer, still coming, says why.
        // Shut its writing otherwise: a half-close, after which it reads
        // its answer.
        let sending = send(sent, from_client, &mut to_bridge, activity).await;
        if sending.is_ok() {
            link_format::Reported::reported(to_bridge.shutdown().await, "shut a stream down");
        }
        std::future::pending::<()>().await;
    };
    let answer = async {
        let verdict: Verdict = match link_sandbox_binding::stream::verdict(&mut from_bridge).await {
            Ok(verdict) => verdict,
            Err(err) => {
                return Ok(Err(Turned {
                    err,
                    unreached: false,
                }));
            }
        };
        kept(sent).let_go();
        if !verdict.to.is_empty() {
            call.to = verdict.to;
        }
        if verdict.outcome == Outcome::Allowed {
            call.allowed();
        }
        tokio::io::copy(
            &mut activity.watch(&mut from_bridge),
            &mut activity.watch(&mut *to_client),
        )
        .await
        .context(Ending(format!(
            "the {} route's answer broke off",
            route.name
        )))?;
        link_format::Reported::reported(to_client.shutdown().await, "shut a stream down");
        anyhow::Ok(Ok(verdict.outcome))
    };
    tokio::select! {
        () = upload => unreachable!("an upload only ends with its call"),
        answered = answer => answered,
    }
}

/// Hands `to_bridge` what the client `sent` already, then what it sends,
/// kept as it's read and before it's written, until it shuts its writing.
async fn send(
    sent: &Mutex<Sent>,
    from_client: &mut (impl AsyncRead + Unpin),
    to_bridge: &mut (impl AsyncWrite + Unpin),
    activity: &Activity,
) -> std::io::Result<()> {
    let mut to_bridge = activity.watch(to_bridge);
    let mut from_client = activity.watch(from_client);
    let (first, ended) = {
        let mut sent = kept(sent);
        let first = match sent.whole {
            true => sent.bytes.clone(),
            false => std::mem::take(&mut sent.bytes),
        };
        (first, sent.ended)
    };
    to_bridge.write_all(&first).await?;
    drop(first);
    if ended {
        return Ok(());
    }
    let mut chunk = vec![0; 8 * 1024];
    loop {
        let n = from_client.read(&mut chunk).await?;
        if n == 0 {
            kept(sent).ended = true;
            return Ok(());
        }
        kept(sent).keep(&chunk[..n]);
        to_bridge.write_all(&chunk[..n]).await?;
    }
}

/// Why its bridge turned a call away, when it said.
fn why_of(err: &anyhow::Error) -> Option<Why> {
    err.downcast_ref::<Failure>().map(|failure| failure.why)
}

/// An error that is `words`, why the call ended in Link's own words.
fn ending(words: String) -> anyhow::Error {
    anyhow::Error::new(Ending(words))
}

/// What a bridge's failure before its verdict says of the call, by its
/// kind alone, never its words: refused, busy, or failed.
fn unanswered(err: &anyhow::Error) -> &'static str {
    match why_of(err) {
        Some(Why::Refused) => "refused the call",
        Some(Why::Busy) => "was busy",
        _ => "failed before its answer",
    }
}

/// A connection to `route`'s bridge, its call `action` sent, proved as
/// `caller`.
async fn open(
    route: &Route,
    caller: &link_sandbox_binding::Binding,
    action: &Call,
) -> anyhow::Result<tokio::net::UnixStream> {
    let mut bridge = link_sandbox_route::bridge::reach(&route.bridge).await?;
    link_sandbox_binding::stream::open(&mut bridge, caller, action)
        .await
        .with_context(|| format!("calling the {} route's bridge", route.name))?;
    Ok(bridge)
}

/// Tells the client its route's bridge couldn't be reached: 502.
async fn unreachable<S: AsyncWrite + Unpin>(client: &mut S, route: &Route, err: &anyhow::Error) {
    let text = format!(
        "Link's sandbox: the {} route's bridge couldn't be reached: {}\n",
        route.name,
        link_format::clean(&format!("{err:#}"))
    );
    answer(client, "502 Bad Gateway", &text).await;
}

/// Tells the client its call was refused before an answer (the bridge's
/// failure, whose reason it can read): 403 for a call refused, else 502.
async fn refused<S: AsyncWrite + Unpin>(client: &mut S, err: &anyhow::Error) {
    let status = match why_of(err) {
        Some(Why::Refused) => "403 Forbidden",
        Some(Why::Busy) => "503 Service Unavailable",
        _ => "502 Bad Gateway",
    };
    let text = format!(
        "Link's sandbox: {}\n",
        link_format::clean(&format!("{err:#}"))
    );
    answer(client, status, &text).await;
}

pub(crate) async fn answer<S: AsyncWrite + Unpin>(client: &mut S, status: &str, text: &str) {
    let _ = client
        .write_all(
            format!(
                "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n{text}",
                text.len()
            )
            .as_bytes(),
        )
        .await;
}
