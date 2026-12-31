//! The hub against a fake harness: an ACP agent on in-process pipes that
//! echoes each prompt, and keeps what it was asked.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::schema::v1::{
    AgentCapabilities, CloseSessionRequest, CloseSessionResponse, ContentBlock, ContentChunk,
    DeleteSessionRequest, DeleteSessionResponse, InitializeRequest, InitializeResponse,
    ListSessionsRequest, ListSessionsResponse, LoadSessionRequest, LoadSessionResponse,
    McpCapabilities, McpServer, NewSessionRequest, NewSessionResponse, PromptRequest,
    PromptResponse, RequestPermissionOutcome, RequestPermissionRequest, ResumeSessionRequest,
    ResumeSessionResponse, SessionCapabilities, SessionCloseCapabilities,
    SessionDeleteCapabilities, SessionId, SessionInfo, SessionListCapabilities,
    SessionNotification, SessionResumeCapabilities, SessionUpdate, StopReason, TextContent,
};
use agent_client_protocol::{self as sdk, ConnectionTo, Lines};
use futures_util::{SinkExt, StreamExt};
use link_connection_contract::acp::{Meta, NotStarted, Said, Taken};
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

use super::*;
use link_harness_contract::asp;

mod backfilling;
mod calls;
mod chats;
mod continuity;
mod cut_off;
mod deliveries;
mod given;
mod going_on;
mod lifecycle;
mod long;
mod messages;
#[cfg(target_os = "linux")]
mod native_lifetime;
mod recovery;
mod refused;
mod rest;
mod state;
mod stops;

const KEY: &str = "the-endpoint-key";
const AGENT: &str = "hub-agent";

/// What the fake harness was asked, in order: `new`, `resume <id>`, and
/// each prompt as `<session>: <text>`; a session given MCP servers says
/// them after, `new with kit at <url>`.
type Asked = Arc<Mutex<Vec<String>>>;

/// A fake harness on in-process pipes: sessions `s1`, `s2`... numbered
/// from `first`, each prompt answered `echo: <text>`, taking MCP servers
/// over HTTP when `http`.
fn fake(asked: Asked, first: usize, http: bool) -> Pipes {
    fake_delayed(asked, first, http, None)
}

fn fake_delayed(
    asked: Asked,
    first: usize,
    http: bool,
    commands: Option<Arc<tokio::sync::Notify>>,
) -> Pipes {
    fake_options(
        asked,
        first,
        http,
        commands,
        false,
        false,
        &["clear", "compact"],
    )
}

fn fake_options(
    asked: Asked,
    first: usize,
    http: bool,
    commands: Option<Arc<tokio::sync::Notify>>,
    refuse_load: bool,
    deletes: bool,
    offers: &'static [&'static str],
) -> Pipes {
    let refuses = (refuse_load, deletes);
    fake_closing(asked, first, http, commands, refuses, false, offers)
}

thread_local! {
    /// Whether this test's harness fails the next close it's asked for.
    static CLOSE_FAILS: AtomicBool = const { AtomicBool::new(false) };
}

/// [`fake_options`], whose harness `closes` its sessions: one closed is
/// taken up with the tools it's then given.
fn fake_closing(
    asked: Asked,
    first: usize,
    http: bool,
    commands: Option<Arc<tokio::sync::Notify>>,
    (refuse_load, deletes): (bool, bool),
    closes: bool,
    offers: &'static [&'static str],
) -> Pipes {
    let (hub_end, fake_end) = tokio::io::duplex(1 << 16);
    let (read, write) = tokio::io::split(fake_end);
    let made = Arc::new(AtomicUsize::new(first));
    let (listed, had) = (made.clone(), made.clone());
    let transport = harness::lines::<sdk::Agent>(Box::new(read), Box::new(write), None);
    let keep = move |what: String| asked.lock().unwrap().push(what);
    let permissions = keep.clone();
    let (k1, k2, k3, k4) = (keep.clone(), keep.clone(), keep.clone(), keep.clone());
    let (cancelled, deleted, closed) = (keep.clone(), keep.clone(), keep);
    // A prompt saying "hold" is answered once it's cancelled.
    let held = Arc::new(tokio::sync::Notify::new());
    let release = held.clone();
    // One saying "stuck" is never answered, cancelled or not.
    let stuck = Arc::new(Mutex::new(Vec::new()));
    let mut sessions = SessionCapabilities::new()
        .resume(SessionResumeCapabilities::new())
        .list(SessionListCapabilities::new());
    if deletes {
        sessions = sessions.delete(SessionDeleteCapabilities::new());
    }
    if closes {
        sessions = sessions.close(SessionCloseCapabilities::new());
    }
    tokio::spawn(async move {
        let _ = sdk::Agent
            .builder()
            .on_receive_request(
                async move |_asked: InitializeRequest, responder, _cx| {
                    responder.respond(
                        InitializeResponse::new(ProtocolVersion::V1).agent_capabilities(
                            AgentCapabilities::new()
                                .load_session(true)
                                .mcp_capabilities(McpCapabilities::new().http(http))
                                .session_capabilities(sessions.clone()),
                        ),
                    )
                },
                sdk::on_receive_request!(),
            )
            .on_receive_request(
                async move |asked: NewSessionRequest, responder, cx: ConnectionTo<sdk::Client>| {
                    let carried = carried(asked.meta.as_ref());
                    k1(format!("new{}{carried}", given(&asked.mcp_servers)));
                    let n = made.fetch_add(1, Ordering::SeqCst);
                    // Its commands, as Claude Code's adapter names two.
                    let named = |name| serde_json::json!({"name": name, "description": name});
                    let offered = serde_json::from_value(serde_json::json!({
                        "availableCommands": offers.iter().map(named).collect::<Vec<_>>()
                    }))
                    .expect("an available_commands_update");
                    responder.respond(NewSessionResponse::new(SessionId::new(format!("s{n}"))))?;
                    let commands = commands.clone();
                    tokio::spawn(async move {
                        if let Some(commands) = commands {
                            commands.notified().await;
                        }
                        cx.send_notification(SessionNotification::new(
                            SessionId::new(format!("s{n}")),
                            SessionUpdate::AvailableCommandsUpdate(offered),
                        ))
                    });
                    Ok(())
                },
                sdk::on_receive_request!(),
            )
            .on_receive_request(
                async move |asked: ResumeSessionRequest, responder, _cx| {
                    let servers = given(&asked.mcp_servers);
                    let carried = carried(asked.meta.as_ref());
                    k2(format!("resume {}{servers}{carried}", asked.session_id.0));
                    responder.respond(ResumeSessionResponse::new())
                },
                sdk::on_receive_request!(),
            )
            .on_receive_request(
                async move |asked: CloseSessionRequest, responder, _cx| {
                    closed(format!("close {}", asked.session_id.0));
                    if CLOSE_FAILS.with(|fails| fails.swap(false, Ordering::SeqCst)) {
                        return responder.respond_with_result(Err(sdk::Error::internal_error()));
                    }
                    responder.respond(CloseSessionResponse::new())
                },
                sdk::on_receive_request!(),
            )
            .on_receive_request(
                async move |asked: DeleteSessionRequest, responder, _cx| {
                    let session = asked.session_id.0.to_string();
                    deleted(format!("delete {session}"));
                    let had = first..had.load(Ordering::SeqCst);
                    if !had.into_iter().any(|n| session == format!("s{n}")) {
                        let unknown = sdk::Error::internal_error().data("no such session");
                        return responder.respond_with_result(Err(unknown));
                    }
                    responder.respond(DeleteSessionResponse::new())
                },
                sdk::on_receive_request!(),
            )
            .on_receive_request(
                async move |_asked: ListSessionsRequest, responder, _cx| {
                    let sessions = (first..listed.load(Ordering::SeqCst))
                        .map(|n| SessionInfo::new(SessionId::new(format!("s{n}")), "/agent"))
                        .collect();
                    responder.respond(ListSessionsResponse::new(sessions))
                },
                sdk::on_receive_request!(),
            )
            .on_receive_request(
                async move |asked: LoadSessionRequest, responder, cx: ConnectionTo<sdk::Client>| {
                    if refuse_load {
                        return responder.respond_with_result(Err(
                            sdk::Error::invalid_params().data("load refused")
                        ));
                    }
                    let servers = given(&asked.mcp_servers);
                    let carried = carried(asked.meta.as_ref());
                    if !servers.is_empty() || !carried.is_empty() {
                        k4(format!("load {}{servers}{carried}", asked.session_id.0));
                    }
                    let chunk = ContentChunk::new(ContentBlock::Text(TextContent::new(format!(
                        "replayed {}",
                        asked.session_id.0
                    ))));
                    cx.send_notification(SessionNotification::new(
                        asked.session_id,
                        SessionUpdate::AgentMessageChunk(chunk),
                    ))?;
                    responder.respond(LoadSessionResponse::new())
                },
                sdk::on_receive_request!(),
            )
            .on_receive_request(
                async move |asked: PromptRequest, responder, cx: ConnectionTo<sdk::Client>| {
                    let text = text_of(&asked.prompt);
                    k3(format!("{}: {text}", asked.session_id.0));
                    // One that says so makes a call first.
                    if text.contains("call the tool") {
                        let tool = serde_json::json!({
                            "sessionUpdate": "tool_call", "toolCallId": "t0", "title": "Look"
                        });
                        cx.send_notification(SessionNotification::new(
                            asked.session_id.clone(),
                            serde_json::from_value::<SessionUpdate>(tool).expect("a tool call"),
                        ))?;
                    }
                    if text == "fail" || text.ends_with(".)\n\nfail") {
                        return responder.respond_with_result(Err(sdk::Error::internal_error()
                            .data("turn failed: 402: visit https://pay.example")));
                    }
                    // It says it makes calls a moment later, then waits.
                    if let Some(call) = text.strip_prefix("calls ") {
                        let calls = serde_json::from_str::<Vec<SessionUpdate>>(call).expect("calls");
                        tokio::spawn(says_soon(cx.clone(), asked.session_id.clone(), calls));
                    }
                    if text == "hold" || text.ends_with("\n> hold") || text.starts_with("calls ") {
                        let held = held.clone();
                        tokio::spawn(async move {
                            held.notified().await;
                            responder.respond(PromptResponse::new(StopReason::Cancelled))
                        });
                        return Ok(());
                    }
                    if text == "stuck" {
                        stuck.lock().unwrap().push(responder);
                        return Ok(());
                    }
                    // It streams as many pieces as it's asked for.
                    if let Some(count) = text.strip_prefix("stream ") {
                        for n in 0..count.parse::<usize>().unwrap() {
                            let piece = ContentBlock::Text(TextContent::new(format!("{n} ")));
                            cx.send_notification(SessionNotification::new(
                                asked.session_id.clone(),
                                SessionUpdate::AgentMessageChunk(ContentChunk::new(piece)),
                            ))?;
                        }
                        return responder.respond(PromptResponse::new(StopReason::EndTurn));
                    }
                    // The hub's logs can't be written from here on.
                    if let Some((_, logs)) = text.split_once("block ") {
                        continuity::block(std::path::Path::new(logs.trim_end()));
                    }
                    if text.contains("permit ") {
                        let tool = serde_json::json!({
                            "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Look"
                        });
                        if !text.contains("unannounced") {
                            cx.send_notification(SessionNotification::new(
                                asked.session_id.clone(),
                                serde_json::from_value::<SessionUpdate>(tool).expect("a tool call"),
                            ))?;
                        }
                        let permission = serde_json::from_value::<RequestPermissionRequest>(
                            serde_json::json!({
                                "sessionId": asked.session_id, "toolCall": {"toolCallId": "t1"},
                                "options": [{"optionId": "yes", "name": "Yes", "kind": "allow_once"}]
                            }),
                        )
                        .expect("a permission request");
                        let answers = permissions.clone();
                        tokio::spawn(async move {
                            let answer = cx.send_request(permission).block_task().await;
                            let given = answer.is_ok_and(|answer| {
                                matches!(answer.outcome, RequestPermissionOutcome::Selected(_))
                            });
                            answers(format!("permission given: {given}"));
                            responder.respond(PromptResponse::new(StopReason::EndTurn))
                        });
                        return Ok(());
                    }
                    // It says each text, and makes each call, in turn.
                    if let Some(says) = text.strip_prefix("saying ") {
                        for said in serde_json::from_str::<Vec<serde_json::Value>>(says).unwrap() {
                            let update = match said.as_str() {
                                Some(text) => SessionUpdate::AgentMessageChunk(ContentChunk::new(
                                    ContentBlock::Text(TextContent::new(text)),
                                )),
                                None => serde_json::from_value(said).expect("a call"),
                            };
                            let session = asked.session_id.clone();
                            cx.send_notification(SessionNotification::new(session, update))?;
                        }
                        return responder.respond(PromptResponse::new(StopReason::EndTurn));
                    }
                    // It says something, makes the call, and says more.
                    if let Some(call) = text.strip_prefix("calling ") {
                        let said = |text: &str| {
                            let text = ContentBlock::Text(TextContent::new(text));
                            SessionUpdate::AgentMessageChunk(ContentChunk::new(text))
                        };
                        let call = serde_json::from_str(call).expect("a call");
                        for update in [said("Before. "), call, said("Told after a call")] {
                            let session = asked.session_id.clone();
                            cx.send_notification(SessionNotification::new(session, update))?;
                        }
                        return responder.respond(PromptResponse::new(StopReason::EndTurn));
                    }
                    let chunk = ContentChunk::new(ContentBlock::Text(TextContent::new(format!(
                        "echo: {text}"
                    ))));
                    cx.send_notification(SessionNotification::new(
                        asked.session_id,
                        SessionUpdate::AgentMessageChunk(chunk),
                    ))?;
                    responder.respond(PromptResponse::new(StopReason::EndTurn))
                },
                sdk::on_receive_request!(),
            )
            .on_receive_notification(
                async move |asked: agent_client_protocol::schema::v1::CancelNotification, _cx| {
                    cancelled(format!("cancel {}", asked.session_id.0));
                    release.notify_one();
                    Ok(())
                },
                sdk::on_receive_notification!(),
            )
            .connect_to(transport)
            .await;
    });
    let (read, write) = tokio::io::split(hub_end);
    Pipes {
        read: Box::new(read),
        write: Box::new(write),
        child: None,
    }
}

/// ` with <name> at <url>, ...` for each server given, else nothing.
fn given(servers: &[McpServer]) -> String {
    let each: Vec<String> = servers
        .iter()
        .map(|server| match server {
            McpServer::Http(http) => format!("{} at {}", http.name, http.url),
            other => format!("{other:?}"),
        })
        .collect();
    match each.is_empty() {
        true => String::new(),
        false => format!(" with {}", each.join(", ")),
    }
}

/// ` carrying <key>: <value>, ...` for what a request's `_meta` holds
/// beside Link's own, else nothing.
fn carried(meta: Option<&Meta>) -> String {
    let link = Said {
        thread: Some("t".into()),
        ..Said::default()
    }
    .into_meta(Meta::new());
    let each: Vec<String> = meta
        .into_iter()
        .flatten()
        .filter(|(key, _)| !link.contains_key(*key))
        .map(|(key, value)| format!("{key}: {value}"))
        .collect();
    match each.is_empty() {
        true => String::new(),
        false => format!(" carrying {}", each.join(", ")),
    }
}

fn text_of(blocks: &[ContentBlock]) -> String {
    blocks
        .iter()
        .filter_map(|b| match b {
            ContentBlock::Text(t) => Some(t.text.clone()),
            _ => None,
        })
        .collect()
}

/// Says `calls` on `session` a moment from now.
#[expect(
    clippy::disallowed_methods,
    reason = "a harness says it makes a call a moment after it made it, which the hub waits for"
)]
async fn says_soon(
    cx: ConnectionTo<sdk::Client>,
    session: SessionId,
    calls: Vec<SessionUpdate>,
) -> sdk::Result<()> {
    tokio::time::sleep(Duration::from_millis(200)).await;
    for call in calls {
        cx.send_notification(SessionNotification::new(session.clone(), call))?;
    }
    Ok(())
}

/// A hub on a fake harness, its sessions kept in `dir`, counting starts.
fn hub(dir: &std::path::Path, asked: &Asked, first: usize) -> (Arc<Hub>, Arc<AtomicUsize>) {
    hub_with(dir, asked, first, Tools::default(), true)
}

/// [`hub`], giving `tools` to a harness taking them over HTTP when `http`.
fn hub_with(
    dir: &std::path::Path,
    asked: &Asked,
    first: usize,
    tools: Tools,
    http: bool,
) -> (Arc<Hub>, Arc<AtomicUsize>) {
    let asked = asked.clone();
    hub_on(dir, tools, move || fake(asked.clone(), first, http))
}

/// A hub giving `tools` to the fake harness each `start` starts.
fn hub_on(
    dir: &std::path::Path,
    tools: Tools,
    start: impl Fn() -> Pipes + Send + Sync + 'static,
) -> (Arc<Hub>, Arc<AtomicUsize>) {
    let starts = Arc::new(AtomicUsize::new(0));
    let counted = starts.clone();
    let hub = Hub::new(Config {
        start: Box::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(start())
        }),
        cwd: "/agent".into(),
        key: Some(link_secretive::Secret::from(KEY.to_string())),
        agent: Some(AGENT.into()),
        sessions: dir.join("sessions.json"),
        state: None,
        tools,
    });
    (hub.with_calls(Duration::from_secs(10)), starts)
}

async fn served(hub: Arc<Hub>) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    hub.calls.at(at.port());
    tokio::spawn(async move { axum::serve(listener, hub.router()).await });
    format!("127.0.0.1:{}", at.port())
}

/// What a bridge was told of one prompt: `taken` when it was, each piece
/// of its answer, and how it ended.
#[derive(Debug, Default)]
struct Heard {
    taken: bool,
    pieces: Vec<String>,
    sessions: Vec<String>,
    /// Why the prompt's answer says it started no turn.
    not_started: Option<NotStarted>,
}

/// Says `text` on `thread` as a bridge does, as `said`: its own
/// connection, `initialize`, `session/resume`, then the prompt.
async fn say(at: &str, thread: &str, text: &str, said: Said) -> (Heard, sdk::Result<()>) {
    say_after(at, thread, text, said, || ()).await
}

/// [`say`], with `before` run once the session is open, before the prompt.
async fn say_after(
    at: &str,
    thread: &str,
    text: &str,
    said: Said,
    before: impl FnOnce(),
) -> (Heard, sdk::Result<()>) {
    let mut request = format!("ws://{at}/acp").into_client_request().unwrap();
    let headers = request.headers_mut();
    headers.insert("authorization", format!("Bearer {KEY}").parse().unwrap());
    headers.insert(
        link_connection_contract::AGENT_HEADER,
        AGENT.parse().unwrap(),
    );
    let (socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    let (sink, stream) = socket.split();
    let outgoing = sink
        .sink_map_err(std::io::Error::other)
        .with(|line: String| async move { Ok::<_, std::io::Error>(Message::Text(line.into())) });
    let incoming = stream.filter_map(|frame| async move {
        match frame {
            Ok(Message::Text(text)) => Some(Ok(text.to_string())),
            Ok(_) => None,
            Err(err) => Some(Err(std::io::Error::other(err))),
        }
    });
    let heard = Arc::new(Mutex::new(Heard::default()));
    let (h1, h2, h3) = (heard.clone(), heard.clone(), heard.clone());
    let session = SessionId::new(thread);
    let prompt = PromptRequest::new(
        session.clone(),
        vec![ContentBlock::Text(TextContent::new(text))],
    )
    .meta(said.into_meta(Meta::new()));
    let ended = sdk::Client
        .builder()
        .on_receive_notification(
            async move |said: SessionNotification, _cx| {
                let mut heard = h1.lock().unwrap();
                heard.sessions.push(said.session_id.0.to_string());
                if let SessionUpdate::AgentMessageChunk(chunk) = said.update {
                    heard.pieces.push(text_of(&[chunk.content]));
                }
                Ok(())
            },
            sdk::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |taken: Taken, _cx| {
                let mut heard = h2.lock().unwrap();
                heard.taken = true;
                heard.sessions.push(taken.session_id.0.to_string());
                Ok(())
            },
            sdk::on_receive_notification!(),
        )
        .connect_with(
            Lines::new(outgoing, incoming),
            async |cx: ConnectionTo<sdk::Agent>| {
                cx.send_request(InitializeRequest::new(ProtocolVersion::V1))
                    .block_task()
                    .await?;
                cx.send_request(ResumeSessionRequest::new(session, "/"))
                    .block_task()
                    .await?;
                before();
                let answer = cx.send_request(prompt).block_task().await?;
                let said = Said::of(answer.meta.as_ref()).expect("Link's words");
                h3.lock().unwrap().not_started = said.not_started;
                Ok(())
            },
        )
        .await;
    let heard = std::mem::take(&mut *heard.lock().unwrap());
    (heard, ended)
}

fn temp(name: &str) -> link_test_kit::TempDir {
    link_test_kit::TempDir::new(name)
}

#[tokio::test]
async fn each_thread_is_a_session_kept_across_restarts() {
    let dir = temp("hub-sessions");
    let asked = Asked::default();
    let (one, starts) = hub(&dir, &asked, 1);
    let at = served(one).await;
    let (heard, ended) = say(&at, "telegram:42", "Hello", Said::default()).await;
    ended.unwrap();
    assert!(heard.taken, "{heard:?}");
    assert_eq!(heard.pieces, ["echo: Hello"]);
    assert!(
        heard.sessions.iter().all(|s| s == "telegram:42"),
        "{heard:?}"
    );
    say(&at, "telegram:42", "Again", Said::default())
        .await
        .1
        .unwrap();
    say(&at, "slack:C1", "Other", Said::default())
        .await
        .1
        .unwrap();
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    assert_eq!(
        *asked.lock().unwrap(),
        ["new", "s1: Hello", "s1: Again", "new", "s2: Other"]
    );

    // A new hub, as after a restart: the thread's session taken up.
    asked.lock().unwrap().clear();
    let (two, _) = hub(&dir, &asked, 10);
    let at = served(two).await;
    say(&at, "telegram:42", "Back", Said::default())
        .await
        .1
        .unwrap();
    assert_eq!(*asked.lock().unwrap(), ["resume s1", "s1: Back"]);
}

/// Link's tools, as an agent's settings give them: one tool and memory.
fn link_tools() -> Tools {
    let mut settings = contract::Settings::default();
    settings
        .tools
        .insert("kit".into(), "http://127.0.0.1:9/mcp/kit".into());
    settings.memory = Some("http://127.0.0.1:9/mcp/memory".into());
    Tools::of(&settings)
}

#[tokio::test]
async fn a_sender_who_isn_t_the_owner_is_written_into_the_text() {
    let dir = temp("hub-from");
    let asked = Asked::default();
    let at = served(hub(&dir, &asked, 1).0).await;
    let said = Said {
        from: Some("member:slack:T0ACME/U0ALICE".into()),
        from_name: Some("Zoë Ng".into()),
        hops: 2,
        ..Said::default()
    };
    say(&at, "slack:C1", "Book the room.\nToday.", said)
        .await
        .1
        .unwrap();
    assert_eq!(
        asked.lock().unwrap().last().unwrap(),
        "s1: (from \"Zoë Ng\" (member:slack:T0ACME/U0ALICE), 2 messages on, not your owner:)\n\
         > Book the room.\n> Today."
    );
}

#[tokio::test]
async fn a_command_goes_to_the_harness_by_the_name_it_offers() {
    let dir = temp("hub-crossing");
    let asked = Asked::default();
    let at = served(hub(&dir, &asked, 1).0).await;
    for typed in ["/chat:reset", "/new"] {
        say(&at, "slack:C1", typed, Said::default())
            .await
            .1
            .unwrap();
        assert_eq!(asked.lock().unwrap().last().unwrap(), "s1: /clear");
    }
    say(&at, "slack:C1", "/deploy", Said::default())
        .await
        .1
        .unwrap();
    assert_eq!(asked.lock().unwrap().last().unwrap(), "s1: /deploy");
}

#[tokio::test]
async fn a_sender_that_isn_t_one_is_refused_before_the_harness_sees_it() {
    let dir = temp("hub-not-from");
    let asked = Asked::default();
    let at = served(hub(&dir, &asked, 1).0).await;
    let said = Said {
        from: Some("owner:me".into()),
        ..Said::default()
    };
    let (heard, ended) = say(&at, "slack:C1", "Hi", said).await;
    assert!(ended.is_err() && !heard.taken, "{heard:?}");
    assert!(!asked.lock().unwrap().iter().any(|a| a.contains("Hi")));
}

#[tokio::test]
async fn a_connection_needs_the_key_and_the_agent() {
    let dir = temp("hub-key");
    let at = served(hub(&dir, &Asked::default(), 1).0).await;
    let open = async |key: Option<&str>, agent: &str| {
        let mut request = format!("ws://{at}/acp").into_client_request().unwrap();
        let headers = request.headers_mut();
        if let Some(key) = key {
            headers.insert("authorization", format!("Bearer {key}").parse().unwrap());
        }
        headers.insert(
            link_connection_contract::AGENT_HEADER,
            agent.parse().unwrap(),
        );
        match tokio_tungstenite::connect_async(request).await {
            Ok(_) => 101,
            Err(tokio_tungstenite::tungstenite::Error::Http(answer)) => answer.status().as_u16(),
            Err(err) => panic!("{err}"),
        }
    };
    assert_eq!(open(None, AGENT).await, 401);
    assert_eq!(open(Some("another"), AGENT).await, 401);
    assert_eq!(open(Some(KEY), "another-agent").await, 404);
    assert_eq!(open(Some(KEY), AGENT).await, 101);
}

/// An endpoint without its key serves nothing: 503, whatever is sent.
#[tokio::test]
async fn an_endpoint_without_its_key_serves_nothing() {
    let dir = temp("hub-no-key");
    let hub = Hub::new(Config {
        start: Box::new(|| Err(std::io::Error::other("never started"))),
        cwd: "/agent".into(),
        key: None,
        agent: Some(AGENT.into()),
        sessions: dir.join("sessions.json"),
        state: None,
        tools: Tools::default(),
    });
    let at = served(hub).await;
    for key in [None, Some(KEY)] {
        let mut request = format!("ws://{at}/acp").into_client_request().unwrap();
        if let Some(key) = key {
            let value = format!("Bearer {key}").parse().unwrap();
            request.headers_mut().insert("authorization", value);
        }
        match tokio_tungstenite::connect_async(request).await {
            Err(tokio_tungstenite::tungstenite::Error::Http(answer)) => {
                assert_eq!(answer.status().as_u16(), 503);
            }
            other => panic!("served without a key: {:?}", other.map(|_| ())),
        }
    }
}

#[tokio::test]
#[expect(
    clippy::disallowed_methods,
    reason = "the harness's end is seen on a task of the hub's: a retry waits for it"
)]
async fn a_stopped_harness_is_started_again() {
    let dir = temp("hub-restart");
    let asked = Asked::default();
    let starts = Arc::new(AtomicUsize::new(0));
    let counted = starts.clone();
    // Each start's harness ends after its first prompt.
    let hub = Hub::new(Config {
        start: Box::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            let pipes = fake(asked.clone(), 1, true);
            Ok(Pipes {
                read: Box::new(EndsAfter(pipes.read, 4)),
                ..pipes
            })
        }),
        cwd: "/agent".into(),
        key: Some(link_secretive::Secret::from(KEY.to_string())),
        agent: None,
        sessions: dir.join("sessions.json"),
        state: None,
        tools: Tools::default(),
    });
    let at = served(hub).await;
    say(&at, "a", "One", Said::default()).await.1.unwrap();
    // The harness's stdout ends once the turn is over.
    let mut waited = 0;
    loop {
        if say(&at, "a", "Two", Said::default()).await.1.is_ok() {
            break;
        }
        waited += 1;
        assert!(waited < 50, "never started again");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(starts.load(Ordering::SeqCst) >= 2);
}

#[tokio::test]
async fn a_harness_that_fails_to_start_is_not_started_at_every_check() {
    let starts = Arc::new(AtomicUsize::new(0));
    let counted = starts.clone();
    let harness = crate::harness::Harness::new(
        Box::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Err(std::io::Error::other("no harness here"))
        }),
        &Tools::default().actions,
    );
    for _ in 0..5 {
        let Err(err) = harness.up_within(Duration::from_secs(1)).await else {
            panic!("a harness that can't start answered");
        };
        assert!(err.to_string().contains("no harness here"), "{err:#}");
    }
    assert_eq!(starts.load(Ordering::SeqCst), 1);
}

#[tokio::test]
#[expect(
    clippy::disallowed_methods,
    reason = "each harness's end is seen on a task of the hub's: the next call waits for it"
)]
async fn a_harness_that_keeps_ending_is_given_up_on_and_says_why() {
    let starts = Arc::new(AtomicUsize::new(0));
    let counted = starts.clone();
    // Each start agrees on ACP, then its stdout ends: a harness that
    // refuses to run past its start.
    let harness = crate::harness::Harness::new(
        Box::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            let pipes = fake(Asked::default(), 1, true);
            Ok(Pipes {
                read: Box::new(EndsAfter(pipes.read, 1)),
                ..pipes
            })
        }),
        &Tools::default().actions,
    );
    let most = crate::harness::RESTARTS.most_in_a_row as usize;
    let mut refused = None;
    for _ in 0..500 {
        match harness.up_within(Duration::from_secs(5)).await {
            Err(err) if err.to_string().contains("stopped starting it") => {
                refused = Some(err.to_string());
                break;
            }
            _ => tokio::time::sleep(Duration::from_millis(20)).await,
        }
    }
    let refused = refused.expect("the hub kept starting a harness that keeps ending");
    assert!(refused.contains("ended"), "{refused}");
    assert_eq!(starts.load(Ordering::SeqCst), most);
    // Given up, it stays given up: no more starts.
    assert!(harness.up_within(Duration::from_secs(1)).await.is_err());
    assert_eq!(starts.load(Ordering::SeqCst), most);
}

/// A harness's stdout that ends after `.1` lines.
struct EndsAfter(Box<dyn tokio::io::AsyncRead + Unpin + Send>, usize);

impl tokio::io::AsyncRead for EndsAfter {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        if self.1 == 0 {
            return std::task::Poll::Ready(Ok(()));
        }
        let before = buf.filled().len();
        let polled = std::pin::Pin::new(&mut self.0).poll_read(cx, buf);
        let lines = buf.filled()[before..]
            .iter()
            .filter(|b| **b == b'\n')
            .count();
        self.1 = self.1.saturating_sub(lines);
        polled
    }
}

#[test]
fn threads_kept_at_once_are_all_kept() {
    let dir = temp("hub-at-once");
    let sessions = Arc::new(sessions::Sessions::at(dir.join("sessions.json")));
    let threads: Vec<String> = (0..16).map(|n| format!("signal:g-{n:02}")).collect();
    let kept: Vec<_> = threads
        .iter()
        .map(|thread| {
            let (sessions, thread) = (sessions.clone(), thread.clone());
            std::thread::spawn(move || sessions.begin(&thread, &format!("s-{thread}"), None))
        })
        .collect();
    for keeping in kept {
        keeping.join().unwrap().unwrap();
    }
    let file = hub_sessions(&dir);
    assert_eq!(file.keys().cloned().collect::<Vec<_>>(), threads);
}

/// Runs `asking` on a bridge's connection to the hub at `at`.
async fn asking<T: Send + 'static>(
    at: &str,
    asking: impl AsyncFnOnce(ConnectionTo<sdk::Agent>) -> sdk::Result<T> + Send,
) -> sdk::Result<T> {
    let mut request = format!("ws://{at}/acp").into_client_request().unwrap();
    let headers = request.headers_mut();
    headers.insert("authorization", format!("Bearer {KEY}").parse().unwrap());
    let (socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();
    let (sink, stream) = socket.split();
    let outgoing = sink
        .sink_map_err(std::io::Error::other)
        .with(|line: String| async move { Ok::<_, std::io::Error>(Message::Text(line.into())) });
    let incoming = stream.filter_map(|frame| async move {
        match frame {
            Ok(Message::Text(text)) => Some(Ok(text.to_string())),
            _ => None,
        }
    });
    sdk::Client
        .builder()
        .connect_with(Lines::new(outgoing, incoming), asking)
        .await
}

/// What `hub` gives of `kinds`, every page of it.
async fn exported_whole(
    hub: &Hub,
    kinds: Vec<asp::Kind>,
) -> anyhow::Result<asp::methods::Exported> {
    let mut held = None;
    let mut asked = asp::methods::Export {
        kinds,
        cursor: None,
    };
    let mut whole = hub.export(asked.clone(), &mut held).await?;
    while let Some(cursor) = whole.next_cursor.take() {
        asked.cursor = Some(cursor);
        let page = hub.export(asked.clone(), &mut held).await?;
        whole.state.go_on(page.state);
        whole.next_cursor = page.next_cursor;
    }
    assert!(held.is_none(), "the harness goes on");
    Ok(whole)
}

/// The thread-to-session map a hub kept in `dir`.
fn hub_sessions(dir: &std::path::Path) -> std::collections::BTreeMap<String, String> {
    link_files::saved::parse_json::<sessions::Kept>(
        &std::fs::read(dir.join("sessions.json")).unwrap(),
    )
    .unwrap()
    .threads
}

/// The list can follow session/new's response. The first command waits
/// for that session's list, even when another session already has one.
#[tokio::test]
async fn a_first_command_waits_for_its_own_delayed_list() {
    let dir = temp("hub-delayed-commands");
    let asked = Asked::default();
    let release = Arc::new(tokio::sync::Notify::new());
    let hub = Hub::new(Config {
        start: Box::new({
            let asked = asked.clone();
            let release = release.clone();
            move || Ok(fake_delayed(asked.clone(), 1, true, Some(release.clone())))
        }),
        cwd: "/agent".into(),
        key: Some(link_secretive::Secret::from(KEY.to_string())),
        agent: Some(AGENT.into()),
        sessions: dir.join("sessions.json"),
        state: None,
        tools: Tools::default(),
    })
    .with_calls(Duration::from_secs(10));
    let at = served(hub.clone()).await;
    let up = hub.up().await.unwrap();
    let pending =
        tokio::spawn(async move { say(&at, "telegram:42", "/chat:reset", Said::default()).await });
    link_test_kit::wait::eventually_async(
        "first command waiting for discovery",
        Duration::from_secs(5),
        || {
            hub.sessions
                .of("telegram:42")
                .unwrap()
                .is_some_and(|id| up.waiting_commands(&id))
        },
    )
    .await;
    assert_eq!(*asked.lock().unwrap(), ["new"]);
    release.notify_one();
    pending.await.unwrap().1.unwrap();
    assert_eq!(*asked.lock().unwrap(), ["new", "s1: /clear"]);
}
