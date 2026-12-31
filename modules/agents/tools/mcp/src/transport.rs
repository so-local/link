//! Bounded concurrent requests and cancellation without blocking discovery.
use crate::SETTINGS;
use anyhow::ensure;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::mpsc,
    task::JoinSet,
};

/// A message read: a line, or the refusal of one that can't be.
enum Read {
    Line(String),
    Refused(Value),
}

/// Read complete bounded messages independently of in-flight commands. One
/// past `message_max`, or not text, is refused alone, the rest of it
/// dropped.
async fn read(mut input: impl AsyncBufRead + Unpin, sender: mpsc::Sender<anyhow::Result<Read>>) {
    loop {
        let mut line = Vec::new();
        let read = async {
            (&mut input)
                .take(SETTINGS.message_max + 1)
                .read_until(b'\n', &mut line)
                .await?;
            let long = line.len() as u64 > SETTINGS.message_max;
            if long && !line.ends_with(b"\n") {
                skip_line(&mut input).await?;
            }
            Ok::<_, std::io::Error>(long)
        };
        let read = match read.await {
            Ok(_) if line.is_empty() => break,
            Ok(true) => Ok(Read::Refused(crate::error(
                id_of(&line),
                -32600,
                &format!(
                    "the message is over {} bytes, the most one holds, so nothing was run",
                    SETTINGS.message_max
                ),
            ))),
            Ok(false) => Ok(match String::from_utf8(line) {
                Ok(line) => Read::Line(line),
                Err(err) => Read::Refused(crate::error(
                    Value::Null,
                    -32700,
                    &format!("Invalid JSON: {err}"),
                )),
            }),
            Err(err) => Err(err.into()),
        };
        let failed = read.is_err();
        if sender.send(read).await.is_err() {
            // The session ended first, with whatever ended it.
            link_format::aside_failed("send to a listener", &"nothing is listening");
            break;
        }
        if failed {
            break;
        }
    }
}

/// Reads `input` past the end of its line, keeping none of it.
async fn skip_line(input: &mut (impl AsyncBufRead + Unpin)) -> std::io::Result<()> {
    loop {
        let held = input.fill_buf().await?;
        let (read, ended) = match held.iter().position(|byte| *byte == b'\n') {
            Some(end) => (end + 1, true),
            None => (held.len(), held.is_empty()),
        };
        input.consume(read);
        if ended {
            return Ok(());
        }
    }
}

/// The ID of the message `start` is the start of, so its caller is told:
/// null where it came after the cut.
pub(crate) fn id_of(start: &[u8]) -> Value {
    struct Id<'a>(&'a mut Value);
    impl<'de> serde::de::Visitor<'de> for Id<'_> {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a message")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<(), A::Error> {
            while let Some(key) = map.next_key::<String>()? {
                if key == "id" {
                    *self.0 = map.next_value()?;
                    break;
                }
                map.next_value::<serde::de::IgnoredAny>()?;
            }
            Ok(())
        }
    }
    let mut id = Value::Null;
    let mut message = serde_json::Deserializer::from_slice(start);
    // The message is cut, so reading it always fails somewhere: only the
    // ID read before that is wanted.
    drop(serde::Deserializer::deserialize_map(
        &mut message,
        Id(&mut id),
    ));
    match id.is_string() || id.is_i64() {
        true => id,
        false => Value::Null,
    }
}

async fn write(output: &mut (impl AsyncWrite + Unpin), reply: Value) -> anyhow::Result<()> {
    let mut bytes = serde_json::to_vec(&reply)?;
    bytes.push(b'\n');
    output.write_all(&bytes).await?;
    output.flush().await?;
    Ok(())
}

/// The calls accepted: each one's command at work, and what cancels it until
/// it is.
#[derive(Default)]
struct Calls {
    jobs: JoinSet<(String, Option<Value>)>,
    waiting: BTreeMap<String, Option<tokio::sync::oneshot::Sender<()>>>,
}

/// Answers `input` on `output`. EOF drains accepted calls. A cancelled one is
/// told to stop, and keeps its place, unanswered, until its command has. Once
/// the client is gone, as `gone` says or an answer that can't be written,
/// each is told so, and given `leave_ms`.
pub async fn serve(
    input: impl AsyncBufRead + Send + Unpin + 'static,
    mut output: impl AsyncWrite + Unpin,
    gone: impl Future<Output = ()>,
) -> anyhow::Result<()> {
    ensure!(SETTINGS.calls > 0, "MCP concurrency must be positive");
    let (sender, mut messages) = mpsc::channel(SETTINGS.calls);
    let reader = tokio::spawn(read(input, sender));
    let mut calls = Calls::default();
    let served = tokio::select! {
        served = calls.answer(&mut messages, &mut output) => served,
        () = gone => Ok(()),
    };
    calls.stop().await;
    reader.abort();
    served
}

impl Calls {
    /// Tells every command still at work to stop, and ends those that
    /// haven't once `leave_ms` is over.
    async fn stop(&mut self) {
        // Dropped, which is what tells each.
        self.waiting.clear();
        let ended = async { while self.jobs.join_next().await.is_some() {} };
        let limit = std::time::Duration::from_millis(SETTINGS.leave_ms);
        if tokio::time::timeout(limit, ended).await.is_err() {
            link_format::aside_failed(
                "stop a command as its client went",
                &"it was still running, so it was ended",
            );
            self.jobs.shutdown().await;
        }
    }

    async fn answer(
        &mut self,
        messages: &mut mpsc::Receiver<anyhow::Result<Read>>,
        output: &mut (impl AsyncWrite + Unpin),
    ) -> anyhow::Result<()> {
        let (jobs, calls) = (&mut self.jobs, &mut self.waiting);
        let mut ended = false;
        loop {
            tokio::select! {
                message = messages.recv(), if !ended => {
                    let Some(line) = message else { ended = true; continue; };
                    let line = match line? {
                        Read::Line(line) => line,
                        Read::Refused(refusal) => {
                            write(output, refusal).await?;
                            continue;
                        }
                    };
                    let message: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
                    if message["method"] == "notifications/cancelled" {
                        let key = message["params"]["requestId"].to_string();
                        if let Some(cancel) = calls.get_mut(&key) {
                            // Dropped, which is what tells it.
                            drop(cancel.take());
                        }
                        continue;
                    }
                    if message["method"] != "tools/call" {
                        if let Some(reply) = crate::answer(&line).await { write(output, reply).await?; }
                        continue;
                    }
                    let Some(id) = message.get("id") else { continue; };
                    let key = id.to_string();
                    if jobs.len() >= SETTINGS.calls || calls.contains_key(&key) {
                        write(output, json!({"jsonrpc":"2.0","id":id,"error":{"code":-32000,"message":"Request capacity exceeded or duplicate ID"}})).await?;
                        continue;
                    }
                    let task_key = key.clone();
                    let (cancel, cancelled) = tokio::sync::oneshot::channel::<()>();
                    jobs.spawn(async move {
                        let cancelled = async { drop(cancelled.await) };
                        (task_key, crate::answer_until(&line, cancelled).await)
                    });
                    calls.insert(key, Some(cancel));
                }
                completed = jobs.join_next(), if !jobs.is_empty() => {
                    if let Some(Ok((key, reply))) = completed {
                        let waits = calls.remove(&key).flatten().is_some();
                        if let Some(reply) = reply.filter(|_| waits) { write(output, reply).await?; }
                    }
                }
                else => break,
            }
            if ended && jobs.is_empty() {
                break;
            }
        }
        Ok(())
    }
}
