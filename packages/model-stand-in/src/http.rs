//! The stand-in over HTTP/1.1: each request on a connection read whole,
//! then answered as [`StandIn::answer`] says, whole or streamed in
//! chunks, waiting its `delay` first and its `gap` between pieces of text.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::{Answer, Held, Request, StandIn};

/// The most a request's head may be.
const HEAD_MOST: usize = 64 << 10;
/// The most a request's body may be.
const BODY_MOST: usize = 64 << 20;
/// The least time between the pieces of a stream that never ends.
const FOREVER_GAP: std::time::Duration = std::time::Duration::from_millis(5);
/// The most connection failures kept for [`Listening::failures`].
const FAILURES_KEPT: usize = 64;

/// The stand-in answering on a port of this machine, until dropped.
pub struct Listening {
    port: u16,
    stopped: Arc<AtomicBool>,
    failures: Arc<Mutex<Vec<String>>>,
    /// Its stand-in, whose held answers go once it's dropped.
    stand_in: StandIn,
}

impl Listening {
    /// Its port, on 127.0.0.1.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Its address, `http://127.0.0.1:<port>`.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// Why each connection that failed did, the most recent kept.
    pub fn failures(&self) -> Vec<String> {
        self.failures
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.stand_in.let_go();
        // Its accept wakes for this connection and sees it's stopped.
        if let Err(err) = TcpStream::connect(("127.0.0.1", self.port)) {
            self.failures
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(format!("waking its listener to stop: {err}"));
        }
    }
}

pub fn listen(stand_in: StandIn, port: u16) -> anyhow::Result<Listening> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|err| anyhow::anyhow!("the stand-in's port {port}: {err}"))?;
    let port = listener.local_addr()?.port();
    let stopped = Arc::new(AtomicBool::new(false));
    let failures = Arc::new(Mutex::new(Vec::new()));
    let (stop, failed) = (stopped.clone(), failures.clone());
    let held = stand_in.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            let (stand_in, failed) = (stand_in.clone(), failed.clone());
            std::thread::spawn(move || {
                let served = conn.map_err(anyhow::Error::from).and_then(|conn| {
                    conn.set_nodelay(true)?;
                    serve(&stand_in, conn)
                });
                if let Err(err) = served {
                    let mut failed = failed.lock().unwrap_or_else(|e| e.into_inner());
                    if failed.len() == FAILURES_KEPT {
                        failed.remove(0);
                    }
                    failed.push(format!("{err:#}"));
                }
            });
        }
    });
    Ok(Listening {
        port,
        stopped,
        failures,
        stand_in: held,
    })
}

pub fn serve(stand_in: &StandIn, stream: impl Read + Write) -> anyhow::Result<()> {
    let mut reader = BufReader::new(stream);
    while let Some((request, headers, close)) = read_request(&mut reader)? {
        let answer = stand_in.answer_heard(&request, headers);
        let ended = write_answer(stand_in, reader.get_mut(), &answer, close)?;
        if close || ended {
            break;
        }
    }
    Ok(())
}

/// A request's headers, by lowercase name.
type Headers = Vec<(String, String)>;

/// The next request on `reader`, its headers, and whether its connection
/// closes after it; none once the connection ends between requests.
fn read_request(reader: &mut impl BufRead) -> anyhow::Result<Option<(Request, Headers, bool)>> {
    let mut head = Vec::new();
    loop {
        let mut line = Vec::new();
        if reader.read_until(b'\n', &mut line)? == 0 {
            anyhow::ensure!(
                head.is_empty(),
                "the connection ended inside a request's head"
            );
            return Ok(None);
        }
        let blank = line == b"\r\n" || line == b"\n";
        head.extend_from_slice(&line);
        anyhow::ensure!(head.len() <= HEAD_MOST, "a request's head past 64 KiB");
        if blank && head.len() > line.len() {
            break;
        }
        if blank {
            // A blank line between requests.
            head.clear();
        }
    }
    let head = String::from_utf8(head)?;
    let mut lines = head.lines();
    let first = lines.next().unwrap_or_default();
    let mut words = first.split_whitespace();
    let (Some(method), Some(target)) = (words.next(), words.next()) else {
        anyhow::bail!("not an HTTP request: {first:?}");
    };
    let (mut length, mut chunked, mut close) = (0usize, false, false);
    let mut headers = Vec::new();
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
        headers.push((name.clone(), value.to_string()));
        match name.as_str() {
            "content-length" => length = value.parse()?,
            "transfer-encoding" => chunked = value.eq_ignore_ascii_case("chunked"),
            "connection" => close = value.eq_ignore_ascii_case("close"),
            _ => {}
        }
    }
    let body = match chunked {
        true => read_chunked(reader)?,
        false => {
            anyhow::ensure!(length <= BODY_MOST, "a request's body past 64 MiB");
            let mut body = vec![0; length];
            reader.read_exact(&mut body)?;
            body
        }
    };
    Ok(Some((
        Request {
            method: method.to_string(),
            path: target.split('?').next().unwrap_or_default().to_string(),
            body,
        },
        headers,
        close,
    )))
}

fn read_chunked(reader: &mut impl BufRead) -> anyhow::Result<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let mut size = String::new();
        reader.read_line(&mut size)?;
        let size = size.trim().split(';').next().unwrap_or_default();
        let size = usize::from_str_radix(size, 16)?;
        if size == 0 {
            // Its trailers, to the blank line.
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
                    return Ok(body);
                }
            }
        }
        anyhow::ensure!(
            body.len() + size <= BODY_MOST,
            "a request's body past 64 MiB"
        );
        let at = body.len();
        body.resize(at + size, 0);
        reader.read_exact(&mut body[at..])?;
        let mut end = [0u8; 2];
        reader.read_exact(&mut end)?;
    }
}

/// Writes `answer`: whole, or streamed in chunks, its text's pieces its
/// `gap` apart, after its `delay`, its held part once let go. With
/// `close`, it says its connection ends after it. Whether its connection
/// ended with it: a stream cut short, or one never ending that its
/// reader left.
#[expect(
    clippy::disallowed_methods,
    reason = "the wait is the answer's own: a model's time before it begins and between its pieces"
)]
fn write_answer(
    stand_in: &StandIn,
    out: &mut impl Write,
    answer: &Answer,
    close: bool,
) -> anyhow::Result<bool> {
    std::thread::sleep(answer.delay);
    if let Some(Held::Whole(n)) = answer.held {
        stand_in.wait_let_go(n);
    }
    let reason = match answer.status {
        200 => "OK",
        404 => "Not Found",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        _ => "Status",
    };
    let mut head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\n",
        answer.status, answer.content_type
    );
    if close {
        head.push_str("Connection: close\r\n");
    }
    if !answer.streamed() {
        let whole = answer.body();
        out.write_all(format!("{head}Content-Length: {}\r\n\r\n", whole.len()).as_bytes())?;
        out.write_all(&whole)?;
        out.flush()?;
        return Ok(false);
    }
    out.write_all(format!("{head}Transfer-Encoding: chunked\r\n\r\n").as_bytes())?;
    out.flush()?;
    let chunk = |out: &mut dyn Write, bytes: &[u8]| -> std::io::Result<()> {
        out.write_all(format!("{:x}\r\n", bytes.len()).as_bytes())?;
        out.write_all(bytes)?;
        out.write_all(b"\r\n")?;
        out.flush()
    };
    let mut texts = 0;
    let texts_in = answer.pieces.iter().any(|p| p.text);
    for (i, piece) in answer.pieces.iter().enumerate() {
        if answer.cut_after == Some(i) {
            // Broken off: no end of its chunks, its connection closed.
            return Ok(true);
        }
        if piece.text {
            if answer.forever {
                // Its first text again and again, until its reader goes.
                while chunk(out, &piece.bytes).is_ok() {
                    std::thread::sleep(answer.gap.max(FOREVER_GAP));
                }
                return Ok(true);
            }
            if texts > 0 {
                std::thread::sleep(answer.gap);
            }
            texts += 1;
        }
        chunk(out, &piece.bytes)?;
        // Its rest after its first text, or after its first piece where
        // it has no text (a call).
        let first = match texts_in {
            true => piece.text && texts == 1,
            false => i == 0,
        };
        if first && let Some(Held::Rest(n)) = answer.held {
            stand_in.wait_let_go(n);
        }
    }
    out.write_all(b"0\r\n\r\n")?;
    out.flush()?;
    Ok(false)
}
