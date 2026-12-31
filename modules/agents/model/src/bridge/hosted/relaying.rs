//! One call on the route relayed: its request read, checked and sent to
//! the provider over TLS on a pooled or fresh connection, its answer
//! copied back and counted.

use super::answered::{Outcome, Start, passed, start};
use super::room::{Held, Room, Whose, unread};
use super::*;
use crate::bridge::refusals::Came;
use link_model_contract::chat::Failure;

/// One call on the route: its request (the head already read, and `rest`
/// of what came after it) checked, prepared and sent to the provider over
/// TLS, on a connection kept in `pool` from an earlier request of the same
/// caller's (`way`) if there's one, else made with `connect`,
/// and the answer copied back as it comes; `listed` as for [`prepare`].
/// Its verdict is said first, the provider's its `to`; what its answer
/// counts is added to `counter`. One agent asks in every test.
#[cfg(test)]
#[expect(
    clippy::too_many_arguments,
    reason = "the request, where it goes and how it's counted, each set apart by the callers"
)]
pub(in crate::bridge) async fn relay_to<S, O, F, Fut>(
    client: S,
    head: &[u8],
    rest: Vec<u8>,
    key: &ModelKey,
    listed: bool,
    pool: &Pool<O>,
    way: WayOut,
    counter: &crate::bridge::usage::Counter,
    connect: F,
) -> anyhow::Result<()>
where
    S: AsyncRead + AsyncWrite + Verdicts + Unpin,
    O: AsyncRead + AsyncWrite + Unpin,
    F: FnOnce(String) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<O>>,
{
    let whose = Whose("a-test-agent".into());
    relay_built(
        client, head, rest, None, &whose, key, listed, pool, way, counter, connect,
    )
    .await
}

/// [`relay_to`], for a request of `whose`, whose body may be `built` here
/// already rather than sent with it: checked and sent as any other.
#[expect(
    clippy::too_many_arguments,
    reason = "the request, where it goes and how it's counted, each set apart by the callers"
)]
pub(in crate::bridge) async fn relay_built<S, O, F, Fut>(
    mut client: S,
    head: &[u8],
    rest: Vec<u8>,
    built: Option<(Body, Held)>,
    whose: &Whose,
    key: &ModelKey,
    listed: bool,
    pool: &Pool<O>,
    way: WayOut,
    counter: &crate::bridge::usage::Counter,
    connect: F,
) -> anyhow::Result<()>
where
    S: AsyncRead + AsyncWrite + Verdicts + Unpin,
    O: AsyncRead + AsyncWrite + Unpin,
    F: FnOnce(String) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<O>>,
{
    let to = key.provider.clone();
    let parsed = match parse(head, key.at.is_some()) {
        Ok(parsed) => (
            parsed.length,
            crate::bridge::usage::Format::of(parsed.method, parsed.path),
        ),
        Err(why) => return refuse(&mut client, &to, &why).await,
    };
    let (length, format) = parsed;
    let turn = match &built {
        Some(_) => None,
        // Had before the body is read, so a caller's large ones never fill
        // the bridge while they arrive.
        None => match Room::shared().turn(whose, length).await {
            Ok(turn) => Some(turn),
            Err(_) => {
                unread(&mut client, length.saturating_sub(rest.len())).await;
                return crate::bridge::local::busy(&mut client, to).await;
            }
        },
    };
    let arrived = match body_within(&mut client, rest, length).await {
        Ok(body) => Body::Bytes(body),
        Err(why) => return refuse(&mut client, &to, &why).await,
    };
    // Parsed and written again once there's room for it beside the others.
    let (secret, asked) = (&key.key, head);
    let account_url = key.at.as_ref().and_then(|at| at.account_url.clone());
    // A module's declared address takes the agent's own key.
    let own_address = (key.at.as_ref()).is_some_and(|at| at.keyless || at.secret.is_some());
    let (key, head) = (key.duplicate(), head.to_vec());
    let (body, room) = match (built, turn) {
        // Built in the room it's still in.
        (Some((body, room)), _) => (body, room),
        (None, turn) => {
            let turn = turn.unwrap_or_default();
            let Ok(room) = Room::shared().enter(turn, arrived.length()).await else {
                return crate::bridge::local::busy(&mut client, to).await;
            };
            (arrived, room)
        }
    };
    let ready = room
        .run(body, move |body| prepared(&key, &head, body, listed))
        .await;
    drop(room);
    let prepared = match ready {
        Ok(prepared) => prepared,
        Err(err) => Err(format!("checking the request failed: {err}")),
    };
    let mut prepared = match prepared {
        Ok(prepared) => prepared,
        Err(why) => return refuse(&mut client, &to, &why).await,
    };
    super::dropped::told(whose, &to, &prepared.dropped);
    counter.left_out(&to, &prepared.dropped.names());
    let outcome = Outcome {
        whose,
        provider: &to,
        // Only a request that a model runs says how a turn went.
        chat: format.map(|_| {
            let asked = prepared.asked.as_ref();
            asked.map(|asked| asked.chat.clone()).unwrap_or_default()
        }),
        account_url,
        own_address,
    };
    if let Some(asked) = prepared.asked.take() {
        counter.asked(asked);
    }
    client.say(&Verdict::allowed(to.clone())).await?;
    // From here, what goes back to the program is the provider's answer.
    let mut client = crate::bridge::usage::Tapped::new(client, format, counter);
    let mut connect = Some(connect);
    let (mut origin, reused) = match pool.take(&way, &prepared.host) {
        Some(origin) => (origin, true),
        None => (
            reach(&mut client, &mut connect, &prepared.host, &outcome).await?,
            false,
        ),
    };
    // Ended once nothing crosses either way for a while, as a tunnel is.
    let activity = link_sandbox_route::io::Activity::new();
    client.sent();
    let call = async {
        // Only a connection that waited may be asked again, so only its
        // request is kept, and no longer than its answer's head.
        let mut bytes = Some(prepared.bytes);
        let mut first = ask(&mut activity.watch(&mut origin), &mut bytes, reused).await;
        // A connection that waited in the pool may have been closed by the
        // provider just as it was taken: it took no request, or closed at
        // once with nothing back, so the request goes once more, on a new
        // one. One closed later may have been run, and isn't sent again.
        if reused && matches!(first, Asked::Unsent) {
            origin = reach(&mut client, &mut connect, &prepared.host, &outcome).await?;
            first = ask(&mut activity.watch(&mut origin), &mut bytes, false).await;
        }
        drop(bytes);
        // It may have run what it never answered: what the program is told
        // of that isn't the provider's refusal.
        let (start, whole) = match first {
            Asked::Answered(start) => (start, true),
            Asked::Closed(start) => (start, false),
            Asked::Unsent => (Vec::new(), true),
        };
        if !whole {
            client.unanswered();
        }
        let mut origin = activity.watch(&mut origin);
        let mut client = activity.watch(&mut client);
        // One with no head says it didn't answer.
        passed(
            &start,
            &mut origin,
            &mut client,
            &prepared.host,
            asked,
            secret,
            &outcome,
        )
        .await
    };
    let whole = link_sandbox_route::io::until_idle(&activity, call).await?;
    if whole && link_sandbox_route::pool::carries_another(asked) {
        pool.put(way, &prepared.host, origin);
    }
    client.shutdown().await?;
    Ok(())
}

/// A new connection to `host` with `connect`, which is used once; or
/// the program is told it couldn't be reached, in fixed words: why is the
/// caller's to log.
async fn reach<S, O, F, Fut>(
    client: &mut S,
    connect: &mut Option<F>,
    host: &str,
    outcome: &Outcome<'_>,
) -> anyhow::Result<O>
where
    S: AsyncWrite + Unpin,
    F: FnOnce(String) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<O>>,
{
    let connected = match connect.take() {
        Some(connect) => connect(host.to_string()).await,
        None => Err(anyhow::anyhow!("no second connection")),
    };
    if connected.is_err() {
        outcome.keep(Came::of(Failure::Unreached));
        let body = format!("Link's sandbox: couldn't reach {host}: try again\n");
        let told = client
            .write_all(
                format!(
                    "HTTP/1.1 502 Bad Gateway\r\nContent-Type: text/plain\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await;
        link_format::Reported::reported(told, "tell the program its provider was unreached");
    }
    connected
}

/// Sends `request` on `origin` and waits for its answer's head, which is
/// cut when the connection closed first. The request is dropped as it's
/// sent unless it's `kept` to be sent once more.
async fn ask<O: AsyncRead + AsyncWrite + Unpin>(
    origin: &mut O,
    request: &mut Option<Vec<u8>>,
    kept: bool,
) -> Asked {
    let written = async {
        origin
            .write_all(request.as_deref().unwrap_or_default())
            .await?;
        origin.flush().await
    };
    if written.await.is_err() {
        return Asked::Unsent;
    }
    if !kept {
        *request = None;
    }
    let sent = std::time::Instant::now();
    match start(origin).await {
        Start::Head(head) => Asked::Answered(head),
        Start::Cut(cut) if cut.is_empty() && sent.elapsed() < CLOSED_AT_ONCE => Asked::Unsent,
        Start::Cut(cut) => Asked::Closed(cut),
    }
}

/// A connection that closes this soon after a request was written, with
/// nothing back, was closing as it was taken: the provider didn't run it.
/// One that closes later may have, and the request isn't sent again.
const CLOSED_AT_ONCE: std::time::Duration = std::time::Duration::from_millis(500);

/// What came of [`ask`].
enum Asked {
    /// The answer's head, and what came with it.
    Answered(Vec<u8>),
    /// The request wasn't written, or the connection closed at once.
    Unsent,
    /// The connection closed before its answer's head was whole, with this
    /// much of it, or with none after a while.
    Closed(Vec<u8>),
}

/// The request's body, `length` bytes after `rest`, within
/// [`BODY_TIMEOUT`]; else why it didn't arrive whole, its cause said.
pub(in crate::bridge) async fn body_within<S: AsyncRead + Unpin>(
    client: &mut S,
    rest: Vec<u8>,
    length: usize,
) -> Result<Vec<u8>, String> {
    match tokio::time::timeout(BODY_TIMEOUT, read_body(client, rest, length)).await {
        Ok(Ok(body)) => Ok(body),
        Ok(Err(err)) => Err(format!("the request's body didn't arrive whole: {err:#}")),
        Err(_) => Err(format!(
            "the request's body didn't arrive whole within {}s",
            BODY_TIMEOUT.as_secs()
        )),
    }
}

/// `length` bytes of body: `rest` and what follows it.
async fn read_body<S: AsyncRead + Unpin>(
    client: &mut S,
    mut body: Vec<u8>,
    length: usize,
) -> anyhow::Result<Vec<u8>> {
    if body.len() > length {
        bail!("more than one request on the connection");
    }
    body.reserve(length - body.len());
    let mut chunk = vec![0u8; 64 * 1024];
    while body.len() < length {
        let want = (length - body.len()).min(chunk.len());
        let n = client.read(&mut chunk[..want]).await?;
        if n == 0 {
            bail!("the connection closed mid-body");
        }
        body.extend_from_slice(&chunk[..n]);
    }
    Ok(body)
}

/// Refuses the call, `why`: its verdict, to `to`, then a 403 saying why.
async fn refuse<S: AsyncWrite + Verdicts + Unpin>(
    client: &mut S,
    to: &str,
    why: &str,
) -> anyhow::Result<()> {
    let verdict = Verdict::refused(to);
    client.say(&verdict).await?;
    let body = format!("Link's sandbox: {why}\n");
    let told = client
        .write_all(
            format!(
                "HTTP/1.1 403 Forbidden\r\nContent-Type: text/plain\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await;
    link_format::Reported::reported(told, "tell the program why its call was refused");
    bail!("refused: {why}")
}

/// One call on the route of a provider stood in for
/// ([`link_model_contract::stand_in`]): its request read and checked as
/// inference, as the provider's would be, then answered here by the
/// stand-in model, with no key and nothing sent anywhere. The owner's data
/// rule refuses what it would refuse the provider's. What its answer
/// counts is added to `counter`.
#[expect(
    clippy::disallowed_methods,
    reason = "the stand-in's own time, before its answer and between its pieces, as a model's"
)]
pub async fn stand_in<S>(
    mut client: S,
    head: &[u8],
    rest: Vec<u8>,
    hosted: &Hosted,
    counter: &crate::bridge::usage::Counter,
) -> anyhow::Result<()>
where
    S: AsyncRead + AsyncWrite + Verdicts + Unpin,
{
    let provider = hosted.provider.as_str();
    let (method, path, length) = match parse(head, hosted.at.is_some()) {
        Ok(parsed) => (
            parsed.method.to_string(),
            parsed.path.to_string(),
            parsed.length,
        ),
        Err(why) => return refuse(&mut client, provider, &why).await,
    };
    if !allowed(provider, &method, &path) {
        let why = format!(
            "{method} {path} isn't inference (messages, completions, embeddings, the models' list)"
        );
        return refuse(&mut client, provider, &why).await;
    }
    let body = match body_within(&mut client, rest, length).await {
        Ok(body) => body,
        Err(why) => return refuse(&mut client, provider, &why).await,
    };
    if method == "POST" {
        let why = match owners(policy::load) {
            Ok(policy) => refused(&policy, provider, hosted.at.as_deref(), None),
            Err(why) => Some(why),
        };
        if let Some(why) = why {
            return refuse(&mut client, provider, &why).await;
        }
    }
    let format = crate::bridge::usage::Format::of(&method, &path);
    let answer = link_model_contract::stand_in::model().answer(&link_model_stand_in::Request {
        method,
        path,
        body,
    });
    client.say(&Verdict::allowed(provider)).await?;
    let mut client = crate::bridge::usage::Tapped::new(client, format, counter);
    tokio::time::sleep(answer.delay).await;
    let head = format!(
        "HTTP/1.1 {} Stand-in\r\nContent-Type: {}\r\nConnection: close\r\n",
        answer.status, answer.content_type
    );
    if !answer.streamed() {
        let whole = answer.body();
        client
            .write_all(format!("{head}Content-Length: {}\r\n\r\n", whole.len()).as_bytes())
            .await?;
        client.write_all(&whole).await?;
        client.flush().await?;
        return Ok(());
    }
    client
        .write_all(format!("{head}Transfer-Encoding: chunked\r\n\r\n").as_bytes())
        .await?;
    let mut texts = 0;
    for piece in &answer.pieces {
        if piece.text {
            if texts > 0 {
                tokio::time::sleep(answer.gap).await;
            }
            texts += 1;
        }
        client
            .write_all(format!("{:x}\r\n", piece.bytes.len()).as_bytes())
            .await?;
        client.write_all(&piece.bytes).await?;
        client.write_all(b"\r\n").await?;
        client.flush().await?;
    }
    client.write_all(b"0\r\n\r\n").await?;
    client.flush().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::tests::{key, wired};
    use super::*;
    use link_format::WithinExt;
    use link_sandbox_binding::Identity;
    use serde_json::json;

    /// Where the tests that aren't about tokens count them.
    static UNCOUNTED: crate::bridge::usage::Counter = crate::bridge::usage::Counter::new();

    #[tokio::test]
    async fn a_request_reaches_the_provider_with_its_key_and_the_answer_comes_back() {
        let (mut program, wire) = tokio::io::duplex(1 << 20);
        let (provider_side, mut provider) = tokio::io::duplex(1 << 20);
        let body = br#"{"model":"m","tools":[{"type":"web_search_20260209","name":"web_search"}]}"#;
        let head = format!(
            "POST /_link/model/v1/messages HTTP/1.1\r\nx-api-key: sk-ant-api03-link-wire\r\n\
             Content-Length: {}\r\n\r\n",
            body.len()
        );
        // The first bytes of the body come with the head; the rest later.
        let (first, later) = body.split_at(10);
        let key = key("anthropic");
        let head_bytes = wired(head.as_bytes());
        let wire = tokio::spawn(async move {
            let pool = Pool::new();
            relay_to(
                link_sandbox_route::Unsaid(wire),
                &head_bytes,
                first.to_vec(),
                &key,
                false,
                &pool,
                WayOut::new(&Identity::default(), "direct"),
                &UNCOUNTED,
                |host| async move {
                    assert_eq!(host, "api.anthropic.com");
                    Ok(provider_side)
                },
            )
            .await
        });
        program.write_all(later).await.unwrap();
        let mut got = vec![0u8; 4096];
        let n = provider.read(&mut got).await.unwrap();
        let got = String::from_utf8_lossy(&got[..n]).to_string();
        assert!(got.contains("x-api-key: sk-real-key\r\n"), "{got}");
        assert!(!got.contains("link-wire"), "{got}");
        assert!(got.ends_with(r#"{"model":"m"}"#), "{got}");
        provider
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
            .await
            .unwrap();
        drop(provider);
        let mut answer = String::new();
        program.read_to_string(&mut answer).await.unwrap();
        assert!(answer.ends_with("\r\n\r\nok"), "{answer}");
        wire.await.unwrap().unwrap();
    }

    /// An address that sends its caller elsewhere is never followed there:
    /// the program is told, which holds no key.
    #[tokio::test]
    async fn a_key_never_follows_a_redirect() {
        let (mut program, wire) = tokio::io::duplex(1 << 16);
        let (provider_side, mut provider) = tokio::io::duplex(1 << 16);
        let at = link_model_contract::route::At::new("openai", "https://gw.example/v1").unwrap();
        let key = link_model_contract::route::ModelKey {
            at: Some(at.into()),
            ..key("openai")
        };
        let body = br#"{"model":"m","messages":[]}"#;
        let head = wired(
            format!(
                "POST /_link/model-at/v1/chat/completions HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
                body.len()
            )
            .as_bytes(),
        );
        let wire = tokio::spawn(async move {
            let mut once = Some(provider_side);
            relay_to(
                link_sandbox_route::Unsaid(wire),
                &head,
                body.to_vec(),
                &key,
                false,
                &Pool::new(),
                WayOut::new(&Identity::default(), "direct"),
                &UNCOUNTED,
                |host| {
                    assert_eq!(host, "gw.example");
                    let side = once.take().expect("one connection");
                    async move { Ok(side) }
                },
            )
            .await
        });
        let mut got = vec![0u8; 4096];
        let n = provider.read(&mut got).await.unwrap();
        assert!(String::from_utf8_lossy(&got[..n]).contains("sk-real-key"));
        provider
            .write_all(
                b"HTTP/1.1 307 Temporary Redirect\r\n\
                  Location: https://elsewhere.example/v1\r\nContent-Length: 0\r\n\r\n",
            )
            .await
            .unwrap();
        drop(provider);
        let mut answer = String::new();
        program.read_to_string(&mut answer).await.unwrap();
        assert!(answer.starts_with("HTTP/1.1 307"), "{answer}");
        assert!(!answer.contains("sk-real-key"), "{answer}");
        wire.await.unwrap().unwrap();
    }

    /// A model's answer through the verb: asked uncompressed, passed on
    /// as it came, its usage counted, and not a word of it kept.
    #[tokio::test]
    async fn a_models_answer_is_counted_as_it_passes() {
        let counter = crate::bridge::usage::Counter::new();
        let (mut program, wire) = tokio::io::duplex(1 << 20);
        let (provider_side, mut provider) = tokio::io::duplex(1 << 20);
        let phrase = "the purple walrus sings at noon";
        let body = format!(
            r#"{{"model":"m","stream":true,"messages":[{{"role":"user","content":"{phrase}"}}]}}"#
        );
        let head = format!(
            "POST /_link/model/v1/messages HTTP/1.1\r\nAccept-Encoding: gzip, br\r\n\
             Content-Length: {}\r\n\r\n",
            body.len()
        );
        let head = wired(head.as_bytes());
        let key = key("anthropic");
        let events = [
            json!({"type": "message_start", "message": {"usage": {"input_tokens": 12,
                "cache_read_input_tokens": 30, "output_tokens": 1}}}),
            json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": phrase}}),
            json!({"type": "message_delta", "usage": {"output_tokens": 8}}),
        ];
        let sse: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
        let answer = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n\
             {:x}\r\n{sse}\r\n0\r\n\r\n",
            sse.len()
        );
        let provider_answers = async {
            // The request as the proxy writes it again, read by its
            // framing (its head, then its Content-Length), never by how
            // its body's keys happen to be ordered, and given ten seconds.
            let mut seen = Vec::new();
            let mut buf = vec![0u8; 4096];
            let read = async {
                loop {
                    if let Some(end) = seen.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&seen[..end]).to_lowercase();
                        let length: usize = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:"))
                            .and_then(|v| v.trim().parse().ok())
                            .expect("the request's length");
                        if seen.len() >= end + 4 + length {
                            break;
                        }
                    }
                    let n = provider.read(&mut buf).await.unwrap();
                    assert!(n > 0, "the request ended early");
                    seen.extend_from_slice(&buf[..n]);
                }
            };
            tokio::time::timeout(std::time::Duration::from_secs(10), read)
                .await
                .expect("the whole request within ten seconds");
            let end = seen.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
            let sent: serde_json::Value = serde_json::from_slice(&seen[end + 4..]).unwrap();
            assert_eq!(sent["stream"], true, "{sent}");
            assert_eq!(sent["messages"][0]["content"], phrase, "{sent}");
            // Split mid-event, as a stream comes.
            let (a, b) = answer.as_bytes().split_at(answer.len() / 2);
            provider.write_all(a).await.unwrap();
            provider.write_all(b).await.unwrap();
            String::from_utf8(seen).unwrap()
        };
        let pool = Pool::new();
        let relayed = relay_to(
            link_sandbox_route::Unsaid(wire),
            &head,
            body.as_bytes().to_vec(),
            &key,
            false,
            &pool,
            WayOut::new(&Identity::default(), "direct"),
            &counter,
            |_| async { Ok(provider_side) },
        );
        let (sent, relayed) = tokio::join!(provider_answers, relayed);
        relayed.unwrap();
        assert!(sent.contains("Accept-Encoding: identity\r\n"), "{sent}");
        assert!(!sent.contains("gzip"), "{sent}");
        let mut got = String::new();
        program.read_to_string(&mut got).await.unwrap();
        assert!(
            got.ends_with(&answer[answer.find("\r\n\r\n").unwrap() + 4..]),
            "{got}"
        );
        let counted = counter.now();
        assert_eq!(
            counted,
            link_measure_contract::client::Tokens {
                requests: 1,
                uncached: 12,
                cache_read: 30,
                output: 8,
                ..Default::default()
            }
        );
        assert!(!format!("{counted:?}").contains("walrus"));
    }

    /// A program is told its provider wasn't reached, never how: the
    /// whole error, which can name what's outside the sandbox, is the
    /// caller's to log.
    #[tokio::test]
    async fn a_provider_unreached_is_told_in_fixed_words() {
        let (mut program, wire) = tokio::io::duplex(1 << 20);
        let head = wired(b"POST /_link/model/v1/messages HTTP/1.1\r\nContent-Length: 2\r\n\r\n");
        let key = key("anthropic");
        let pool = Pool::<tokio::io::DuplexStream>::new();
        let counter = crate::bridge::usage::Counter::new();
        let relayed = relay_to(
            link_sandbox_route::Unsaid(wire),
            &head,
            b"{}".to_vec(),
            &key,
            false,
            &pool,
            WayOut::new(&Identity::default(), "direct"),
            &counter,
            |_| async { anyhow::bail!("reading /outside/exit.sock: the exit said its name") },
        );
        let mut told = String::new();
        let (relayed, read) = tokio::join!(relayed, program.read_to_string(&mut told));
        read.unwrap();
        assert!(told.starts_with("HTTP/1.1 502 "), "{told}");
        let body = told.split_once("\r\n\r\n").unwrap().1;
        assert_eq!(
            body,
            "Link's sandbox: couldn't reach api.anthropic.com: try again\n"
        );
        let kept = format!("{:#}", relayed.unwrap_err());
        assert!(kept.contains("/outside/exit.sock"), "{kept}");
    }

    /// A request the provider took is counted though no answer came: it
    /// closed later with nothing said, or the wait for it ended. One no
    /// provider was reached for, or that it refused, isn't.
    #[tokio::test]
    async fn a_request_sent_and_never_answered_is_counted_without_usage() {
        let counts = async |answer: Option<&'static [u8]>, reached: bool| {
            let counter = crate::bridge::usage::Counter::new();
            let (_program, wire) = tokio::io::duplex(1 << 20);
            let (origin, mut provider) = tokio::io::duplex(1 << 20);
            let head =
                wired(b"POST /_link/model/v1/messages HTTP/1.1\r\nContent-Length: 2\r\n\r\n");
            let key = key("anthropic");
            let pool = Pool::new();
            let relayed = link_sandbox_route::io::TEST_IDLE.scope(
                std::time::Duration::from_millis(300),
                relay_to(
                    link_sandbox_route::Unsaid(wire),
                    &head,
                    b"{}".to_vec(),
                    &key,
                    false,
                    &pool,
                    WayOut::new(&Identity::default(), "direct"),
                    &counter,
                    |_| async move {
                        anyhow::ensure!(reached, "no way out");
                        Ok(origin)
                    },
                ),
            );
            let answering = async {
                if let Some(answer) = answer {
                    provider.write_all(answer).await.unwrap();
                }
            };
            let (relayed, ()) = tokio::join!(relayed, answering);
            assert_eq!(relayed.is_ok(), answer.is_some());
            let now = counter.now();
            (now.requests, now.unmetered)
        };
        assert_eq!(counts(None, true).await, (1, 1));
        assert_eq!(counts(None, false).await, (0, 0));
        let refused = b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n";
        assert_eq!(counts(Some(refused), true).await, (0, 0));
    }

    /// A provider that takes the request and never answers holds no
    /// connection past the idle time.
    #[tokio::test]
    async fn a_silent_provider_ends_when_idle() {
        let (_program, wire) = tokio::io::duplex(1 << 20);
        let (origin, _provider) = tokio::io::duplex(1 << 20);
        let head = wired(b"POST /_link/model/v1/messages HTTP/1.1\r\nContent-Length: 2\r\n\r\n");
        let pool = Pool::new();
        let key = key("anthropic");
        let relayed = link_sandbox_route::io::TEST_IDLE.scope(
            std::time::Duration::from_millis(300),
            relay_to(
                link_sandbox_route::Unsaid(wire),
                &head,
                b"{}".to_vec(),
                &key,
                false,
                &pool,
                WayOut::new(&Identity::default(), "direct"),
                &UNCOUNTED,
                |_| async { Ok(origin) },
            ),
        );
        let ended = tokio::time::timeout(std::time::Duration::from_secs(5), relayed)
            .await
            .expect("a silent provider held the request open");
        assert!(format!("{:#}", ended.unwrap_err()).contains("nothing crossed"));
    }

    #[tokio::test]
    async fn the_next_request_goes_on_the_same_connection() {
        let (origin, mut provider) = tokio::io::duplex(1 << 20);
        let origin = std::sync::Mutex::new(Some(origin));
        let pool = Pool::new();
        // The provider answers each request on its one connection, the
        // second in chunks, as a stream comes.
        let answering = tokio::spawn(async move {
            let mut seen = Vec::new();
            let mut buf = vec![0u8; 4096];
            for answer in [
                &b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\none"[..],
                b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\ntwo\r\n0\r\n\r\n",
            ] {
                while !seen.ends_with(b"{}") {
                    let n = provider.read(&mut buf).await.unwrap();
                    assert!(n > 0);
                    seen.extend_from_slice(&buf[..n]);
                }
                seen.clear();
                provider.write_all(answer).await.unwrap();
            }
            provider
        });
        let head = wired(b"POST /_link/model/v1/messages HTTP/1.1\r\nContent-Length: 2\r\n\r\n");
        for want in ["one", "3\r\ntwo\r\n0\r\n\r\n"] {
            let (mut program, wire) = tokio::io::duplex(1 << 20);
            let connect = |_| async { origin.lock().unwrap().take().within("dialed twice") };
            relay_to(
                link_sandbox_route::Unsaid(wire),
                &head,
                b"{}".to_vec(),
                &key("anthropic"),
                false,
                &pool,
                WayOut::new(&Identity::default(), "direct"),
                &UNCOUNTED,
                connect,
            )
            .await
            .unwrap();
            let mut answer = String::new();
            program.read_to_string(&mut answer).await.unwrap();
            assert!(answer.contains("Connection: close\r\n"), "{answer}");
            assert!(answer.ends_with(want), "{answer}");
        }
        let _provider = answering.await.unwrap();
    }

    /// A pooled connection the provider closed as the request went out
    /// (it waited too long) costs nothing: the request goes again, once,
    /// on a new connection.
    #[tokio::test]
    async fn a_pooled_connection_that_closed_is_tried_again_fresh() {
        let (first, mut dying) = tokio::io::duplex(1 << 20);
        let (second, mut fresh) = tokio::io::duplex(1 << 20);
        let origins = std::sync::Mutex::new(vec![second, first]);
        let pool = Pool::new();
        let read_request = |seen: &mut Vec<u8>, n: usize, buf: &[u8]| {
            seen.extend_from_slice(&buf[..n]);
            seen.ends_with(b"{}")
        };
        let answering = tokio::spawn(async move {
            let mut buf = vec![0u8; 4096];
            // The first connection answers once, reads the next request,
            // and closes.
            for answer in [&b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\none"[..], b""] {
                let mut seen = Vec::new();
                loop {
                    let n = dying.read(&mut buf).await.unwrap();
                    if read_request(&mut seen, n, &buf) {
                        break;
                    }
                }
                dying.write_all(answer).await.unwrap();
            }
            drop(dying);
            // The new one answers the request again.
            let mut seen = Vec::new();
            loop {
                let n = fresh.read(&mut buf).await.unwrap();
                if read_request(&mut seen, n, &buf) {
                    break;
                }
            }
            fresh
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\ntwo")
                .await
                .unwrap();
            fresh
        });
        let head = wired(b"POST /_link/model/v1/messages HTTP/1.1\r\nContent-Length: 2\r\n\r\n");
        for want in ["one", "two"] {
            let (mut program, wire) = tokio::io::duplex(1 << 20);
            let connect = |_| async { origins.lock().unwrap().pop().within("dialed too often") };
            relay_to(
                link_sandbox_route::Unsaid(wire),
                &head,
                b"{}".to_vec(),
                &key("anthropic"),
                false,
                &pool,
                WayOut::new(&Identity::default(), "direct"),
                &UNCOUNTED,
                connect,
            )
            .await
            .unwrap();
            let mut answer = String::new();
            program.read_to_string(&mut answer).await.unwrap();
            assert!(answer.ends_with(want), "{answer}");
        }
        let _provider = answering.await.unwrap();
    }

    /// A pooled connection that took the request and closed a while
    /// later, with no answer, may have run it: it isn't sent again.
    #[tokio::test]
    #[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
    async fn a_request_the_provider_may_have_run_isnt_sent_again() {
        let (first, mut dying) = tokio::io::duplex(1 << 20);
        let origins = std::sync::Mutex::new(vec![first]);
        let dials = std::sync::atomic::AtomicUsize::new(0);
        let pool = Pool::new();
        let answering = tokio::spawn(async move {
            let mut buf = vec![0u8; 4096];
            let mut requests = 0;
            for answer in [&b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\none"[..], b""] {
                let mut seen = Vec::new();
                while !seen.ends_with(b"{}") {
                    let n = dying.read(&mut buf).await.unwrap();
                    seen.extend_from_slice(&buf[..n]);
                }
                requests += 1;
                if answer.is_empty() {
                    tokio::time::sleep(CLOSED_AT_ONCE * 2).await;
                }
                dying.write_all(answer).await.unwrap();
            }
            requests
        });
        let head = wired(b"POST /_link/model/v1/messages HTTP/1.1\r\nContent-Length: 2\r\n\r\n");
        for answers in [true, false] {
            let (mut program, wire) = tokio::io::duplex(1 << 20);
            let connect = |_| async {
                dials.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                origins.lock().unwrap().pop().within("dialed again")
            };
            let relayed = relay_to(
                link_sandbox_route::Unsaid(wire),
                &head,
                b"{}".to_vec(),
                &key("anthropic"),
                false,
                &pool,
                WayOut::new(&Identity::default(), "direct"),
                &UNCOUNTED,
                connect,
            )
            .await;
            let mut answer = String::new();
            program.read_to_string(&mut answer).await.unwrap();
            assert_eq!(relayed.is_ok(), answers, "{answer}");
        }
        // Two requests on the one connection, and no second dialed.
        assert_eq!(answering.await.unwrap(), 2);
        assert_eq!(dials.load(std::sync::atomic::Ordering::Relaxed), 1);
    }
}
