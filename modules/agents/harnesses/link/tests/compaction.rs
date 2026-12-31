//! Compaction end to end, in process: a conversation past its window
//! keeps going, what left it summarized in an event of its own, and
//! saved to notes first where the agent has a tool to. A fake model
//! (OpenAI's chat completions, streamed) and a fake Notepad (MCP over
//! HTTP, `remember`, and `search`, another call) stand in for both.

use crate::common;

mod failed;
mod later;
mod long_turn;
mod quiet;
mod steered;
mod too_long;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use axum::{Json, Router, extract::State, http::HeaderMap, response::IntoResponse, routing::post};
use link_harness::{
    agent::{Agent, Agents, Thread},
    compact,
    config::Config,
    event,
    model::SUMMARY_HEAD,
    store::{Files, Store},
    tools,
    turn::{Harness, Telling},
};
use link_harness_contract::harness::Model;
use link_test_kit::TempDir;
use serde_json::{Value, json};

/// A Notepad with `remember`, and `search`, another call, which saving
/// never makes: the calls it was made.
async fn fake_notepad() -> (String, Arc<Mutex<Vec<Value>>>) {
    fake_notepad_saying("Kept.").await
}

/// [`fake_notepad`], whose every answer is `said`, `{n}` in it the answer's
/// number.
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
async fn fake_notepad_saying(said: &str) -> (String, Arc<Mutex<Vec<Value>>>) {
    let said = said.to_string();
    let calls = Arc::new(Mutex::new(Vec::<Value>::new()));
    let app = Router::new()
        .route(
            "/_link/mcp/notepad-main",
            post(
                move |State(calls): State<Arc<Mutex<Vec<Value>>>>,
                      headers: HeaderMap,
                      Json(message): Json<Value>| async move {
                    let method = message["method"].as_str().unwrap_or_default();
                    if method == "initialize" {
                        let answer = json!({"jsonrpc": "2.0", "id": message["id"],
                            "result": {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}},
                            "serverInfo": {"name": "fake", "version": "1"}}});
                        return ([("mcp-session-id", "s1")], Json(answer)).into_response();
                    }
                    if headers.get("mcp-session-id").is_none() {
                        return (axum::http::StatusCode::BAD_REQUEST, "no session").into_response();
                    }
                    if message.get("id").is_none() {
                        return axum::http::StatusCode::ACCEPTED.into_response();
                    }
                    let schema = json!({"type": "object", "properties": {"text": {"type": "string"}}});
                    let result = match method {
                        "tools/list" => json!({"tools": [
                            {"name": "search", "description": "Search your files.", "inputSchema": schema},
                            {"name": "remember", "description": "Add to your notes.", "inputSchema": schema},
                            {"name": "write", "description": "Write a file.", "inputSchema": {"type": "object",
                                "properties": {"file_path": {"type": "string"}, "content": {"type": "string"}}}}]}),
                        "tools/call" => {
                            let mut calls = calls.lock().unwrap();
                            calls.push(message["params"].clone());
                            let said = said.replace("{n}", &calls.len().to_string());
                            json!({"content": [{"type": "text", "text": said}]})
                        }
                        _ => json!({}),
                    };
                    Json(json!({"jsonrpc": "2.0", "id": message["id"], "result": result}))
                        .into_response()
                },
            ),
        )
        .route(
            "/_link/mcp/notepad-main",
            axum::routing::delete(|| async {
                // Ending a session takes a while, as a busy tool's may.
                tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
            }),
        )
        .with_state(calls.clone());
    let port = common::serve(app).await;
    (
        format!("http://127.0.0.1:{port}/_link/mcp/notepad-main"),
        calls,
    )
}

/// The model, answering each message "Answer <n>". Asked to summarize,
/// it first calls `notepad__remember` and `notepad__search` when it's
/// asked to save and may call, then answers "Summary of request <n>.",
/// <n> the request's number. Its rest comes as `hold` says. A model of
/// Link's facts (Haiku 5.5) counts its prompt as Link estimates it, a
/// token each four bytes, so its cost is its prompt's size's; any other
/// counts 30. It keeps what it was asked.
fn fake_model(hold: common::Hold, model: &str) -> common::Model {
    let mut script = common::scripted(
        r#"
otherwise = "Answer {n}"
status = "Refuse with"

[[rules]]
when = "notepad__remember"
calls = [
  { name = "notepad__remember", arguments = { text = "The owner counts messages." } },
  { name = "notepad__search", arguments = { text = "anything" } },
]
say = "Summary of request {n}."
no_tool = "Summary of request {n}."

[[rules]]
when = "[Link: everything above"
say = "Summary of request {n}."

[usage]
output = 5
costs = false
"#,
    );
    if model != "claude-haiku-5-5" {
        script.usage.input = Some(30);
    }
    if let common::Hold::For(_) = hold {
        script.pieces = 2;
    }
    common::model_holding(script, hold)
}

/// The request a summary was answered, by the number it says.
fn summarized_by<'a>(asked: &'a [Value], summary: &str) -> &'a Value {
    let n: usize = (summary.strip_prefix("Summary of request "))
        .and_then(|n| n.strip_suffix('.')?.parse().ok())
        .unwrap_or_else(|| panic!("not a summary: {summary}"));
    &asked[n - 1]
}

struct World {
    root: TempDir,
    agent: Agent,
    harness: Harness,
    asked: common::Model,
}

/// Link Harness for `main`, with Link's spec but `own`, the tools of
/// `env`, and a conversation's share of the window of `budget` tokens.
async fn world(name: &str, own: &str, env: Vec<(String, String)>, budget: usize) -> World {
    world_with(
        name,
        own,
        env,
        budget,
        std::time::Duration::ZERO.into(),
        false,
    )
    .await
}

/// [`world`] with Link's spec but `own`, on a model of Link's facts
/// named `model` (the fake one behind it), its conversation's share of
/// the window as the spec and the facts make it.
async fn world_on(name: &str, own: &str, model: &str) -> World {
    world_of(
        name,
        own,
        vec![],
        None,
        model,
        std::time::Duration::ZERO.into(),
        false,
    )
    .await
}

/// [`world`], with a model whose every answer is held as `hold` says
/// after its first piece.
async fn world_paused(
    name: &str,
    own: &str,
    env: Vec<(String, String)>,
    budget: usize,
    hold: impl Into<common::Hold>,
) -> World {
    world_with(name, own, env, budget, hold.into(), false).await
}

/// [`world_paused`], with the fake model as its fallback behind a first
/// that's off when `first_off`.
async fn world_with(
    name: &str,
    own: &str,
    env: Vec<(String, String)>,
    budget: usize,
    hold: common::Hold,
    first_off: bool,
) -> World {
    world_of(name, own, env, Some(budget), "fake", hold, first_off).await
}

/// [`world_with`], the fake model named `model`, the conversation's
/// share of the window `budget` tokens where it's given.
async fn world_of(
    name: &str,
    own: &str,
    env: Vec<(String, String)>,
    budget: Option<usize>,
    model: &str,
    hold: common::Hold,
    first_off: bool,
) -> World {
    let root = TempDir::new(&format!("compaction-{name}"));
    let asked = fake_model(hold, model);
    let model_url = asked.url();
    world_at(root, asked, model_url, own, env, budget, model, first_off).await
}

/// [`world_of`] in `root`, asking `asked`, at `model_url`.
#[expect(clippy::too_many_arguments, reason = "a world's parts, each named")]
async fn world_at(
    root: TempDir,
    asked: common::Model,
    model_url: String,
    own: &str,
    env: Vec<(String, String)>,
    budget: Option<usize>,
    model: &str,
    first_off: bool,
) -> World {
    let fake = Model {
        provider: "local".into(),
        name: Some(model.into()),
        base_url: Some(model_url),
        ..Model::default()
    };
    let (model, fallback) = match first_off {
        false => (fake, None),
        true => {
            // A port nothing listens on.
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let off = listener.local_addr().unwrap().port();
            drop(listener);
            let first = Model {
                provider: "local".into(),
                name: Some("qwen3".into()),
                base_url: Some(format!("http://127.0.0.1:{off}")),
                ..Model::default()
            };
            (first, Some(fake))
        }
    };
    let (home, files) = (root.join("home"), root.join("files"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&files).unwrap();
    let own = link_agent_spec::parse(&format!("schema = 1\n{own}")).unwrap();
    let known = link_agent_spec::Known {
        name: "main".into(),
    };
    let spec = link_agent_spec::resolve(Some(&own), &[], &known).unwrap();
    let agent = Agent::new("main").unwrap();
    let mut agents = Agents::default();
    agents.add(agent.clone(), home, common::flat(files));
    Files::new(agents.clone())
        .set_config(
            &agent,
            &Config {
                model,
                fallback,
                defaults: spec.links(),
                spec: Some(spec.spec),
                ..Config::default()
            },
        )
        .unwrap();
    agents.allow_tools(&agent, tools::from_env(env));
    let harness = Harness::new(agents.clone(), Arc::new(Files::new(agents))).unwrap();
    let harness = match budget {
        Some(budget) => harness.with_budget(budget),
        None => harness,
    };
    World {
        root,
        agent,
        harness,
        asked,
    }
}

impl World {
    /// Sends messages `from` to `to` on `thread`, about 100 tokens each:
    /// each answered, never with a summary.
    async fn say(&self, thread: &Thread, from: usize, to: usize) {
        for n in from..=to {
            let text = format!("Message {n}: {}", "word ".repeat(80));
            let (pieces, mut heard) = tokio::sync::mpsc::channel(64);
            let answer = self
                .harness
                .turn(&self.agent, thread, &text, pieces)
                .await
                .unwrap();
            assert!(answer.text.starts_with("Answer "), "{}", answer.text);
            let mut all = String::new();
            while let Ok(piece) = heard.try_recv() {
                all += &piece;
            }
            assert!(!all.contains("Summary"), "{all}");
        }
    }

    fn folder(&self, thread: &str) -> PathBuf {
        self.root.join("files/chats").join(thread)
    }

    fn asked(&self) -> Vec<Value> {
        self.asked.asked()
    }
}

/// Each request's last message, as text.
fn last_text(request: &Value) -> String {
    let messages = request["messages"].as_array().unwrap();
    messages.last().unwrap()["content"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

fn summarizing(request: &Value) -> bool {
    last_text(request).starts_with("[Link: everything above")
}

/// Whether `request` asks for an answer to a message of the owner's.
fn answering(request: &Value) -> bool {
    let messages = request["messages"].as_array().unwrap();
    !summarizing(request) && messages.last().unwrap()["role"] == "user"
}

/// Whether `request` asks only for a summary, saving nothing.
fn only_summarizing(request: &Value) -> bool {
    let text = last_text(request);
    summarizing(request)
        && !text.contains("notepad__remember")
        && text.ends_with(&compact::SUMMARIZE[compact::SUMMARIZE.len() - 40..])
}

/// The summaries in `folder`'s events.
fn summaries(folder: &Path) -> Vec<Value> {
    common::events(folder)
        .into_iter()
        .filter(|e| e["role"] == event::SUMMARY)
        .collect()
}

/// Past its window, a conversation keeps going: what leaves is saved to
/// notes, then summarized in an event of its own, which the window
/// starts with. The turn answers first, with the window it last sent;
/// the summary is asked after, as that prompt and its answer and the
/// request, so the provider's cache holds for all of it; each summary
/// covers the one before; it never reaches the chat or the copy for
/// people.
#[tokio::test]
async fn a_conversation_past_its_window_keeps_going_with_a_summary() {
    let (notepad, calls) = fake_notepad().await;
    let world = world(
        "summary",
        "",
        vec![("LNK_TOOL_NOTEPAD".into(), notepad)],
        600,
    )
    .await;
    let thread = Thread::new("telegram:42").unwrap();
    world.say(&thread, 1, 14).await;

    let folder = world.folder("telegram-42");
    let summaries = summaries(&folder);
    assert!(summaries.len() >= 2, "{summaries:?}");
    let asked = world.asked();
    let mut covers = 0;
    for pair in summaries.windows(2) {
        // Each covers more, and was asked with the one before it: it
        // holds every message the one before did.
        let (before, summary) = (pair[0]["text"].as_str().unwrap(), &pair[1]);
        let request = summarized_by(&asked, summary["text"].as_str().unwrap());
        assert!(request.to_string().contains(before), "{summary}");
    }
    for summary in &summaries {
        assert!(summary["covers"].as_u64().unwrap() > covers, "{summary}");
        covers = summary["covers"].as_u64().unwrap();
        // Saved first: the remember call kept with it, the other refused.
        let saved: Vec<&str> = summary["calls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap())
            .collect();
        assert_eq!(saved, [compact::REMEMBER], "{summary}");
        assert!(summary["tokens"]["uncached"].as_u64().unwrap() > 0);
    }
    let made: Vec<Value> = calls.lock().unwrap().clone();
    assert_eq!(made.len(), summaries.len(), "{made:?}");
    assert!(made.iter().all(|c| c["name"] == "remember"), "{made:?}");

    let asked = world.asked();
    // The last answer: a summary at the window's head, the first message
    // gone.
    let last = asked.iter().rev().find(|r| answering(r)).unwrap();
    let head = last["messages"][0]["content"].as_str().unwrap();
    assert!(head.starts_with(SUMMARY_HEAD), "{head}");
    assert!(
        summaries
            .iter()
            .any(|s| head.contains(s["text"].as_str().unwrap())),
        "{head}"
    );
    assert!(!head.contains("Message 1:"), "{head}");
    // Each summary asked right after the answer, as that request, its
    // answer and the ask: the provider's cache holds for all of it. It
    // says which message stays.
    let mut checked = 0;
    for pair in asked.windows(2) {
        let (before, now) = (&pair[0], &pair[1]);
        if summarizing(now) {
            assert!(answering(before), "{before}");
            let now_messages = now["messages"].as_array().unwrap();
            let before_messages = before["messages"].as_array().unwrap();
            assert_eq!(now_messages.len(), before_messages.len() + 2);
            assert_eq!(now_messages[..before_messages.len()], before_messages[..]);
            assert_eq!(now_messages[before_messages.len()]["role"], "assistant");
            assert_eq!(now["tools"], before["tools"]);
            assert_eq!(now.get("tool_choice"), before.get("tool_choice"));
            let ask = last_text(now);
            assert!(ask.contains("notepad__remember"), "{ask}");
            assert!(ask.contains("the message that begins \"Message "), "{ask}");
            checked += 1;
        }
    }
    assert_eq!(checked, summaries.len());

    // Never to people: the copy holds the messages, not the summaries.
    let copy = std::fs::read_to_string(folder.join("conversation.md")).unwrap();
    assert!(copy.contains("Message 14:"));
    assert!(!copy.contains("Summary of"), "{copy}");

    // A process with none of it (the window's mark gone) starts the
    // window with the same summary.
    common::forget_marks(&folder);
    world.say(&thread, 15, 15).await;
    let asked = world.asked();
    let last = asked.iter().rev().find(|r| answering(r)).unwrap();
    let head = last["messages"][0]["content"].as_str().unwrap().to_string();
    assert!(head.starts_with(SUMMARY_HEAD), "{head}");
}

/// With the first model off, what leaves the window is summarized by the
/// fallback, as the turns are answered by it.
#[tokio::test]
async fn with_the_first_model_off_the_fallback_summarizes() {
    let world = world_with(
        "fallback",
        "",
        vec![],
        600,
        std::time::Duration::ZERO.into(),
        true,
    )
    .await;
    let thread = Thread::new("telegram:42").unwrap();
    world.say(&thread, 1, 10).await;
    let summaries = summaries(&world.folder("telegram-42"));
    assert!(!summaries.is_empty());
    for summary in &summaries {
        let text = summary["text"].as_str().unwrap();
        assert!(text.starts_with("Summary of request "), "{summary}");
    }
    assert!(world.asked().iter().any(summarizing));
}

/// The turn that compacts answers first: its first piece comes as soon
/// as any turn's, and its answer is told while the summary's answers are
/// still held, so it never waits for them; the summary runs after, under
/// its lease, before the turn ends. A model that holds each answer after
/// its first piece until the test lets it go stands in: the order is
/// what the test let go, never how long anything took.
#[tokio::test(flavor = "multi_thread")]
async fn a_turn_that_compacts_answers_first() {
    let (notepad, _calls) = fake_notepad().await;
    let env = vec![("LNK_TOOL_NOTEPAD".into(), notepad)];
    let world = world_paused("first", "", env, 600, common::Hold::Until).await;
    let let_go = &world.asked.stand_in;
    let thread = Thread::new("telegram:42").unwrap();
    let folder = world.folder("telegram-42");
    let mut compacted = 0;
    for n in 1..=12 {
        let text = format!("Message {n}: {}", "word ".repeat(80));
        let (pieces, mut heard) = tokio::sync::mpsc::channel(64);
        let (told, answer) = tokio::sync::oneshot::channel();
        let before = summaries(&folder).len();
        let asked_before = world.asked().len();
        let turn = world.harness.ask_told(
            &world.agent,
            &thread,
            event::Event::user(&text),
            pieces,
            None,
            Some(Telling::new(told, Default::default())),
            None,
        );
        let watch = async {
            // Its first piece while the model holds the rest: the answer
            // was asked first, nothing before it.
            heard.recv().await.expect("its answer's first piece");
            let asked = world.asked();
            assert_eq!(asked.len(), asked_before + 1, "message {n}: {asked:?}");
            assert!(answering(&asked[asked_before]), "message {n}: {asked:?}");
            let_go.let_go_only(asked_before + 1);
            // Told with every answer after its own held: it waits for
            // none of the summary's. Not told, the turn ended.
            let limit = link_test_kit::wait::scaled(std::time::Duration::from_secs(30));
            let told = tokio::time::timeout(limit, answer)
                .await
                .unwrap_or_else(|_| panic!("message {n}: not told in {limit:?}, the rest held"))
                .ok();
            if told.is_some() {
                assert_eq!(summaries(&folder).len(), before, "message {n}");
                let_go.let_go();
            }
            told
        };
        let (asked, told) = tokio::join!(turn, watch);
        asked.unwrap();
        // The next turn's answers held again.
        let_go.let_go_only(world.asked().len());
        if summaries(&folder).len() == before {
            assert!(told.is_none(), "message {n}: told without a summary");
            continue;
        }
        compacted += 1;
        let told = told.expect("a turn that compacts tells its answer first");
        assert!(told.text.starts_with("Answer "), "{}", told.text);
        // The summary (a save, then a summary: two answers) asked after
        // the answer, and written before the turn ended.
        let asked = world.asked();
        let since = &asked[asked_before..];
        assert_eq!(since.len(), 3, "message {n}: {since:?}");
        assert!(answering(&since[0]), "message {n}: {since:?}");
        assert!(summarizing(&since[1]), "message {n}: {since:?}");
        assert!(!answering(&since[2]), "message {n}: {since:?}");
    }
    assert!(compacted >= 1);
}

/// A message that comes while a turn summarizes after its answer waits
/// for a turn of its own: the answer it would have joined is given.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_while_it_summarizes_gets_its_own_answer() {
    let (notepad, _calls) = fake_notepad().await;
    let pause = std::time::Duration::from_millis(300);
    let env = vec![("LNK_TOOL_NOTEPAD".into(), notepad)];
    let world = world_paused("while", "", env, 600, pause).await;
    let thread = Thread::new("telegram:42").unwrap();
    // Message 5 is the first whose turn compacts (as above).
    world.say(&thread, 1, 4).await;
    let say = |n: usize| event::Event::user(&format!("Message {n}: {}", "word ".repeat(80)));
    let (pieces, _heard) = tokio::sync::mpsc::channel(64);
    let (told, answer) = tokio::sync::oneshot::channel();
    let turn = world.harness.ask_told(
        &world.agent,
        &thread,
        say(5),
        pieces,
        None,
        Some(Telling::new(told, Default::default())),
        None,
    );
    let next = async {
        let told = answer.await.expect("message 5's turn compacts");
        assert!(told.text.starts_with("Answer "), "{}", told.text);
        let (pieces, _heard) = tokio::sync::mpsc::channel(64);
        let second = world
            .harness
            .ask(&world.agent, &thread, say(6), pieces, None)
            .await
            .unwrap();
        (told.text, second)
    };
    let (first, (told, second)) = tokio::join!(turn, next);
    // The turn that told its answer answers nothing after it: never the
    // message that came meanwhile, whose caller it can't reach.
    let link_harness::turn::Asked::Answered(first) = first.unwrap() else {
        panic!("message 5 joined another turn");
    };
    assert_eq!(first.text, told, "message 5's turn answered message 6");
    let link_harness::turn::Asked::Answered(second) = second else {
        panic!("it joined a turn that had answered: {second:?}");
    };
    assert!(second.text.starts_with("Answer "), "{}", second.text);
    assert_ne!(second.text, told);
    assert_eq!(summaries(&world.folder("telegram-42")).len(), 1);
}

/// A message that comes after the summary is written but before the
/// turn lets its lease go (it ends its tools' sessions first) still gets
/// its own answer, not joined to a turn that won't answer it.
#[tokio::test(flavor = "multi_thread")]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
async fn a_message_as_the_summarizing_turn_ends_gets_its_own_answer() {
    let (notepad, _calls) = fake_notepad().await;
    // A tool of its own, not memory's kept one: its session ends with
    // the turn, slowly.
    let env = vec![("LNK_TOOL_NOTEPAD".into(), notepad)];
    let world = world("ending", "", env, 600).await;
    let thread = Thread::new("telegram:42").unwrap();
    let folder = world.folder("telegram-42");
    world.say(&thread, 1, 4).await;
    let say = |n: usize| event::Event::user(&format!("Message {n}: {}", "word ".repeat(80)));
    let (pieces, _heard) = tokio::sync::mpsc::channel(64);
    let (told, answer) = tokio::sync::oneshot::channel();
    let turn = world.harness.ask_told(
        &world.agent,
        &thread,
        say(5),
        pieces,
        None,
        Some(Telling::new(told, Default::default())),
        None,
    );
    let next = async {
        answer.await.expect("message 5's turn compacts");
        // Summarized: the turn now ends its tools' sessions.
        while summaries(&folder).is_empty() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let (pieces, _heard) = tokio::sync::mpsc::channel(64);
        world
            .harness
            .ask(&world.agent, &thread, say(6), pieces, None)
            .await
            .unwrap()
    };
    let (first, second) = tokio::join!(turn, next);
    first.unwrap();
    let link_harness::turn::Asked::Answered(second) = second else {
        panic!("it joined a turn that had answered: {second:?}");
    };
    assert!(second.text.starts_with("Answer "), "{}", second.text);
}

/// A conversation only of others' messages (a teammate's) is summarized
/// without saving notes: notes are the owner's.
#[tokio::test]
async fn others_conversations_save_no_notes() {
    let (notepad, calls) = fake_notepad().await;
    let world = world(
        "others",
        "",
        vec![("LNK_TOOL_NOTEPAD".into(), notepad)],
        600,
    )
    .await;
    let thread = Thread::new("agent:abc").unwrap();
    for n in 1..=10 {
        let text = format!("Message {n}: {}", "word ".repeat(80));
        let (pieces, _heard) = tokio::sync::mpsc::channel(64);
        let message = event::Event {
            from: Some("agent:abc".into()),
            ..event::Event::user(&text)
        };
        world
            .harness
            .ask(&world.agent, &thread, message, pieces, None)
            .await
            .unwrap();
    }
    let asked = world.asked();
    let requests: Vec<&Value> = asked.iter().filter(|r| summarizing(r)).collect();
    assert!(!requests.is_empty());
    for request in requests {
        assert!(only_summarizing(request), "{}", last_text(request));
    }
    assert!(calls.lock().unwrap().is_empty());
}

/// Without a tool to save with, or with `save_notes = false`, it only
/// summarizes, calling nothing; with `compact_at = "never"`, what
/// leaves the window leaves unsummarized.
#[tokio::test]
async fn it_saves_only_where_it_can_and_compacts_only_when_asked() {
    let (notepad, calls) = fake_notepad().await;
    for (name, own, env) in [
        ("bare", "", vec![]),
        (
            "unsaved",
            "[window]\nsave_notes = false\n",
            vec![("LNK_TOOL_NOTEPAD".to_string(), notepad.clone())],
        ),
    ] {
        let world = world(name, own, env, 600).await;
        let thread = Thread::new("telegram:42").unwrap();
        world.say(&thread, 1, 10).await;
        let summaries = summaries(&world.folder("telegram-42"));
        assert!(!summaries.is_empty(), "{name}");
        assert!(summaries.iter().all(|s| s.get("calls").is_none()), "{name}");
        let asked = world.asked();
        let requests: Vec<&Value> = asked.iter().filter(|r| summarizing(r)).collect();
        assert_eq!(requests.len(), summaries.len(), "{name}");
        for request in requests {
            assert!(only_summarizing(request), "{name}: {}", last_text(request));
        }
    }
    assert!(calls.lock().unwrap().is_empty());

    let world = world("never", "[window]\ncompact_at = \"never\"\n", vec![], 600).await;
    let thread = Thread::new("telegram:42").unwrap();
    world.say(&thread, 1, 10).await;
    assert!(summaries(&world.folder("telegram-42")).is_empty());
    let asked = world.asked();
    assert!(!asked.iter().any(summarizing));
    let last = asked.last().unwrap().to_string();
    assert!(!last.contains("Message 1:"), "{last}");
    assert!(!last.contains(SUMMARY_HEAD));
}

/// A model whose price jumps compacts within its first price: Haiku 5.5
/// costs five times as much past 100,000 tokens of prompt, so its
/// window stops there, whatever `[window] max` says, and a conversation
/// of 112,000 tokens is summarized. With `past_price_jump = true` the
/// window is the whole of `max`, and the same conversation fits: each
/// answer's cost is estimated at its prompt's price, the higher past the
/// jump.
#[tokio::test]
async fn a_conversation_compacts_before_its_models_price_jumps() {
    for (name, own, compacts) in [
        ("capped", "[window]\nmax = 1000000\n", true),
        (
            "past",
            "[window]\nmax = 1000000\npast_price_jump = true\n",
            false,
        ),
    ] {
        let world = world_on(name, own, "claude-haiku-5-5").await;
        let thread = Thread::new("telegram:42").unwrap();
        // Twenty-eight messages of about 4,000 tokens each.
        for n in 1..=28 {
            let text = format!("Message {n}: {}", "word ".repeat(3200));
            let (pieces, _heard) = tokio::sync::mpsc::channel(64);
            let answer = world.harness.turn(&world.agent, &thread, &text, pieces);
            assert!(answer.await.unwrap().text.starts_with("Answer "), "{name}");
        }
        let summaries = summaries(&world.folder("telegram-42"));
        assert_eq!(!summaries.is_empty(), compacts, "{name}");
        let sent = |r: &Value| link_model_contract::context::text_tokens(&r.to_string());
        let longest = world.asked().iter().map(sent).max().unwrap();
        match compacts {
            true => assert!(longest < 100_000, "{name}: {longest}"),
            false => assert!(longest > 100_000, "{name}: {longest}"),
        }
        let facts = link_model_contract::known("claude-haiku-5-5")
            .unwrap()
            .unwrap()
            .facts;
        let (base, jump) = (facts.price.unwrap(), facts.above[0]);
        let mut past = 0;
        let answers = common::events(&world.folder("telegram-42"));
        for answer in answers.iter().filter(|e| e["role"] == "assistant") {
            let input = answer["tokens"]["uncached"].as_u64().unwrap();
            let price = match input > u64::from(jump.tokens) {
                true => jump.price,
                false => base,
            };
            past += usize::from(input > u64::from(jump.tokens));
            let cost = answer["cost"].as_f64().unwrap();
            assert!(
                (cost - price.of(&tokens(input, 5), &[]).unwrap()).abs() < 1e-12,
                "{name}: {answer}"
            );
        }
        assert_eq!(past > 0, !compacts, "{name}: a call past the jump");
    }
}

/// `[window] compact_at` is the share of the window a conversation
/// fills before what leaves it is summarized: at 0.5 the first summary
/// comes with fewer messages than at 0.75, and in each case the
/// conversation was past its share of the budget (the share, as the
/// walk steps it) when it came, and within one message and answer of it
/// before. Never is not asked here: its own test holds that.
#[tokio::test]
async fn compact_at_moves_where_the_first_summary_comes() {
    let full = 1000usize;
    let mut first = Vec::new();
    for (name, at, share) in [("half", "0.5", 0.5f64), ("three-quarters", "0.75", 0.75)] {
        let world = world(
            name,
            &format!("[window]\ncompact_at = {at}\n"),
            vec![],
            full,
        )
        .await;
        let thread = Thread::new("telegram:42").unwrap();
        let folder = world.folder("telegram-42");
        let tokens = || -> usize {
            common::events(&folder)
                .into_iter()
                .filter(|e| e["role"] == event::USER || e["role"] == event::ASSISTANT)
                .map(|e| serde_json::from_value::<event::Event>(e).unwrap())
                .map(|e| link_harness::window::tokens(&e))
                .sum()
        };
        let walked = link_harness::window::steady(((full as f64) * share) as usize);
        let mut made = None;
        let mut before = 0;
        for n in 1..=30 {
            world.say(&thread, n, n).await;
            if !summaries(&folder).is_empty() {
                made = Some((n, tokens()));
                break;
            }
            before = tokens();
        }
        let (n, at_summary) = made.unwrap_or_else(|| panic!("{name}: no summary in 30 messages"));
        assert!(
            before <= walked,
            "{name}: compacted at message {n} though {before} tokens are within {walked}"
        );
        assert!(
            at_summary > walked,
            "{name}: compacted at message {n} with {at_summary} tokens, within {walked}"
        );
        first.push(n);
    }
    assert!(
        first[0] < first[1],
        "0.5 and 0.75 first compact at {first:?}"
    );
}

/// `/chat:status` says the window a turn fills: Haiku 5.5's price jumps
/// at 100,000 tokens, so its window stops there, whatever `max` says,
/// unless `past_price_jump`; and `max` below it is the window.
#[tokio::test]
async fn the_status_names_the_window_a_turn_sends() {
    for (name, own, window) in [
        ("default", "", "100000"),
        ("capped", "[window]\nmax = 1000000\n", "100000"),
        ("small", "[window]\nmax = 8000\n", "8000"),
        (
            "past",
            "[window]\nmax = 1000000\npast_price_jump = true\n",
            "1000000",
        ),
    ] {
        let world = world_on(name, own, "claude-haiku-5-5").await;
        let thread = Thread::new("telegram:42").unwrap();
        let (pieces, _heard) = tokio::sync::mpsc::channel(64);
        let status = world
            .harness
            .turn(&world.agent, &thread, "/chat:status", pieces)
            .await
            .unwrap()
            .text;
        assert!(
            status.contains(&format!(" of {window} tokens")),
            "{name}: {status}"
        );
    }
}

/// A model that answers the owner's messages but, asked to summarize,
/// sends nothing but its usage (a request that comes back empty, as a
/// provider's can): the owner's message was answered, no summary is
/// written, and the turn ends, so the next message is answered and not
/// left queued behind a turn that never finishes. Every later turn
/// tries again.
#[tokio::test]
async fn a_summary_that_comes_back_empty_never_leaves_a_turn_running() {
    let root = TempDir::new("compaction-empty-summary");
    let asked = common::model(common::scripted(
        r#"
otherwise = "Answer {n}"

[[rules]]
when = "[Link: everything above"
say = ""

[usage]
input = 30
output = 5
costs = false
"#,
    ));
    let fake = Model {
        provider: "local".into(),
        name: Some("fake".into()),
        base_url: Some(asked.url()),
        ..Model::default()
    };
    let (home, files) = (root.join("home"), root.join("files"));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&files).unwrap();
    let own = link_agent_spec::parse("schema = 1\n").unwrap();
    let known = link_agent_spec::Known {
        name: "main".into(),
    };
    let spec = link_agent_spec::resolve(Some(&own), &[], &known).unwrap();
    let agent = Agent::new("main").unwrap();
    let mut agents = Agents::default();
    agents.add(agent.clone(), home, common::flat(files));
    Files::new(agents.clone())
        .set_config(
            &agent,
            &Config {
                model: fake,
                defaults: spec.links(),
                spec: Some(spec.spec),
                ..Config::default()
            },
        )
        .unwrap();
    let harness = Harness::new(agents.clone(), Arc::new(Files::new(agents)))
        .unwrap()
        .with_budget(600);
    let thread = Thread::new("telegram:42").unwrap();
    let limit = link_test_kit::wait::scaled(std::time::Duration::from_secs(30));
    for n in 1..=12 {
        let text = format!("Message {n}: {}", "word ".repeat(80));
        let (pieces, _heard) = tokio::sync::mpsc::channel(64);
        let turn = harness.turn(&agent, &thread, &text, pieces);
        let answer = tokio::time::timeout(limit, turn)
            .await
            .unwrap_or_else(|_| panic!("message {n}: its turn was still running after {limit:?}"))
            .unwrap();
        assert!(
            answer.text.starts_with("Answer "),
            "message {n}: {}",
            answer.text
        );
    }
    assert!(
        asked.asked().iter().any(summarizing),
        "a summary was asked, or the window never filled"
    );
    let events = common::events(&root.join("files/chats/telegram-42"));
    assert!(
        events.iter().all(|e| e["role"] != event::SUMMARY),
        "an empty answer was kept as a summary"
    );
    assert_eq!(
        events.iter().filter(|e| e["role"] == "assistant").count(),
        12,
        "every message was answered"
    );
}

/// `input` tokens of prompt, none of them cached, and `output` of answer.
fn tokens(input: u64, output: u64) -> link_model_contract::chat::Tokens {
    link_model_contract::chat::Tokens {
        uncached: Some(input),
        output: Some(output),
        ..Default::default()
    }
}
