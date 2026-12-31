//! What the tests share: programs of the folders beside this one
//! (`lnk-sandbox` from the core, `LNK_CORE` for another place, and
//! `lnk-memory-tool`, `lnk-run-tool` and `lnk-file-tool` from the
//! workspace's `tools/`, `LINK_TOOLS`), each built there once, as Link
//! harness runs them and links none; the model stand-in, answering as
//! its script says; and a conversation's events.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{Json, Router, routing::post};
use futures_util::StreamExt;
use link_model_stand_in::{Listening, StandIn};
pub use link_model_stand_in::{Script, ScriptHeld, Usage};
use serde_json::{Value, json};

/// `program` in the folder beside this one named `folder`, or at
/// `$env`, built there with all its programs.
fn beside(env: &str, folder: &str, program: &str) -> PathBuf {
    let root = std::env::var_os(env).map(PathBuf::from).unwrap_or_else(|| {
        // modules/agents/harnesses/link is three folders below the workspace root.
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../..")
            .join(folder)
    });
    link_test_kit::programs_in(&root).join(program)
}

/// `lnk-sandbox`, from `link-core`.
#[cfg(target_os = "linux")]
pub fn sandbox() -> PathBuf {
    beside("LNK_CORE", "core", "lnk-sandbox")
}

/// `lnk-sqlite-store`, the SQLite store driver, from `link-core`.
pub fn sqlite() -> PathBuf {
    beside("LNK_CORE", "core", "lnk-sqlite-store")
}

/// `lnk-file-store`, the `file` place's driver, from `link-core`.
pub fn file_driver() -> PathBuf {
    beside("LNK_CORE", "core", "lnk-file-store")
}

/// `lnk-memory-tool`, from `link-tools`.
#[cfg(target_os = "linux")]
pub fn memory() -> PathBuf {
    beside("LINK_TOOLS", "modules/agents/tools", "lnk-memory-tool")
}

/// `lnk-notepad-tool`, from `link-tools`.
#[cfg(target_os = "linux")]
pub fn notepad() -> PathBuf {
    beside("LINK_TOOLS", "modules/agents/tools", "lnk-notepad-tool")
}

/// `lnk-run-tool`, from `link-tools`.
#[cfg(target_os = "linux")]
pub fn run() -> PathBuf {
    beside("LINK_TOOLS", "modules/agents/tools", "lnk-run-tool")
}

/// `lnk-file-tool`, from `link-tools`.
#[cfg(target_os = "linux")]
pub fn file() -> PathBuf {
    beside("LINK_TOOLS", "modules/agents/tools", "lnk-file-tool")
}

/// The events of the conversation in `folder`, in order: its log
/// (`events.jsonl`), a line each.
pub fn events(folder: &Path) -> Vec<serde_json::Value> {
    let log = std::fs::read_to_string(folder.join("events.jsonl")).unwrap_or_default();
    log.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The logical conversation, excluding only internal evidence records.
pub fn conversation_events(folder: &Path) -> Vec<serde_json::Value> {
    events(folder)
        .into_iter()
        .filter(|event| event["role"] != link_harness::event::EVIDENCE)
        .collect()
}

/// Takes the window's mark out of every event of the log in `folder`,
/// as a conversation kept before the mark was: the next turn walks the
/// window from the first event.
pub fn forget_marks(folder: &Path) {
    let mut log = String::new();
    for mut event in events(folder) {
        event.as_object_mut().unwrap().remove("window");
        log += &format!("{event}\n");
    }
    std::fs::write(folder.join("events.jsonl"), log).unwrap();
}

/// Link's spec with `[window] compact_at = "never"`, and the keys of it
/// that are Link's (all but that one): what leaves the window leaves
/// unsummarized, as a test of dropping alone wants.
pub fn never_compacting() -> (link_agent_spec::Spec, Vec<String>) {
    use link_agent_spec::{CompactAt, Known, NEVER, resolve};
    let resolved = resolve(
        None,
        &[],
        &Known {
            name: "main".into(),
        },
    )
    .unwrap();
    let mut spec = resolved.spec.clone();
    spec.window.get_or_insert_default().compact_at = Some(CompactAt::Word(NEVER.into()));
    let defaults = resolved
        .links()
        .into_iter()
        .filter(|key| key != "window.compact_at")
        .collect();
    (spec, defaults)
}

/// Serves `app` on a random port of 127.0.0.1: the port.
pub async fn serve(app: Router) -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    port
}

/// A Notepad speaking MCP over HTTP, its one tool `remember`, answering
/// every call "Kept.": its address, as the `notepad` server's, for a
/// harness that gives the agent's notes only while it offers Notepad.
pub async fn fake_notepad() -> String {
    let app = Router::new().route(
        "/_link/mcp/notepad-main",
        post(|Json(message): Json<Value>| async move {
            use axum::response::IntoResponse;
            let method = message["method"].as_str().unwrap_or_default();
            if message.get("id").is_none() {
                return axum::http::StatusCode::ACCEPTED.into_response();
            }
            let result = match method {
                "initialize" => json!({"protocolVersion": "2025-06-18",
                    "capabilities": {"tools": {}}, "serverInfo": {"name": "fake", "version": "1"}}),
                "tools/list" => json!({"tools": [{"name": "remember",
                    "description": "Note something for yourself.",
                    "inputSchema": {"type": "object", "properties": {"note": {"type": "string"}}}}]}),
                "tools/call" => json!({"content": [{"type": "text", "text": "Kept."}]}),
                _ => json!({}),
            };
            let answer = Json(json!({"jsonrpc": "2.0", "id": message["id"], "result": result}));
            ([("mcp-session-id", "notepad")], answer).into_response()
        }),
    );
    let port = serve(app).await;
    format!("http://127.0.0.1:{port}/_link/mcp/notepad-main")
}

/// The model: the stand-in, answering as its script says on a port of
/// its own while this lives, keeping each request.
pub struct Model {
    pub stand_in: StandIn,
    listening: Listening,
}

impl Model {
    /// Its port, on 127.0.0.1.
    pub fn port(&self) -> u16 {
        self.listening.port()
    }

    /// Its address, a model's base URL.
    pub fn url(&self) -> String {
        self.listening.url()
    }

    /// The bodies of the answers it was asked for, oldest first.
    pub fn asked(&self) -> Vec<Value> {
        (self.stand_in.inferences().into_iter())
            .map(|asked| asked.body)
            .collect()
    }
}

/// The model saying `words` to every turn, in one piece.
pub fn saying(words: &str) -> Model {
    model(Script {
        otherwise: words.into(),
        ..Script::default()
    })
}

/// The model answering as `script` says.
pub fn model(script: Script) -> Model {
    model_held(script, Duration::ZERO)
}

/// [`model`], each answer's pieces `pause` apart.
pub fn model_held(script: Script, pause: Duration) -> Model {
    let stand_in = StandIn::new(Script {
        gap_ms: pause.as_millis() as u64,
        ..script
    })
    .unwrap();
    let listening = stand_in.listen(0).unwrap();
    Model {
        stand_in,
        listening,
    }
}

/// The script `toml` declares.
pub fn scripted(toml: &str) -> Script {
    link_model_stand_in::toml_script(toml).unwrap()
}

/// How a test's model sends each answer's rest, after its first piece.
#[derive(Clone, Copy, Debug)]
pub enum Hold {
    /// Each piece of its text this long after the one before.
    For(Duration),
    /// Once the test lets it go (`StandIn::let_go_up_to`): a test that
    /// orders a step on it waits for what it let go, never for a pause.
    Until,
}

impl From<Duration> for Hold {
    fn from(pause: Duration) -> Self {
        Self::For(pause)
    }
}

/// [`model`], each answer's rest sent as `hold` says.
pub fn model_holding(script: Script, hold: impl Into<Hold>) -> Model {
    match hold.into() {
        Hold::For(pause) => model_held(script, pause),
        Hold::Until => model(Script {
            held: ScriptHeld::Rest,
            ..script
        }),
    }
}

/// An agent's folder as a Link before Home, its own folder and its data
/// were three laid it out: everything in `files`.
pub fn flat(files: impl Into<PathBuf>) -> link_harness::agent::Folder {
    link_harness::agent::Folder::flat(&files.into())
}

/// The first `turns` lines of a harness's measures at `path`, once
/// they're written whole: each turn's is written after its answer, off
/// its way.
pub async fn measures(path: &Path, turns: usize) -> Vec<Value> {
    link_test_kit::wait::eventually_async(
        &format!("{turns} turns' measures in {}", path.display()),
        Duration::from_secs(5),
        || {
            let lines = link_measure_contract::client::written(path).unwrap();
            (lines.len() >= turns).then_some(lines)
        },
    )
    .await
}

/// Where a test harness on `port` takes ACP, as a bridge's endpoint.
pub fn acp(port: u16) -> String {
    format!(
        "http://127.0.0.1:{port}{}",
        link_connection_contract::acp::ACP_PATH
    )
}

/// How a message is asked of a test harness ([`ask_as`]): with its key,
/// naming its agent and ID when given, from someone else when given, its
/// conversation narrowed to `tools` and run on `model` when given.
#[derive(Clone, Copy, Default)]
pub struct Asking<'a> {
    pub key: &'a str,
    pub agent: Option<&'a str>,
    pub id: Option<&'a str>,
    pub from: Option<&'a str>,
    pub tools: Option<&'a [String]>,
    pub model: Option<&'a str>,
}

/// Asks `text` on `thread` of the harness on `port`, over ACP as a bridge
/// asks it: its whole answer, or why it was refused (the status a refused
/// connection got among it).
pub async fn ask_as(
    port: u16,
    thread: &str,
    text: &str,
    asking: Asking<'_>,
) -> Result<String, String> {
    ask_at(&acp(port), thread, text, asking).await
}

/// [`ask_as`], of the harness whose ACP is at `endpoint`.
pub async fn ask_at(
    endpoint: &str,
    thread: &str,
    text: &str,
    asking: Asking<'_>,
) -> Result<String, String> {
    let bridge = link_connection_contract::Bridge {
        agent: asking.agent.unwrap_or_default().into(),
        identity: link_connection_contract::bridge::Identity {
            agent: asking.id.unwrap_or_default().into(),
            ..Default::default()
        },
        endpoint: endpoint.into(),
        key: asking.key.to_string().into(),
        parts: true,
        settings: Value::Null.into(),
        ..Default::default()
    };
    let from = asking.from.map(|from| link_connection_contract::Speaker {
        from,
        name: None,
        hops: 0,
    });
    let (progress, _) = tokio::sync::watch::channel(link_connection_contract::Progress::default());
    let asked = link_connection_contract::ask_accepted(
        &bridge,
        thread,
        text,
        from,
        asking.tools,
        asking.model,
    );
    match async { asked.await?.answer(&progress).await }.await {
        Ok(link_connection_contract::Asked::Answer(answer)) => Ok(answer),
        // Shown already, as another message's.
        Ok(
            link_connection_contract::Asked::Steered | link_connection_contract::Asked::Along(_),
        ) => Ok(String::new()),
        Err(err) => Err(format!("{err:#}")),
    }
}

/// What [`ask_as`] came to as a status: 200 and the answer; a refused
/// connection's status and why; none when nothing answered on its port.
pub fn answered(asked: Result<String, String>) -> Option<(u16, String)> {
    match asked {
        Ok(answer) => Some((200, answer)),
        Err(why) if why.contains("reaching the agent") => None,
        Err(why) => {
            let status = why
                .split_once("the agent answered ")
                .and_then(|(_, rest)| rest.split_whitespace().next()?.parse().ok())
                .unwrap_or(0);
            Some((status, why))
        }
    }
}

/// The status an ACP connection to `endpoint` gets, opened with
/// `authorization` and `headers`: 101 when it opens.
pub async fn opens(endpoint: &str, authorization: Option<&str>, headers: &[(&str, &str)]) -> u16 {
    use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};
    let address = endpoint.replacen("http://", "ws://", 1);
    let mut request = address.into_client_request().unwrap();
    let sent = request.headers_mut();
    for (name, value) in authorization
        .map(|a| ("authorization", a))
        .iter()
        .chain(headers)
    {
        sent.insert(
            tungstenite::http::HeaderName::from_bytes(name.as_bytes()).unwrap(),
            value.parse().unwrap(),
        );
    }
    match tokio_tungstenite::connect_async(request).await {
        Ok(_) => 101,
        Err(tungstenite::Error::Http(response)) => response.status().as_u16(),
        Err(err) => panic!("{err}"),
    }
}

/// ACP's lines over a WebSocket to `endpoint`, opened with `key`.
pub async fn acp_lines(
    endpoint: &str,
    key: &str,
) -> impl link_agent_state_protocol::acp::ConnectTo<link_agent_state_protocol::acp::Client> {
    acp_lines_with(endpoint, key, &[]).await
}

/// [`acp_lines`], opened with `headers` too.
pub async fn acp_lines_with(
    endpoint: &str,
    key: &str,
    headers: &[(&'static str, &str)],
) -> impl link_agent_state_protocol::acp::ConnectTo<link_agent_state_protocol::acp::Client> {
    use futures_util::SinkExt;
    use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};
    let mut request = endpoint
        .replacen("http://", "ws://", 1)
        .into_client_request()
        .unwrap();
    request
        .headers_mut()
        .insert("authorization", format!("Bearer {key}").parse().unwrap());
    for (name, value) in headers {
        request.headers_mut().insert(*name, value.parse().unwrap());
    }
    let (socket, _) = tokio_tungstenite::connect_async(request)
        .await
        .expect("the key opens it");
    let (sink, stream) = socket.split();
    let outgoing = sink
        .sink_map_err(std::io::Error::other)
        .with(|line: String| async move {
            Ok::<_, std::io::Error>(tungstenite::Message::Text(line.into()))
        });
    let incoming = stream.filter_map(|frame| async move {
        match frame {
            Ok(tungstenite::Message::Text(text)) => Some(Ok(text.to_string())),
            Ok(_) => None,
            Err(err) => Some(Err(std::io::Error::other(err))),
        }
    });
    link_agent_state_protocol::acp::Lines::new(outgoing, incoming)
}

/// Prompts `thread` of the harness whose ACP is at `endpoint` with
/// `blocks`, as any ACP client may: the answer's text, or why it was
/// refused.
pub async fn prompt(
    endpoint: &str,
    key: &str,
    thread: &str,
    blocks: Vec<link_agent_state_protocol::acp::schema::v1::ContentBlock>,
) -> Result<String, String> {
    prompt_with(endpoint, key, thread, blocks, Value::Null).await
}

/// [`prompt`], with `meta` as its `_meta`, as a client of any making may
/// send it: none when null.
pub async fn prompt_with(
    endpoint: &str,
    key: &str,
    thread: &str,
    blocks: Vec<link_agent_state_protocol::acp::schema::v1::ContentBlock>,
    meta: Value,
) -> Result<String, String> {
    use link_agent_state_protocol::acp;
    use link_agent_state_protocol::acp::schema::v1::{
        ContentBlock, InitializeRequest, PromptRequest, ResumeSessionRequest, SessionId,
        SessionNotification, SessionUpdate,
    };
    let said = Arc::new(Mutex::new(String::new()));
    let heard = said.clone();
    let session = SessionId::new(thread);
    let answered = acp::Client
        .builder()
        .on_receive_notification(
            async move |update: SessionNotification, _cx| {
                if let SessionUpdate::AgentMessageChunk(chunk) = update.update
                    && let ContentBlock::Text(text) = chunk.content
                {
                    heard.lock().unwrap().push_str(&text.text);
                }
                Ok(())
            },
            acp::on_receive_notification!(),
        )
        .connect_with(
            acp_lines(endpoint, key).await,
            async |cx: acp::ConnectionTo<acp::Agent>| {
                cx.send_request(InitializeRequest::new(acp::schema::ProtocolVersion::V1))
                    .block_task()
                    .await?;
                cx.send_request(ResumeSessionRequest::new(session.clone(), "/"))
                    .block_task()
                    .await?;
                let mut asked = PromptRequest::new(session, blocks);
                asked.meta = meta.as_object().cloned();
                cx.send_request(asked).block_task().await
            },
        )
        .await;
    match answered {
        Ok(_) => Ok(said.lock().unwrap().clone()),
        Err(err) => Err(format!("{err:?}")),
    }
}

/// How many ports an agent of these tests takes: the Link Harness's one
/// and the one after it, for its tools. Its settings say so (`block`), or
/// its start would fit it to a block of its own elsewhere, one no test
/// holds.
pub const BLOCK: u32 = 2;

/// A base port whose block of [`BLOCK`] is free here, held by this test across
/// every test program on the machine until it's dropped: the agent the
/// test starts binds the block itself, so seeing it free doesn't keep
/// another run of this program from taking it first. From a range below
/// the ports the system hands out (from 32768) and Link's own (from
/// 18789), apart from the kit's (12000 to 15999) and Ollama's (11434).
pub fn free_block() -> link_test_kit::HeldNumber {
    let free = |p: u32| std::net::TcpListener::bind(("127.0.0.1", p as u16)).is_ok();
    // Spread by this process, so runs at once seldom try the same first.
    let start = (std::process::id() % 2000) * 8;
    let blocks: Vec<u32> = (9000..11000).step_by(BLOCK as usize).collect();
    let (passed, from) = blocks.split_at(start as usize % blocks.len());
    link_test_kit::HeldNumber::first("ports", from.iter().chain(passed).copied(), |base| {
        (base..base + BLOCK).all(free)
    })
}

/// Whether a test of the harness in Link's sandbox can run here: bubblewrap
/// and `curl`, through the kit's gates. Link's programs it runs come first
/// (`cargo build --workspace --bins`), so one not built fails the test.
#[cfg(target_os = "linux")]
pub fn sandboxed(built: &[&std::path::Path]) -> bool {
    for program in built {
        link_test_kit::programs::require(program, link_test_kit::programs::BUILD);
    }
    link_test_kit::gate::sandbox_with_landlock()
        && link_test_kit::gate::program("curl", &["--version"])
}
