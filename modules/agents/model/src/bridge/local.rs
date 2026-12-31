//! The local model route: a model runtime's port of this machine,
//! reached from a sandbox for inference only.
//!
//! A runtime's API is more than chat. Ollama's also pulls models from the
//! internet, creates, copies, pushes and deletes them: writes outside the
//! sandbox, and requests made from this machine. So a model port the
//! policy names is not relayed as raw TCP: each request is read here,
//! outside, and passed on only if its method and path are inference
//! (chat, generate, embeddings, the models' list), Ollama's own or the
//! OpenAI-compatible `/v1`. Anything else gets a 403 from Link and never
//! reaches the runtime. The program in the sandbox keeps the runtime's
//! address: nothing in it changes.

mod one_request;

use super::hosted::room::{BUSY, Room, Whose, unread};
use anyhow::bail;
use link_format::WithinExt;
use link_model_contract::route::models::Models;
use link_sandbox_binding::Identity;
use link_sandbox_route::Verdicts;
use link_sandbox_route::http::AnswerHead;
use link_sandbox_route::http::HEAD_TIMEOUT;
use link_sandbox_route::http::RequestHead;
use link_sandbox_route::http::read_head;
use link_sandbox_route::{Hangup, Verdict};
use one_request::Body;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};

/// Inference requests, by method and exact path (before any `?query`).
const ALLOWED: &[(&str, &str)] = &[
    // Ollama: is it running, which version, which models (a model's own
    // details are Link's, at `/_link/model/show`, answered by `show`).
    // Ollama: inference.
    ("POST", "/api/chat"),
    ("POST", "/api/generate"),
    ("POST", "/api/embed"),
    ("POST", "/api/embeddings"),
    // OpenAI-compatible (Ollama, LM Studio, llama.cpp, vLLM).
    ("POST", "/v1/chat/completions"),
    ("POST", "/v1/completions"),
    ("POST", "/v1/embeddings"),
    // What Codex and Claude Code ask in: held to the program's own tools
    // ([`tools_of`]).
    ("POST", "/v1/responses"),
    ("POST", "/v1/messages"),
    // A voice note heard (whisper.cpp's server, LocalAI, vLLM).
    ("POST", "/v1/audio/transcriptions"),
];

/// Whether `method` on `target` (a request's target, `/path?query`) is
/// inference. Paths are matched as sent: an encoded or relative one
/// (`/api/%70ull`, `/api/chat/../pull`) is refused, not decoded.
pub fn allowed(method: &str, target: &str) -> bool {
    let path = target.split_once('?').map_or(target, |(path, _)| path);
    ALLOWED.contains(&(method, path))
}

/// The provider whose rules hold a request to `path`: its API has tools
/// that the server runs, reaching the web or another server for the
/// program, and a runtime here may run them as the provider does.
fn tools_of(path: &str) -> Option<&'static str> {
    match path {
        "/v1/responses" => Some("openai"),
        "/v1/messages" => Some("anthropic"),
        _ => None,
    }
}

/// One connection from the sandbox to the runtime on `port`: its first
/// request is checked, rewritten to close the connection after its
/// response (so the next request comes on a new connection, and is
/// checked too), and passed on with its body, and nothing after it.
pub async fn relay<S>(
    mut client: S,
    port: u16,
    who: &Identity,
    only: Option<&[String]>,
    counter: &crate::bridge::usage::Counter,
) -> anyhow::Result<()>
where
    S: AsyncRead + AsyncWrite + Verdicts + Hangup + Unpin,
{
    let (head, rest) = tokio::time::timeout(HEAD_TIMEOUT, read_head(&mut client))
        .await
        .within("no request in time")??;
    relay_request(client, &head, rest, port, who, only, counter).await
}

/// [`relay`], its request's head already read (and `rest`, what came
/// after it), asked by `who`; its verdict said first; `only` the models it may name,
/// its agent's own first; what a model's answer counts added
/// to `counter` ([`crate::bridge::usage`]).
pub async fn relay_request<S>(
    mut client: S,
    head: &[u8],
    rest: Vec<u8>,
    port: u16,
    who: &Identity,
    only: Option<&[String]>,
    counter: &crate::bridge::usage::Counter,
) -> anyhow::Result<()>
where
    S: AsyncRead + AsyncWrite + Verdicts + Hangup + Unpin,
{
    let to = format!("127.0.0.1:{port}");
    let own = only.and_then(<[String]>::first).cloned();
    if let Ok(request) = RequestHead::parse(head)
        && link_model_contract::program_route(request.path()).is_some()
    {
        let grant = link_model_contract::route::actions::Api {
            transcribe: None,
            window: None,
            answer: None,
            backend: link_model_contract::route::actions::Backend::Local { port },
            name: own.clone().unwrap_or_default(),
            allow: only.map(<[String]>::to_vec),
            fallback: false,
        };
        return super::actions::serve_counting(
            client,
            head,
            rest,
            &grant,
            std::path::Path::new(""),
            who,
            "direct",
            super::actions::Count::Route(counter),
        )
        .await;
    }
    if let Ok(request) = RequestHead::parse(head)
        && matches!(request.method, "GET" | "HEAD")
        && matches!(
            request.path(),
            "/" | "/health" | "/api/version" | "/api/tags" | "/api/ps"
        )
    {
        return answered(
            client,
            to,
            crate::bridge::show::native(port, request.path()).await,
        )
        .await;
    }
    // A model's details: asked of the runtime here, answered in Link's
    // shape, never relayed.
    if let Ok(request) = RequestHead::parse(head)
        && request.method == "GET"
        && let Some(name) = link_model_contract::show::name_of(request.target)
    {
        let name = name.to_string();
        return answered(client, to, crate::bridge::show::ask(port, &name).await).await;
    }
    // The models' list, the bridge's too: plain ids alone.
    if let Ok(request) = RequestHead::parse(head)
        && request.method == "GET"
        && request.path() == "/v1/models"
    {
        return answered(client, to, crate::bridge::show::list(port).await).await;
    }
    let head = match rewrite(head) {
        Ok(head) => head,
        Err(why) => return refuse(&mut client, to, &why).await,
    };
    // Its length, or none for one in chunks: `rewrite` refused any other.
    let length = RequestHead::parse(head.as_bytes())
        .ok()
        .and_then(|request| request.length().ok());
    // One sent whole has its turn before it's read, so an agent's large
    // ones never fill the bridge while they arrive.
    let whole = length.filter(|length| *length <= MAX_WHOLE as u64);
    let whole = whole.map(|length| length as usize);
    let post = RequestHead::parse(head.as_bytes()).is_ok_and(|request| request.method == "POST");
    let models = only.filter(|_| post).map(|only| Models {
        own: own.unwrap_or_default(),
        allow: Some(only.to_vec()),
        hears: None,
    });
    if models.is_some() && whole.is_none() {
        let why = "this agent may run only some models, so its request says its length, of 32 MB \
                   at most, for the one it names to be read";
        return refuse(&mut client, to, why).await;
    }
    let tools = RequestHead::parse(head.as_bytes())
        .ok()
        .and_then(|request| Some((tools_of(request.path())?, request.path().to_owned())));
    if tools.is_some() && whole.is_none() {
        let why = "a request that can name tools a server runs says its length, of 32 MB at \
                   most, for them to be taken out";
        return refuse(&mut client, to, why).await;
    }
    let api_asked = tools.as_ref().map(|(_, path)| path.clone());
    let room = Room::shared();
    let whose = Whose(who.agent.clone());
    let Ok(turn) = room.turn(&whose, whole.unwrap_or_default()).await else {
        unread(
            &mut client,
            whole.unwrap_or_default().saturating_sub(rest.len()),
        )
        .await;
        return busy(&mut client, to).await;
    };
    let format = metered(&head);
    // What a model's request asks, taken once it's whole ([`taken`]).
    let api = RequestHead::parse(head.as_bytes())
        .ok()
        .filter(|_| post)
        .and_then(|request| link_model_contract::context::Api::of(request.path()));
    // Its body, as much as its head says, sent with it in one go: a
    // runtime that answers once it has read the head, and closes, would
    // otherwise reset the connection on the body still coming, its
    // answer lost. A larger one streams after it.
    let (mut head, mut request, mut early) = (head, Vec::new(), rest);
    let mut body = match length {
        Some(length) => Body::Length(length),
        None => Body::Chunks,
    };
    if let Some(length) = whole {
        early.truncate(length);
        request = match super::hosted::body_within(&mut client, early, length).await {
            Ok(whole) => whole,
            Err(why) => return refuse(&mut client, to, &why).await,
        };
        early = Vec::new();
        if api.is_some() || models.is_some() || tools.is_some() {
            let Ok(room) = room.enter(turn, request.len()).await else {
                return busy(&mut client, to).await;
            };
            let form = form_kinds(&head);
            let taking = move |request| taken(api, models, form, tools, request);
            let asked;
            (request, asked) = match room.run(request, taking).await? {
                Ok(taken) => taken,
                Err(why) => return refuse(&mut client, to, &why).await,
            };
            if let Some(asked) = asked {
                counter.asked(asked);
            }
            if request.len() != length {
                head = resized(&head, request.len());
            }
        } else {
            drop(turn);
        }
        body = Body::Length(0);
    }
    // One write carries both, where a runtime reads them together.
    request.splice(0..0, head.into_bytes());
    client.say(&Verdict::allowed(to)).await?;
    let mut runtime = match link_sandbox_route::io::connect_tcp(("127.0.0.1", port)).await {
        Ok(runtime) => runtime,
        // Said to the client, which would otherwise see its connection
        // close with nothing. How it failed is the caller's to log.
        Err(err) => {
            let why = format!("couldn't reach the model on port {port}: is its server running?");
            answer(&mut client, "502 Bad Gateway", &why).await;
            return Err(
                anyhow::Error::from(err).context(format!("reaching the model on port {port}"))
            );
        }
    };
    runtime.write_all(&request).await?;
    // Sent once and never again, so none of it stays while it's answered.
    drop(request);
    // Its answer says the connection closes after it, as it does: a
    // client pooling it would send its next request here, onto a closed
    // runtime, and fail with nothing answered.
    let runtime = Closing::new(runtime, api_asked.map(|path| Lacking::new(port, path)));
    let mut client = crate::bridge::usage::Tapped::new(client, format, counter);
    client.sent();
    // Ended once nothing crosses for a while, as a tunnel is.
    one_request::join(client, early, body, runtime).await
}

/// `request`, a body in `api` held to `models`, and what it asks; or why
/// it may not be sent. `form`: its content types, if it's a voice note's
/// form. `tools`: whose rules take out the tools its server would run, and
/// the path they're for ([`tools_of`]). One held to neither is sent as it
/// came, and asks nothing if it isn't JSON.
fn taken(
    api: Option<link_model_contract::context::Api>,
    models: Option<Models>,
    form: Option<Vec<String>>,
    tools: Option<(&str, String)>,
    request: Vec<u8>,
) -> Result<(Vec<u8>, Option<crate::bridge::context::Asked>), String> {
    if let (Some(kinds), Some(models)) = (form, &models) {
        let kinds: Vec<_> = kinds.iter().map(String::as_str).collect();
        let form = super::hosted::form::here(models, &kinds, &request)?;
        return Ok((form, None));
    }
    let is_held = models.is_some() || tools.is_some();
    let mut json = match (serde_json::from_slice(&request), is_held) {
        (Ok(json), _) => json,
        (Err(_), false) => return Ok((request, None)),
        (Err(_), true) => return Err("a request body that isn't JSON".into()),
    };
    if models.is_some() {
        super::hosted::named::held(models.as_ref(), "local", &mut json)?;
    }
    if let Some((provider, path)) = &tools {
        super::hosted::only_own_tools(provider, path, &mut json)?;
    }
    let asked = api.and_then(|api| crate::bridge::context::Asked::of(api, &json, None));
    let request = match is_held {
        // What was read is what's sent: the runtime's own reader could
        // take the bytes another way.
        true => super::hosted::written_from(&json, request.len()).map_err(|e| e.to_string())?,
        false => request,
    };
    Ok((request, asked))
}

/// The content types of `head`'s request, if it's a voice note's form.
fn form_kinds(head: &str) -> Option<Vec<String>> {
    let request = RequestHead::parse(head.as_bytes()).ok()?;
    let kinds = request
        .headers
        .iter()
        .filter(|header| header.name == "content-type");
    let kinds: Vec<_> = kinds.map(|header| header.value).collect();
    super::hosted::form::is_form(request.path(), &kinds)
        .then(|| kinds.into_iter().map(str::to_owned).collect())
}

/// `head`, of a request whose body is now `length` long.
fn resized(head: &str, length: usize) -> String {
    let lines = head.split_inclusive("\r\n").map(|line| {
        let name = line.split(':').next().unwrap_or_default();
        match name.trim().eq_ignore_ascii_case("content-length") {
            true => format!("Content-Length: {length}\r\n"),
            false => line.to_owned(),
        }
    });
    lines.collect()
}

/// The largest body sent whole with its head; a larger one streams after.
const MAX_WHOLE: usize = 32 * 1024 * 1024;

/// Refuses the call, `why`: its verdict, to `to`, then a 403 saying why.
pub async fn refuse<S>(client: &mut S, to: String, why: &str) -> anyhow::Result<()>
where
    S: AsyncWrite + Verdicts + Unpin,
{
    client.say(&Verdict::refused(to)).await?;
    answer(client, "403 Forbidden", why).await;
    bail!("refused: {why}")
}

/// Turns the call to `to` away for want of room ([`BUSY`]): nothing was
/// done with it, so the program can ask again.
pub(super) async fn busy<S>(client: &mut S, to: String) -> anyhow::Result<()>
where
    S: AsyncWrite + Verdicts + Unpin,
{
    client.say(&Verdict::refused(to)).await?;
    answer(client, "503 Service Unavailable", BUSY).await;
    bail!(BUSY)
}

/// A connection to a runtime whose answer's head is read with
/// `Connection: close` in place of any `Connection` or `Keep-Alive` it
/// had (each head, through an interim `1xx`): the request was sent with
/// `Connection: close` ([`rewrite`]), so the runtime closes after it,
/// and the client is told so. Without it, a runtime that keeps its
/// connections (the stand-in, Ollama's) answers as if this one stays
/// open, and the client sends its next request on it. Writes pass
/// through.
struct Closing<S> {
    inner: S,
    /// The head being read, until its blank line.
    head: Vec<u8>,
    /// What's read and rewritten, not yet handed out.
    out: Vec<u8>,
    /// Past the last head: everything passes through.
    done: bool,
    /// The API asked for, which the runtime may not have.
    lacking: Option<Lacking>,
    /// Link answered in the runtime's place: nothing more is read of it.
    over: bool,
}

/// An API that a runtime here may not have: only some answer
/// `/v1/responses` or `/v1/messages`. One saying it's not found is told
/// apart from a model that isn't, whose answer names a model, and is said
/// with what does work.
struct Lacking {
    port: u16,
    path: String,
    /// The answer that may say so, held until its end.
    held: Vec<u8>,
    /// Where its body starts in `held`: none while nothing is held.
    body: Option<usize>,
}

/// The longest answer held to tell whether an API is missing.
const MAX_LACKING: usize = 16 * 1024;

impl Lacking {
    fn new(port: u16, path: String) -> Self {
        Self {
            port,
            path,
            held: Vec::new(),
            body: None,
        }
    }

    /// Whether the answer of `head` may say the API is missing.
    fn may_be(head: &[u8]) -> bool {
        AnswerHead::parse(head).is_ok_and(|answer| matches!(answer.code, 404 | 405 | 501))
    }

    /// Whether what's held is the whole answer, or more than is held.
    fn is_whole(&self) -> bool {
        let Some(body) = self.body else { return false };
        let Ok(answer) = AnswerHead::parse(&self.held[..body]) else {
            return true;
        };
        let got = &self.held[body..];
        let length = answer.header("content-length").map(str::parse::<usize>);
        got.len() > MAX_LACKING
            || matches!(length, Some(Ok(length)) if got.len() >= length)
            || (answer.header("transfer-encoding").is_some() && got.ends_with(b"0\r\n\r\n"))
    }

    /// That the runtime has no such API, unless what's held says otherwise.
    fn said(&self) -> Option<String> {
        let body = String::from_utf8_lossy(&self.held[self.body.unwrap_or_default()..]);
        if body.len() > MAX_LACKING || body.to_ascii_lowercase().contains("model") {
            return None;
        }
        let why = format!(
            "the model's server on port {} has no {}, which this harness asks in: run the model \
             in one that has it, as Ollama does, or switch harness with: lnk agent harness set link",
            self.port, self.path
        );
        Some(said("404 Not Found", &why))
    }
}

impl<S> Closing<S> {
    fn new(inner: S, lacking: Option<Lacking>) -> Self {
        Self {
            inner,
            head: Vec::new(),
            out: Vec::new(),
            done: false,
            lacking,
            over: false,
        }
    }

    /// Passes on what's held of an answer, once it's whole or `ended`.
    fn let_go(&mut self, ended: bool) {
        let whole = |lacking: &mut Lacking| lacking.body.is_some() && (ended || lacking.is_whole());
        if let Some(lacking) = self.lacking.take_if(whole) {
            match lacking.said() {
                Some(said) => {
                    self.out.extend_from_slice(said.as_bytes());
                    self.over = true;
                }
                None => self.out.extend_from_slice(&lacking.held),
            }
        }
    }

    /// `bytes`, read from the runtime: into a head while one is being
    /// read, rewritten when it ends; after it, as they are.
    fn take(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            if self.done {
                match &mut self.lacking {
                    Some(lacking) if lacking.body.is_some() => {
                        lacking.held.extend_from_slice(bytes);
                        self.let_go(false);
                    }
                    _ => self.out.extend_from_slice(bytes),
                }
                return;
            }
            let before = self.head.len();
            self.head.extend_from_slice(bytes);
            let end = self.head.windows(4).position(|w| w == b"\r\n\r\n");
            let Some(end) = end else {
                if self.head.len() > link_sandbox_route::http::MAX_HEAD {
                    // Not a head it can read: passed on as it is.
                    self.out.append(&mut self.head);
                    self.done = true;
                }
                return;
            };
            let used = end + 4 - before;
            self.head.truncate(end + 4);
            let head = std::mem::take(&mut self.head);
            let interim = AnswerHead::parse(&head).is_ok_and(|answer| answer.informational());
            let closing = closing_head(&head);
            match &mut self.lacking {
                Some(lacking) if Lacking::may_be(&head) => {
                    lacking.body = Some(closing.len());
                    lacking.held = closing;
                    self.let_go(false);
                }
                _ => self.out.extend_from_slice(&closing),
            }
            self.done = !interim;
            bytes = &bytes[used..];
        }
    }
}

/// An answer's `head` (to its blank line) with `Connection: close` in
/// place of the headers that say whether the connection stays.
fn closing_head(head: &[u8]) -> Vec<u8> {
    let Ok(answer) = AnswerHead::parse(head) else {
        // Not an answer: passed on closed, as it came.
        let mut out = head.strip_suffix(b"\r\n\r\n").unwrap_or(head).to_vec();
        out.extend_from_slice(b"\r\nConnection: close\r\n\r\n");
        return out;
    };
    let mut out = format!("{}\r\n", answer.status);
    for header in &answer.headers {
        if !["connection", "keep-alive", "proxy-connection"].contains(&header.name.as_str()) {
            out.push_str(header.line);
            out.push_str("\r\n");
        }
    }
    out.push_str("Connection: close\r\n\r\n");
    out.into_bytes()
}

impl<S: AsyncRead + Unpin> AsyncRead for Closing<S> {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        use std::task::Poll;
        loop {
            if !self.out.is_empty() {
                let n = self.out.len().min(buf.remaining());
                buf.put_slice(&self.out[..n]);
                self.out.drain(..n);
                return Poll::Ready(Ok(()));
            }
            if self.over {
                return Poll::Ready(Ok(()));
            }
            let mut chunk = [0u8; 8192];
            let mut read = tokio::io::ReadBuf::new(&mut chunk);
            match std::pin::Pin::new(&mut self.inner).poll_read(cx, &mut read) {
                Poll::Ready(Ok(())) if read.filled().is_empty() => {
                    self.let_go(true);
                    if !self.out.is_empty() {
                        continue;
                    }
                    // Its end: a head it never finished goes as it came.
                    let rest = std::mem::take(&mut self.head);
                    if rest.is_empty() {
                        return Poll::Ready(Ok(()));
                    }
                    self.out = rest;
                    self.done = true;
                }
                Poll::Ready(Ok(())) => {
                    let got = read.filled().to_vec();
                    self.take(&got);
                }
                other => return other,
            }
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Closing<S> {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        std::pin::Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::pin::Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// Answers the client `status`, `why` in its body after "Link's
/// sandbox:", and closes.
async fn answer<S: AsyncWrite + Unpin>(client: &mut S, status: &str, why: &str) {
    let _ = client.write_all(said(status, why).as_bytes()).await;
}

/// An answer of Link's, `status` and `why`, after which it closes.
fn said(status: &str, why: &str) -> String {
    let body = format!("Link's sandbox: {why}\n");
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{body}",
        body.len()
    )
}

/// What the bridge answered itself: `answer`, JSON, allowed; its error,
/// refused.
async fn answered<S, T>(mut client: S, to: String, answer: anyhow::Result<T>) -> anyhow::Result<()>
where
    S: AsyncWrite + Verdicts + Unpin,
    T: serde::Serialize,
{
    match answer {
        Ok(answer) => {
            client.say(&Verdict::allowed(to)).await?;
            answer_json(&mut client, &serde_json::to_vec(&answer)?).await;
            Ok(())
        }
        Err(err) => refuse(&mut client, to, &format!("{err:#}")).await,
    }
}

/// Answers `body`, JSON, and closes.
async fn answer_json<S: AsyncWrite + Unpin>(client: &mut S, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    link_format::Reported::reported(client.write_all(head.as_bytes()).await, "write to a stream");
    link_format::Reported::reported(client.write_all(body).await, "write to a stream");
}

/// How a request's answer gives its usage, if it's a request for a
/// model's answer: by its head's method and path.
fn metered(head: &str) -> Option<crate::bridge::usage::Format> {
    let mut parts = head.split(' ');
    let (method, target) = (parts.next()?, parts.next()?);
    let path = target.split_once('?').map_or(target, |(path, _)| path);
    crate::bridge::usage::Format::of(method, path)
}

/// A request to the proxy on the `model` verb for a local runtime: its
/// port, and its head as the runtime expects it (its own path, `Host`
/// its own address), or why not.
pub fn unprefixed(head: &[u8]) -> Result<(u16, Vec<u8>), String> {
    let request = RequestHead::parse(head)?;
    let rest = request
        .target
        .strip_prefix(link_model_contract::route::LOCAL)
        .ok_or("not the local model route")?;
    let (port, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let port: u16 = port.parse().map_err(|_| "no model's port in the path")?;
    let path = match path {
        "" => "/".to_string(),
        p if p.starts_with('?') => format!("/{p}"),
        p => p.to_string(),
    };
    let (method, version) = (request.method, request.version);
    let mut out = format!("{method} {path} {version}\r\nHost: 127.0.0.1:{port}\r\n");
    for header in request.headers.iter().filter(|h| h.name != "host") {
        out.push_str(header.line);
        out.push_str("\r\n");
    }
    out.push_str("\r\n");
    Ok((port, out.into_bytes()))
}

/// The request head to pass on, or why not: inference only, one request
/// per connection, no protocol switch, one way to tell the body's length;
/// a model's answer asked for uncompressed, for its usage to be read.
pub fn rewrite(head: &[u8]) -> Result<String, String> {
    let request = RequestHead::parse(head)?;
    let (method, target) = (request.method, request.target);
    if !allowed(method, target) {
        return Err(format!(
            "{method} {} isn't inference (chat, responses, messages, generate, embeddings, the models' \
             list)",
            request.path()
        ));
    }
    let mut out = format!("{method} {target} {}\r\n", request.version);
    let metered = crate::bridge::usage::Format::of(method, request.path()).is_some();
    let (mut length, mut chunked) = (false, false);
    for header in &request.headers {
        let value = header.value;
        match header.name.as_str() {
            "upgrade" => return Err("no switching protocols".into()),
            "connection" | "keep-alive" | "proxy-connection" => continue,
            "accept-encoding" if metered => continue,
            "content-length" if length => return Err("two lengths".into()),
            "content-length" if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) => {
                return Err("a bad content-length".into());
            }
            "content-length" if value.parse::<u64>().is_err() => {
                return Err("a content-length too long to read".into());
            }
            "content-length" => length = true,
            "transfer-encoding" if chunked => return Err("two transfer-encodings".into()),
            "transfer-encoding" if value.eq_ignore_ascii_case("chunked") => chunked = true,
            "transfer-encoding" => return Err(format!("transfer-encoding {value}")),
            _ => {}
        }
        out.push_str(header.line);
        out.push_str("\r\n");
    }
    if length && chunked {
        return Err("both a length and chunks".into());
    }
    if metered {
        out.push_str("Accept-Encoding: identity\r\n");
    }
    out.push_str("Connection: close\r\n\r\n");
    Ok(out)
}

#[cfg(test)]
mod tests;
