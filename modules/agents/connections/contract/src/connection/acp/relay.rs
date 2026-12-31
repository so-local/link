//! The harness's ACP carried for an app that starts an agent as a
//! program of its own and speaks ACP on its standard input and output,
//! as ACP's own transport has it: one JSON-RPC message to a line. Each
//! line the app writes goes to the harness as a frame, and each frame
//! the harness sends comes back to the app as a line, unchanged, so the
//! app speaks to the harness as the harness is. Two kinds of line are
//! never an app's, and the relay answers each with an error itself: a
//! call to the bridge's own methods (`_link/`, `_asp/`), and a message in
//! a conversation that isn't the owner's own (a contact's chat), whose
//! answer the harness would keep for that chat if the app went.

use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

use super::Said;
use super::turns::{Carried, PROMPT};
use link_interactions::turns::Running;

/// Carries ACP between the harness's `socket` and an app: each line of
/// `app` to the harness, each of the harness's messages a line of
/// `answers`, until the app's lines end or the harness closes. A line
/// longer than `line_max` bytes, or one that isn't UTF-8, ends it with
/// an error, since no JSON-RPC message is either. Each message of the app's
/// is a turn, which `begins` records, until its answer.
pub(crate) async fn carried<S, R, W, B>(
    socket: WebSocketStream<S>,
    app: R,
    answers: W,
    line_max: usize,
    bridge: crate::Bridge,
    begins: B,
) -> anyhow::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
    B: Fn(&str, &Said) -> anyhow::Result<Option<Running>>,
{
    let (mut to_harness, from_harness) = socket.split();
    let (refuse, refusals) = tokio::sync::mpsc::channel(crate::constants::STREAMED_WAITING);
    let turns = Carried::new(begins);
    let asking = &turns;
    let asked = async move {
        let mut app = BufReader::new(app);
        while let Some(line) = next_line(&mut app, line_max).await? {
            if line.trim().is_empty() {
                continue;
            }
            match refused(&line) {
                None => {
                    let line = super::embedded::prompt_saved(&bridge, line).await;
                    asking.asks(&line)?;
                    to_harness.send(Message::Text(line.into())).await?;
                }
                Some(Refused {
                    id: Some(id),
                    code,
                    why,
                }) => {
                    // The answering side is gone only once the relay ends.
                    if refuse.send(refusal(id, code, &why)).await.is_err() {
                        break;
                    }
                }
                // A notification has no answer: the app's log says so.
                Some(Refused { id: None, why, .. }) => {
                    link_format::daemon::warn!("an app's notification not carried: {why}");
                }
            }
        }
        to_harness.close().await?;
        anyhow::Ok(())
    };
    tokio::select! {
        asked = asked => asked,
        answered = answered(from_harness, refusals, answers, &turns) => answered,
    }
}

/// An app's line the relay answers itself rather than carry: its request
/// `id`, none for a notification, its JSON-RPC error `code` and why.
struct Refused {
    id: Option<serde_json::Value>,
    code: i64,
    why: String,
}

/// Whether `line` is one the relay refuses: a call to the bridge's own
/// methods, or a prompt in a conversation that isn't the owner's own.
/// A line that isn't JSON-RPC goes on, for the harness to refuse.
fn refused(line: &str) -> Option<Refused> {
    use crate::constants::{ACP_INVALID_PARAMS, ACP_METHOD_NOT_FOUND};
    let message: serde_json::Value = serde_json::from_str(line).ok()?;
    let method = message.get("method")?.as_str()?;
    let id = message.get("id").cloned();
    if BRIDGES_OWN.iter().any(|own| method.starts_with(own)) {
        return Some(Refused {
            id,
            code: ACP_METHOD_NOT_FOUND,
            why: format!("{} is the agent's bridge's own", link_format::clean(method)),
        });
    }
    if method != PROMPT {
        return None;
    }
    let session = message
        .get("params")
        .and_then(|params| params.get("sessionId"))
        .and_then(serde_json::Value::as_str)?;
    (!crate::is_owners_thread(session)).then(|| Refused {
        id,
        code: ACP_INVALID_PARAMS,
        why: format!(
            "{} isn't one of your own conversations: an app reads it, and its people are \
             answered where they wrote",
            link_format::clean(session)
        ),
    })
}

/// The prefixes of the methods only the agent's bridge calls: how it takes
/// the answers it owes its chats (`_link/recover`) and moves the agent's
/// state (`_asp/state/`).
const BRIDGES_OWN: [&str; 2] = ["_link/", "_asp/"];

/// JSON-RPC's error answer to request `id`.
fn refusal(id: serde_json::Value, code: i64, why: &str) -> String {
    serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": why },
    })
    .to_string()
}

/// Each of the harness's messages written to `answers` as a line, and
/// each of the relay's own `refusals`, until the harness closes.
async fn answered<S, W, B>(
    mut from_harness: futures_util::stream::SplitStream<WebSocketStream<S>>,
    mut refusals: tokio::sync::mpsc::Receiver<String>,
    mut answers: W,
    turns: &Carried<B>,
) -> anyhow::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin,
    W: AsyncWrite + Unpin,
    B: Fn(&str, &Said) -> anyhow::Result<Option<Running>>,
{
    loop {
        let text = tokio::select! {
            Some(refusal) = refusals.recv() => refusal,
            frame = from_harness.next() => match frame {
                None => break,
                Some(frame) => match frame
                    .map_err(|err| anyhow::anyhow!("the agent's connection ended: {err}"))?
                {
                    Message::Text(text) => {
                        turns.answered(&text);
                        text.to_string()
                    }
                    Message::Close(_) => break,
                    // A ping is answered by the socket itself, and ACP
                    // sends no binary frames.
                    Message::Binary(_) | Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {
                        continue;
                    }
                },
            },
        };
        answers.write_all(text.as_bytes()).await?;
        answers.write_all(b"\n").await?;
        answers.flush().await?;
    }
    Ok(())
}

/// `app`'s next line, without its line ending; none once it ends.
async fn next_line<R: AsyncRead + Unpin>(
    app: &mut BufReader<R>,
    line_max: usize,
) -> anyhow::Result<Option<String>> {
    let mut line = Vec::new();
    let limit = u64::try_from(line_max)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    let read = (&mut *app).take(limit).read_until(b'\n', &mut line).await?;
    if read == 0 {
        return Ok(None);
    }
    if line.last() == Some(&b'\n') {
        line.pop();
        if line.last() == Some(&b'\r') {
            line.pop();
        }
    } else {
        anyhow::ensure!(
            line.len() <= line_max,
            "a message from the app is longer than {line_max} bytes"
        );
    }
    let line = String::from_utf8(line)
        .map_err(|_| anyhow::anyhow!("a message from the app isn't UTF-8 text"))?;
    Ok(Some(line))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::constants::{ACP_INVALID_PARAMS, ACP_METHOD_NOT_FOUND};
    use std::time::Duration;
    use tokio_tungstenite::tungstenite::protocol::Role;

    /// The longest a test waits for what the relay carries.
    const WAIT: Duration = Duration::from_secs(10);

    /// The harness's side of a socket, and the side the relay holds.
    async fn sockets() -> (
        WebSocketStream<tokio::io::DuplexStream>,
        WebSocketStream<tokio::io::DuplexStream>,
    ) {
        let (relay, harness) = tokio::io::duplex(1 << 16);
        (
            WebSocketStream::from_raw_socket(harness, Role::Server, None).await,
            WebSocketStream::from_raw_socket(relay, Role::Client, None).await,
        )
    }

    /// The app's line reaches the harness as one frame, the harness's
    /// answer comes back as one line, and the app's end closes the socket
    /// and ends the relay.
    #[tokio::test]
    async fn an_apps_lines_and_the_harness_frames_cross_unchanged() {
        let (mut harness, relay) = sockets().await;
        let (mut app, app_side) = tokio::io::duplex(1 << 16);
        let (app_reads, answers) = tokio::io::duplex(1 << 16);
        let carrying = tokio::spawn(carried(
            relay,
            app_side,
            answers,
            1 << 10,
            Default::default(),
            |_, _| Ok(None),
        ));
        let asked =
            r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":1}}"#;
        let answer = r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}"#;
        tokio::time::timeout(WAIT, async {
            app.write_all(format!("{asked}\r\n\n").as_bytes())
                .await
                .unwrap();
            let frame = harness.next().await.unwrap().unwrap();
            assert_eq!(frame, Message::Text(asked.into()));
            harness.send(Message::Text(answer.into())).await.unwrap();
            let mut app_reads = BufReader::new(app_reads);
            let mut line = String::new();
            app_reads.read_line(&mut line).await.unwrap();
            assert_eq!(line, format!("{answer}\n"));
            drop(app);
            assert!(matches!(
                harness.next().await,
                Some(Ok(Message::Close(_))) | None
            ));
            carrying.await.unwrap().unwrap();
        })
        .await
        .expect("the relay carried both ways and ended");
    }

    /// The app's message is a turn by the time the harness has it, and until
    /// its answer goes back to the app.
    #[tokio::test]
    async fn an_apps_message_is_a_turn_while_the_harness_answers_it() {
        use link_interactions::turns::{Start, Turn, Turns};
        let dir = link_test_kit::TempDir::new("relayed-turns");
        let turns = Turns::at(&dir);
        let key = link_secretive::Secret::from("one".to_string());
        let start = Start {
            agent: "aaaaaaaaaaaa",
            key: &key,
        };
        let running = || turns.running(start, "acp:1f").unwrap().len();
        let begins = |thread: &str, _: &Said| {
            let turn = Turn {
                thread: thread.into(),
                standing: link_agent_identity::access::Standing::Owner,
                from: None,
                shared: false,
                hops: 0,
            };
            turns.begin(start, &turn).map(Some)
        };
        let (mut harness, relay) = sockets().await;
        let (mut app, app_side) = tokio::io::duplex(1 << 16);
        let (app_reads, answers) = tokio::io::duplex(1 << 16);
        let asked = r#"{"jsonrpc":"2.0","id":1,"method":"session/prompt","params":{"sessionId":"acp:1f","prompt":[]}}"#;
        let answer = r#"{"jsonrpc":"2.0","id":1,"result":{"stopReason":"end_turn"}}"#;
        let both = async {
            app.write_all(format!("{asked}\n").as_bytes())
                .await
                .unwrap();
            harness.next().await.unwrap().unwrap();
            assert_eq!(running(), 1, "the harness has it");
            harness.send(Message::Text(answer.into())).await.unwrap();
            let mut line = String::new();
            BufReader::new(app_reads)
                .read_line(&mut line)
                .await
                .unwrap();
            assert_eq!(running(), 0, "{line}");
            harness.close(None).await.unwrap();
        };
        let carrying = carried(
            relay,
            app_side,
            answers,
            1 << 10,
            Default::default(),
            begins,
        );
        let (carried, ()) = tokio::time::timeout(WAIT, async { tokio::join!(carrying, both) })
            .await
            .expect("the relay carried both ways");
        carried.unwrap();
    }

    /// The harness closing ends the relay, with the app's input still
    /// open.
    #[tokio::test]
    async fn the_harness_closing_ends_the_relay() {
        let (mut harness, relay) = sockets().await;
        let (_app, app_side) = tokio::io::duplex(1 << 10);
        let (_app_reads, answers) = tokio::io::duplex(1 << 10);
        let carrying = tokio::spawn(carried(
            relay,
            app_side,
            answers,
            1 << 10,
            Default::default(),
            |_, _| Ok(None),
        ));
        tokio::time::timeout(WAIT, async {
            harness.close(None).await.unwrap();
            carrying.await.unwrap().unwrap();
        })
        .await
        .expect("the relay ended when the harness closed");
    }

    /// `lines` from the app, in order: what reaches the harness, and what
    /// the app is answered by the relay itself, once the relay has
    /// carried `through`, a line that passes, last.
    async fn carried_of(lines: &[&str], through: &str) -> (Vec<String>, Vec<String>) {
        let (mut harness, relay) = sockets().await;
        let (mut app, app_side) = tokio::io::duplex(1 << 16);
        let (app_reads, answers) = tokio::io::duplex(1 << 16);
        let carrying = tokio::spawn(carried(
            relay,
            app_side,
            answers,
            1 << 12,
            Default::default(),
            |_, _| Ok(None),
        ));
        tokio::time::timeout(WAIT, async {
            for line in lines.iter().chain([&through]) {
                app.write_all(format!("{line}\n").as_bytes()).await.unwrap();
            }
            let mut reached = Vec::new();
            while let Some(Ok(Message::Text(text))) = harness.next().await {
                reached.push(text.to_string());
                if text.as_str() == through {
                    break;
                }
            }
            drop(app);
            harness.close(None).await.unwrap();
            carrying.await.unwrap().unwrap();
            let mut told = String::new();
            BufReader::new(app_reads)
                .read_to_string(&mut told)
                .await
                .unwrap();
            (reached, told.lines().map(str::to_string).collect())
        })
        .await
        .expect("the relay carried the app's lines")
    }

    const THROUGH: &str = r#"{"jsonrpc":"2.0","id":99,"method":"session/list","params":{}}"#;

    /// The bridge's own methods, how it takes the answers it owes its
    /// chats and moves the agent's state, are never an app's: each is
    /// answered with an error and never reaches the harness.
    #[tokio::test]
    async fn an_apps_call_to_the_bridges_own_methods_never_reaches_the_harness() {
        let calls = [
            r#"{"jsonrpc":"2.0","id":1,"method":"_link/recover","params":{}}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"_asp/state/import","params":{"state":{}}}"#,
            r#"{"jsonrpc":"2.0","method":"_link/recover","params":{}}"#,
        ];
        let (reached, told) = carried_of(&calls, THROUGH).await;
        assert_eq!(reached, [THROUGH]);
        assert_eq!(told.len(), 2, "{told:?}");
        for (id, line) in [1, 2].iter().zip(&told) {
            let line: serde_json::Value = serde_json::from_str(line).unwrap();
            assert_eq!(line["id"], *id, "{line}");
            assert_eq!(line["error"]["code"], ACP_METHOD_NOT_FOUND, "{line}");
        }
    }

    /// An app's message in a contact's chat or another agent's
    /// conversation is refused: its answer would be kept for that chat
    /// if the app went. The owner's own conversations, `link`'s and the
    /// app's, are carried, and any conversation may still be read.
    #[tokio::test]
    async fn an_apps_message_outside_its_owners_conversations_is_refused() {
        let prompt = |id: u32, session: &str| {
            format!(
                r#"{{"jsonrpc":"2.0","id":{id},"method":"session/prompt","params":{{"sessionId":"{session}","prompt":[{{"type":"text","text":"hi"}}]}}}}"#
            )
        };
        let load = r#"{"jsonrpc":"2.0","id":5,"method":"session/load","params":{"sessionId":"telegram:42","cwd":"/","mcpServers":[]}}"#;
        let lines = [
            prompt(1, "telegram:42"),
            prompt(2, "task-1f"),
            prompt(3, "chat:mainmainmain"),
            prompt(4, "acp:1f"),
            load.to_string(),
        ];
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let (reached, told) = carried_of(&lines, THROUGH).await;
        assert_eq!(reached, [lines[2], lines[3], lines[4], THROUGH]);
        assert_eq!(told.len(), 2, "{told:?}");
        for (id, line) in [1, 2].iter().zip(&told) {
            let line: serde_json::Value = serde_json::from_str(line).unwrap();
            assert_eq!(line["id"], *id, "{line}");
            assert_eq!(line["error"]["code"], ACP_INVALID_PARAMS, "{line}");
        }
    }

    /// A line past the limit ends the relay with an error, and never
    /// reaches the harness.
    #[tokio::test]
    async fn a_line_past_its_limit_is_refused() {
        let (mut harness, relay) = sockets().await;
        let (mut app, app_side) = tokio::io::duplex(1 << 10);
        let (_app_reads, answers) = tokio::io::duplex(1 << 10);
        let carrying = tokio::spawn(carried(
            relay,
            app_side,
            answers,
            8,
            Default::default(),
            |_, _| Ok(None),
        ));
        tokio::time::timeout(WAIT, async {
            app.write_all(b"0123456789\n").await.unwrap();
            let refused = carrying.await.unwrap().unwrap_err();
            assert!(
                refused.to_string().contains("longer than 8 bytes"),
                "{refused}"
            );
            assert!(!matches!(harness.next().await, Some(Ok(Message::Text(_)))));
        })
        .await
        .expect("the relay refused the line");
    }

    /// A file an app embeds that no model takes is saved in the agent's
    /// `work` folder, and the harness is told its path instead.
    #[tokio::test]
    async fn an_apps_file_is_saved_and_the_harness_told_where() {
        let files = link_test_kit::TempDir::new("app-file");
        let bridge = crate::Bridge {
            files: Some(files.to_path_buf()),
            parts: true,
            ..Default::default()
        };
        let (mut harness, relay) = sockets().await;
        let (mut app, app_side) = tokio::io::duplex(1 << 16);
        let (_app_reads, answers) = tokio::io::duplex(1 << 16);
        tokio::spawn(carried(
            relay,
            app_side,
            answers,
            1 << 12,
            bridge,
            |_, _| Ok(None),
        ));
        let prompt = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "session/prompt",
        "params": {"sessionId": "acp:1f", "prompt": [
            {"type": "text", "text": "open it"},
            {"type": "resource", "resource": {"uri": "file:///a/tides.zip",
                "mimeType": "application/zip", "blob": "UEsDBAA="}},
            {"type": "resource", "resource": {"uri": "file:///a/b.json",
                "mimeType": "application/json", "blob": "e30="}},
        ]}});
        app.write_all(format!("{prompt}\n").as_bytes())
            .await
            .unwrap();
        let frame = tokio::time::timeout(WAIT, harness.next()).await;
        let frame = frame.expect("carried").unwrap().unwrap();
        let reached: serde_json::Value = serde_json::from_str(frame.to_text().unwrap()).unwrap();
        let blocks = reached["params"]["prompt"].as_array().unwrap();
        assert_eq!(blocks.len(), 3, "{reached}");
        // Text a model takes, whatever its app calls it.
        assert_eq!(blocks[1]["resource"]["mimeType"], "text/plain");
        let told = blocks[2]["text"].as_str().unwrap();
        let saved: Vec<_> = std::fs::read_dir(files.join("work/received"))
            .unwrap()
            .map(|file| file.unwrap().path())
            .filter(|path| path.to_str().unwrap().ends_with("-tides.zip"))
            .collect();
        assert_eq!(std::fs::read(&saved[0]).unwrap(), b"PK\x03\x04\0");
        assert!(told.contains(saved[0].to_str().unwrap()), "{told}");
    }

    /// A prompt that isn't shaped as one goes on to the harness, which
    /// refuses it, rather than ending the relay.
    #[tokio::test]
    async fn a_malformed_prompt_reaches_the_harness() {
        let files = link_test_kit::TempDir::new("app-malformed");
        let bridge = crate::Bridge {
            files: Some(files.to_path_buf()),
            ..Default::default()
        };
        for params in ["[1]", "\"text\"", "{\"prompt\": 1}"] {
            let line = format!("{{\"method\":\"session/prompt\",\"params\":{params}}}");
            let carried = crate::connection::acp::embedded::prompt_saved(&bridge, line.clone());
            assert_eq!(carried.await, line);
        }
    }
}
