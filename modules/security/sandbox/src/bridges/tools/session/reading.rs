//! What a tool's server says, and what it's answered.

use anyhow::ensure;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt};
use tokio::sync::mpsc;

use super::super::{MAX_MESSAGE, room::parsed};
use super::{Answered, Session};

/// The answers to a server's own requests kept until it reads them: one
/// that asks on without reading is answered no more past these.
const MOST_REPLIES: usize = 1024;

/// The server's messages: answers to the requests waiting on them; its
/// own requests of the client answered here (a ping), or refused, since
/// the client is in the sandbox (its folders, a model to sample, you);
/// its notifications dropped. What it says to the server is sent by a task
/// of its own: this one alone reads the server, which may be blocked writing
/// to it while a message fills its input.
pub(super) async fn read_server(session: std::sync::Weak<Session>, stdout: impl AsyncRead + Unpin) {
    let (replies, said) = mpsc::channel(MOST_REPLIES);
    tokio::spawn(reply_server(session.clone(), said));
    let mut reader = tokio::io::BufReader::new(stdout);
    loop {
        let line = match read_line(&mut reader).await {
            Ok(Some(line)) => line,
            _ => break,
        };
        let Some(session) = session.upgrade() else {
            break;
        };
        // As it's parsed, and as it's passed on.
        let part = session.part.get();
        let held = part.map(|part| part.take(parsed(&line) + line.len()));
        let held = match held.transpose() {
            Ok(held) => held,
            Err(full) => {
                session.unheld(&line, full);
                continue;
            }
        };
        let Ok(mut message) = serde_json::from_slice::<Value>(&line) else {
            continue;
        };
        drop(line);
        let (id, method) = (message.get("id"), message.get("method"));
        match (id, method) {
            (Some(id), Some(method)) => {
                let answer = match method.as_str() {
                    Some("ping") => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
                    _ => json!({"jsonrpc": "2.0", "id": id, "error": {
                        "code": -32601,
                        "message": "Link's sandbox doesn't pass a tool's requests to the client"
                    }}),
                };
                if let Err(err) = replies.try_send(answer) {
                    link_format::daemon::warn!("answering tool {}: {err}", session.tool);
                }
            }
            (Some(id), None) => {
                let waiting = session.pending().remove(&id.to_string());
                session.given(&mut message);
                if let Some(tx) = waiting {
                    Answered::new(message, held).to(tx);
                }
            }
            _ => {}
        }
    }
    // Ended: whatever waits on it is answered with an error, and the
    // session is gone, so its next call starts another.
    if let Some(session) = session.upgrade() {
        session.ended.send_replace(true);
        session.pending().clear();
    }
}

/// Sends the server each of `said`, until there's no more or it's gone.
async fn reply_server(session: std::sync::Weak<Session>, mut said: mpsc::Receiver<Value>) {
    while let Some(reply) = said.recv().await {
        let Some(session) = session.upgrade() else {
            return;
        };
        if let Err(err) = session.send(&reply).await {
            link_format::daemon::warn!("answering tool {}: {err:#}", session.tool);
            return;
        }
    }
}

/// One line of at most [`MAX_MESSAGE`], without its end; None at the end.
pub(super) async fn read_line<R: tokio::io::AsyncBufRead + Unpin>(
    reader: &mut R,
) -> anyhow::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    let n = (&mut *reader)
        .take(MAX_MESSAGE as u64 + 1)
        .read_until(b'\n', &mut line)
        .await?;
    if n == 0 {
        return Ok(None);
    }
    ensure!(
        line.len() <= MAX_MESSAGE,
        "a message over {} MB",
        MAX_MESSAGE / 1024 / 1024
    );
    while line.last().is_some_and(|b| *b == b'\n' || *b == b'\r') {
        line.pop();
    }
    Ok(Some(line))
}
