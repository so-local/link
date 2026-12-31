//! A provider's answer on its way to the program: its head read whole
//! before any of it counts as an answer, and the key it was asked with
//! starred out of a refusal that repeats it.

use super::room::Whose;
use crate::bridge::refusals::{self, Came, Refusals};
use link_model_contract::chat::Failure;
use link_model_contract::route::account::AccountUrl;
use link_sandbox_route::http::AnswerHead;
use link_secretive::Secret;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// The longest head that's waited for before it's passed on to be read,
/// whole or not.
const HEAD_MAX: usize = 64 * 1024;

/// The most of a refusal that's read: it's held whole to be looked in.
const REFUSAL_MAX: usize = 1024 * 1024;

/// An answer's start, as it was read.
pub(super) enum Start {
    /// Its head, any 1xx before it, and what came with them.
    Head(Vec<u8>),
    /// The connection closed first, after this much.
    Cut(Vec<u8>),
}

/// Reads `origin` until its answer's head is whole.
pub(super) async fn start<O: AsyncRead + Unpin>(origin: &mut O) -> Start {
    let mut read = Vec::new();
    while last_head(&read).is_none() && read.len() < HEAD_MAX {
        // An error reading is a connection that's gone, as its end is.
        if !matches!(origin.read_buf(&mut read).await, Ok(1..)) {
            return Start::Cut(read);
        }
    }
    Start::Head(read)
}

/// The answer's own head in `read`, past any 1xx, and where it ends.
fn last_head(read: &[u8]) -> Option<(&[u8], usize)> {
    let mut at = 0;
    loop {
        let end = at + read[at..].windows(4).position(|end| end == b"\r\n\r\n")? + 4;
        let head = &read[at..end];
        let more = AnswerHead::parse(head)
            .is_ok_and(|head| (100..200).contains(&head.code) && head.code != 101);
        if !more {
            return Some((head, end));
        }
        at = end;
    }
}

/// Where how a call went is kept ([`Refusals`]), said before the program
/// has all of it: what runs the program may ask as soon as it's told.
pub(super) struct Outcome<'a> {
    pub whose: &'a Whose,
    pub provider: &'a str,
    /// The chat it was asked in, for a call that a model runs.
    pub chat: Option<String>,
    /// Where the endpoint's owner buys more.
    pub account_url: Option<AccountUrl>,
    /// Whether the endpoint is at an address its owner set.
    pub own_address: bool,
}

impl Outcome<'_> {
    pub(super) fn keep(&self, mut came: Came) {
        if let Came::Refused(refusal) = &mut came {
            refusal.own_address = self.own_address;
            if refusal.limited.more {
                refusal.account_url.clone_from(&self.account_url);
            }
        }
        if let Some(chat) = &self.chat {
            Refusals::shared().keep(&self.whose.0, chat, came, std::time::Instant::now());
        }
    }

    /// Kept as what the refusal `told` says, its key starred out.
    fn refused(&self, told: &[u8]) {
        let read = last_head(told)
            .and_then(|(head, end)| Some((AnswerHead::parse(head).ok()?, &told[end..])));
        self.keep(match read {
            Some((head, body)) => {
                let header = |name: &str| {
                    let mut headers = head.headers.iter();
                    let named = headers.find(|header| header.name.eq_ignore_ascii_case(name));
                    named.map(|header| header.value)
                };
                refusals::came(self.provider, head.code, header, body)
            }
            None => Came::Failed,
        });
    }
}

/// Passes `origin`'s answer to the request `asked` starts, `start` of it read already, to `client`, and
/// whether `origin` can carry another request. A success goes as it comes.
/// Any other is read first, and goes with `key` starred out.
pub(super) async fn passed<O, C>(
    start: &[u8],
    origin: &mut O,
    client: &mut C,
    host: &str,
    asked: &[u8],
    key: &Secret,
    outcome: &Outcome<'_>,
) -> anyhow::Result<bool>
where
    O: AsyncRead + Unpin,
    C: AsyncWrite + Unpin,
{
    let head = last_head(start);
    let success = head
        .and_then(|(head, _)| AnswerHead::parse(head).ok())
        .is_some_and(|head| (200..300).contains(&head.code) || head.code == 101);
    let mut origin = start.chain(origin);
    if success {
        outcome.keep(Came::Answered);
        return link_sandbox_route::pool::answer(&mut origin, client, host, asked).await;
    }
    let mut told = Vec::new();
    let mut origin = origin.take(REFUSAL_MAX as u64);
    let answer = link_sandbox_route::pool::answer(&mut origin, &mut told, host, asked).await;
    let mut told = starred(told, key);
    match head {
        // Its head said nothing that could be passed on.
        Some(_) if told.is_empty() => {
            outcome.keep(Came::of(Failure::Unreached));
            let body = format!("Link's sandbox: {host} answered in a way Link can't read\n");
            told = format!(
                "HTTP/1.1 502 Bad Gateway\r\nContent-Type: text/plain\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .into_bytes();
        }
        Some(_) => outcome.refused(&told),
        None => outcome.keep(Came::of(Failure::Unreached)),
    }
    // What came of a refusal cut short is still told.
    client.write_all(&told).await?;
    client.flush().await?;
    answer
}

/// `answer` with `key` starred out, wherever its chunks cut it.
fn starred(answer: Vec<u8>, key: &Secret) -> Vec<u8> {
    let mut answer = match last_head(&answer) {
        Some((head, end)) => match unreadable(head).or_else(|| unchunked(head, &answer[end..])) {
            Some(whole) => whole,
            None => answer,
        },
        None => answer,
    };
    let key = key.expose().as_bytes();
    let mut at = 0;
    while !key.is_empty()
        && let Some(found) = answer[at..].windows(key.len()).position(|w| w == key)
    {
        at += found + key.len();
        answer[at - key.len()..at].fill(b'*');
    }
    answer
}

/// A refusal of `head` that says its status and why there's no more, if
/// its body is coded: it's asked for plain, and one that isn't can't be
/// looked in for the key. Asking again helps only where its status says so.
fn unreadable(head: &[u8]) -> Option<Vec<u8>> {
    let head = AnswerHead::parse(head).ok()?;
    let coded = head.headers.iter().any(|header| {
        let plain: &[&str] = match header.name.to_ascii_lowercase().as_str() {
            "content-encoding" => &["identity", ""],
            "transfer-encoding" => &["chunked", "identity", ""],
            _ => return false,
        };
        let mut codings = header.value.split(',').map(str::trim);
        codings.any(|coding| !plain.iter().any(|plain| coding.eq_ignore_ascii_case(plain)))
    });
    // One with no body has nothing to look in.
    if !coded || head.code == 304 {
        return None;
    }
    let next = match head.code {
        408 | 429 | 500..=599 => ": ask again",
        _ => "",
    };
    let body = format!(
        "Link's sandbox: the provider refused with {}, and its words came in a coding Link \
         can't look in for the key{next}\n",
        head.code
    );
    let mut out = format!("{}\r\n", head.status);
    for header in &head.headers {
        let of_its_body = ["transfer-encoding", "trailer"]
            .iter()
            .any(|name| header.name.eq_ignore_ascii_case(name))
            || header.name.to_ascii_lowercase().starts_with("content-");
        if !of_its_body {
            out.push_str(&format!("{}: {}\r\n", header.name, header.value));
        }
    }
    let length = body.len();
    out.push_str(&format!(
        "Content-Type: text/plain\r\nContent-Length: {length}\r\n\r\n{body}"
    ));
    Some(out.into_bytes())
}

/// An answer of `head` and `body` with its length said in place of its
/// chunks, if it came in them.
fn unchunked(head: &[u8], mut body: &[u8]) -> Option<Vec<u8>> {
    let head = AnswerHead::parse(head).ok()?;
    let named = |header: &str, name: &str| header.eq_ignore_ascii_case(name);
    if !head.headers.iter().any(|header| {
        named(&header.name, "transfer-encoding")
            && header.value.to_ascii_lowercase().contains("chunked")
    }) {
        return None;
    }
    let mut whole = Vec::new();
    // Its reader followed its chunks already: one that isn't whole is
    // where the answer was cut.
    while let Some(line) = body.windows(2).position(|end| end == b"\r\n") {
        let size = String::from_utf8_lossy(&body[..line]);
        let size = size.split(';').next().unwrap_or_default().trim();
        let Ok(size @ 1..) = usize::from_str_radix(size, 16) else {
            break;
        };
        let rest = &body[line + 2..];
        whole.extend_from_slice(&rest[..size.min(rest.len())]);
        body = rest.get(size.saturating_add(2)..).unwrap_or_default();
    }
    let mut out = format!("{}\r\n", head.status);
    for header in &head.headers {
        let framing = ["transfer-encoding", "content-length", "trailer"];
        if !framing.iter().any(|name| named(&header.name, name)) {
            out.push_str(&format!("{}: {}\r\n", header.name, header.value));
        }
    }
    out.push_str(&format!("Content-Length: {}\r\n\r\n", whole.len()));
    let mut out = out.into_bytes();
    out.append(&mut whole);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{key, wired};
    use super::*;

    /// What the program is told, and what's counted, when its provider
    /// says each of `pieces` and closes.
    async fn answered(pieces: &[&[u8]]) -> (String, link_measure_contract::client::Tokens) {
        let counter = crate::bridge::usage::Counter::new();
        let (mut program, wire) = tokio::io::duplex(1 << 20);
        let (origin, mut provider) = tokio::io::duplex(1 << 20);
        let head = wired(b"POST /_link/model/v1/messages HTTP/1.1\r\nContent-Length: 2\r\n\r\n");
        let (key, pool) = (key("anthropic"), link_sandbox_route::pool::Pool::new());
        let relayed = super::super::relay_to(
            link_sandbox_route::Unsaid(wire),
            &head,
            b"{}".to_vec(),
            &key,
            false,
            &pool,
            crate::bridge::WayOut::new(&Default::default(), "direct"),
            &counter,
            |_| async { Ok(origin) },
        );
        let answering = async move {
            let mut asked = vec![0; 4096];
            assert!(provider.read(&mut asked).await.unwrap() > 0);
            for piece in pieces {
                provider.write_all(piece).await.unwrap();
                tokio::task::yield_now().await;
            }
        };
        let mut told = String::new();
        let within = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            tokio::join!(relayed, answering)
        });
        // Whether it's an error is each case's own: what's said and
        // counted is what's asked here.
        drop(within.await.expect("an answer in ten seconds"));
        program.read_to_string(&mut told).await.unwrap();
        (told, counter.now())
    }

    /// A provider's refusal can repeat the key it was sent: the program
    /// gets the rest of it, wherever the key was and however it came.
    #[tokio::test]
    async fn a_refusal_never_repeats_the_key() {
        let body = "{\"error\": \"sk-real-key isn't sk-real-sk-real-key, sk-rea\"}";
        let whole = format!(
            "HTTP/1.1 401 Unauthorized\r\nX-Asked: sk-real-key\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let hidden = whole
            .replace("sk-real-key", "***********")
            .replace("\r\n\r\n", "\r\nConnection: close\r\n\r\n");
        for size in [1, 7, whole.len()] {
            let pieces: Vec<_> = whole.as_bytes().chunks(size).collect();
            let (told, counted) = answered(&pieces).await;
            assert_eq!(
                told.to_lowercase(),
                hidden.to_lowercase(),
                "in pieces of {size}"
            );
            assert_eq!(counted.requests, 0);
        }
    }

    /// Cut into chunks inside the key, a refusal comes whole, its length
    /// said, with the key gone.
    #[tokio::test]
    async fn a_key_cut_between_chunks_is_never_repeated() {
        let (told, _) = answered(&[
            b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 403 Forbidden\r\n",
            b"Transfer-Encoding: chunked\r\n\r\n9\r\nno sk-rea\r\n",
            b"7;a=b\r\nl-key .\r\n0\r\n\r\n",
        ])
        .await;
        assert!(told.starts_with("HTTP/1.1 "), "{told}");
        assert!(told.contains("Content-Length: 16\r\n"), "{told}");
        assert!(!told.to_lowercase().contains("transfer-encoding"), "{told}");
        assert!(told.ends_with("\r\n\r\nno *********** ."), "{told}");
    }

    /// A refusal nothing here can read could hold the key: the program gets
    /// its status, and words that say why there's no more.
    #[tokio::test]
    async fn a_refusal_that_cant_be_read_is_told_by_its_status() {
        for coded in ["Content-Encoding: gzip", "Transfer-Encoding: gzip, chunked"] {
            let answer = format!(
                "HTTP/1.1 429 Too Many Requests\r\n{coded}\r\nRetry-After: 7\r\nConnection: close\r\n\r\n7\r\nsqueeze\r\n0\r\n\r\n"
            );
            let (told, _) = answered(&[answer.as_bytes()]).await;
            assert!(
                told.starts_with("HTTP/1.1 429 Too Many Requests\r\n"),
                "{told}"
            );
            assert!(told.contains("retry-after: 7\r\n"), "{told}");
            assert!(
                told.ends_with("can't look in for the key: ask again\n"),
                "{told}"
            );
            assert!(
                !told.contains("squeeze") && !told.contains("gzip"),
                "{told}"
            );
        }
    }

    /// Asking again is said only of a refusal that may pass: the same
    /// request with the same key is refused again.
    #[tokio::test]
    async fn only_a_refusal_that_may_pass_is_worth_asking_again() {
        for (status, again) in [
            ("400 Bad Request", false),
            ("401 Unauthorized", false),
            ("402 Payment Required", false),
            ("429 Too Many Requests", true),
            ("503 Service Unavailable", true),
        ] {
            let answer = format!(
                "HTTP/1.1 {status}\r\nContent-Encoding: gzip\r\nContent-Length: 1\r\n\r\nx"
            );
            let (told, _) = answered(&[answer.as_bytes()]).await;
            assert_eq!(told.contains("ask again"), again, "{told}");
            assert!(told.starts_with(&format!("HTTP/1.1 {status}")), "{told}");
        }
    }

    /// An answer whose head can't be read is told as that, never as
    /// nothing.
    #[tokio::test]
    async fn a_head_that_cant_be_read_is_told() {
        for head in ["HTTP/1.1 abc\r\n\r\n", "nothing like it\r\n\r\n"] {
            let (told, _) = answered(&[head.as_bytes()]).await;
            assert!(told.starts_with("HTTP/1.1 502 "), "{told}");
            assert!(told.ends_with("in a way Link can't read\n"), "{told}");
        }
    }

    /// A provider that starts an answer and closes may have run the
    /// request, so it's counted as one whose usage isn't known.
    #[tokio::test]
    async fn an_answer_cut_in_its_head_is_counted() {
        for cut in [&b"H"[..], b"HTTP/1.1 200 OK\r\nContent-Le"] {
            let (told, counted) = answered(&[cut]).await;
            assert!(told.starts_with("HTTP/1.1 502 "), "{told}");
            assert_eq!((counted.requests, counted.unmetered), (1, 1), "{cut:?}");
        }
    }
}
