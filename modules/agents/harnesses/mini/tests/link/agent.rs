//! A whole turn against a stand-in model and a stand-in tool server.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::{Json, Router, extract::State, response::IntoResponse, routing::post};
use link_connection_contract::acp::Said;
use link_harness_contract::harness::Model;
use serde_json::{Value, json};

use super::*;

/// How a stand-in behaves.
#[derive(Clone, Copy, PartialEq)]
enum Does {
    /// Its tool server never answers `tools/list`.
    HangsListing,
    /// Its tool never answers a call.
    HangsCalling,
    /// The model never answers.
    HangsAsking,
    /// Its tool answers 1 MiB, its error as long.
    Floods,
    /// It lists two tools by one name, and one no provider takes.
    Repeats,
    /// The model asks for a call, then closes its stream with no reason,
    /// no `[DONE]` and no last line break.
    Closes,
    /// It lists more than is offered, a small tool last.
    Crowds,
    /// The model calls a tool every time it's asked.
    CallsForEver,
    /// Each of the model's answers is cut in the middle of a call.
    Cuts,
}

#[derive(Clone)]
struct World {
    does: Does,
    /// Each request the model took.
    asked: Arc<Mutex<Vec<Value>>>,
    calls: Arc<Mutex<u32>>,
    /// Each request the tool server was told is cancelled.
    cancelled: Arc<Mutex<Vec<Value>>>,
    /// The ID of each call it took.
    called: Arc<Mutex<Vec<Value>>>,
}

async fn model(State(world): State<World>, Json(body): Json<Value>) -> impl IntoResponse {
    let round = {
        let mut asked = world.asked.lock().unwrap();
        asked.push(body.clone());
        asked.len()
    };
    if world.does == Does::HangsAsking && round == 1 {
        std::future::pending::<()>().await;
    }
    let calls = match world.does {
        Does::HangsCalling | Does::Floods => round <= 2,
        Does::Closes => round == 1,
        does => matches!(does, Does::CallsForEver | Does::Cuts),
    };
    let delta = match calls && body.get("tools").is_some() {
        true => json!({"tool_calls": [{"index": 0, "id": format!("call-{round}"),
            "function": {"name": "kit__big", "arguments": "{}"}}]}),
        false => json!({"content": "done"}),
    };
    let finish = match (delta.get("content").is_some(), world.does) {
        (true, _) => "stop",
        (false, Does::Cuts) => "length",
        (false, _) => "tool_calls",
    };
    if world.does == Does::Closes && calls {
        let event = json!({"choices": [{"index": 0, "delta": delta}]});
        return (
            [("content-type", "text/event-stream")],
            format!("data: {event}"),
        );
    }
    let events = [
        json!({"choices": [{"index": 0, "delta": delta}]}),
        json!({"choices": [{"index": 0, "delta": {}, "finish_reason": finish}]}),
    ];
    let mut body: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
    body.push_str("data: [DONE]\n\n");
    ([("content-type", "text/event-stream")], body)
}

async fn tools(State(world): State<World>, Json(body): Json<Value>) -> impl IntoResponse {
    let tool = |name: &str, said: &str| {
        json!({"name": name, "description": said,
        "inputSchema": {"type": "object"}})
    };
    if body["method"] == "tools/call" {
        world.called.lock().unwrap().push(body["id"].clone());
    }
    let result = match body["method"].as_str().unwrap() {
        "notifications/cancelled" => {
            let id = body["params"]["requestId"].clone();
            world.cancelled.lock().unwrap().push(id);
            json!({})
        }
        "tools/list" if world.does == Does::HangsListing => std::future::pending().await,
        "tools/list" if world.does == Does::Repeats => {
            json!({"tools": [tool("big", "first"), tool("big", "second"), tool("a b", "odd")]})
        }
        "tools/list" if world.does == Does::Crowds => {
            let wide = "s".repeat(15_000);
            let mut listed: Vec<Value> = (0..12)
                .map(|n| json!({"name": format!("wide{n}"), "inputSchema": {"title": wide}}))
                .collect();
            listed.push(tool("small", "small"));
            json!({"tools": listed})
        }
        "tools/list" => json!({"tools": [tool("big", "big")]}),
        "tools/call" if world.does == Does::HangsCalling => std::future::pending().await,
        "tools/call" => {
            let call = {
                let mut calls = world.calls.lock().unwrap();
                *calls += 1;
                *calls
            };
            if call == 2 {
                return Json(json!({"jsonrpc": "2.0", "id": 1,
                    "error": {"code": -1, "message": "e".repeat(1 << 20)}}));
            }
            json!({"content": [{"type": "text", "text": "t".repeat(1 << 20)}]})
        }
        _ => json!({}),
    };
    Json(json!({"jsonrpc": "2.0", "id": 1, "result": result}))
}

async fn world(does: Does) -> (World, Arc<super::super::acp::Options>, String) {
    link_fetch::install_crypto_provider();
    let world = World {
        does,
        asked: Arc::default(),
        calls: Arc::default(),
        cancelled: Arc::default(),
        called: Arc::default(),
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new()
        .route("/mcp", post(tools))
        .fallback(post(model))
        .with_state(world.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let options = super::super::acp::Options::new(Model {
        provider: "openrouter".into(),
        name: Some("openrouter/example/model".into()),
        base_url: Some(at.clone()),
        ..Model::default()
    });
    (world, Arc::new(options), format!("{at}/mcp"))
}

/// One message on `thread`, answered or refused within `within`.
async fn say(
    harness: &Harness,
    options: &super::super::acp::Options,
    thread: &str,
    url: &str,
    within: Duration,
) -> Option<anyhow::Result<()>> {
    harness
        .servers
        .lock()
        .unwrap()
        .insert(thread.into(), vec![("kit".into(), url.into())]);
    let (pieces, mut heard) = mpsc::channel(64);
    tokio::spawn(async move { while heard.recv().await.is_some() {} });
    let turn = harness.turn(
        options,
        thread,
        "hello",
        Said::default(),
        pieces,
        harness.stoppable(thread),
    );
    tokio::time::timeout(within, turn).await.ok()
}

/// A stop ends what the turn waits for, whichever it is, and the
/// conversation goes on with the next message.
#[tokio::test]
async fn a_stop_ends_the_turn_and_the_next_message_is_answered() {
    for (does, asked) in [(Does::HangsAsking, 1), (Does::HangsCalling, 1)] {
        let (world, options, url) = world(does).await;
        let harness = Arc::new(Harness::new(false));
        let thread = format!("stop-{}", does as u8);
        let turn = {
            let (harness, thread, url) = (harness.clone(), thread.clone(), url.clone());
            let options = options.clone();
            tokio::spawn(async move {
                say(&harness, &options, &thread, &url, Duration::from_secs(8)).await
            })
        };
        link_test_kit::eventually_async("the model asked", Duration::from_secs(5), || {
            world.asked.lock().unwrap().len() >= asked
        })
        .await;
        // Asked again until it ends, for a call that hasn't begun.
        link_test_kit::eventually_async("the turn's end", Duration::from_secs(9), || {
            harness.cancel(&thread);
            turn.is_finished()
        })
        .await;
        let ended = turn.await.unwrap().expect("the stop didn't end it");
        assert!(ended.unwrap_err().is::<Stopped>());
        // The model isn't asked again, and the call's server is told.
        assert_eq!(world.asked.lock().unwrap().len(), asked);
        let called = world.called.lock().unwrap().clone();
        assert_eq!(*world.cancelled.lock().unwrap(), called);
        let kept = threads::read(&thread).unwrap();
        crate::runtime::conversation::check_complete(&kept).unwrap();
        let next = say(&harness, &options, &thread, "", Duration::from_secs(8)).await;
        next.expect("answered in time").unwrap();
    }
}

/// What a tool answers, an error too, is held to what's kept of an
/// answer, and says how much was left out.
#[tokio::test]
async fn a_tools_answer_is_held_to_its_most() {
    let (_, options, url) = world(Does::Floods).await;
    let harness = Harness::new(false);
    say(&harness, &options, "floods", &url, Duration::from_secs(20))
        .await
        .unwrap()
        .unwrap();
    let kept = threads::read("floods").unwrap();
    let answers: Vec<_> = kept.iter().flat_map(|m| &m.answers).collect();
    assert_eq!(answers.len(), 2);
    for answer in answers {
        assert!(answer.text.len() < 128 << 10, "{}", answer.text.len());
        assert!(
            answer.text.contains("more bytes cut"),
            "{}",
            &answer.text[..80]
        );
    }
}

/// Two tools of one name are offered once, and each by a name every
/// provider takes.
#[tokio::test]
async fn a_tools_name_is_offered_once() {
    let (world, options, url) = world(Does::Repeats).await;
    let harness = Harness::new(false);
    say(&harness, &options, "repeats", &url, Duration::from_secs(20))
        .await
        .unwrap()
        .unwrap();
    let asked = world.asked.lock().unwrap();
    let mut names: Vec<&str> = asked[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["function"]["name"].as_str().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["kit__a_b", "kit__big"]);
}

/// A server that starts and never lists its tools is left out, and the
/// message still answered.
#[tokio::test]
async fn a_server_that_never_lists_its_tools_is_left_out() {
    let (world, options, url) = world(Does::HangsListing).await;
    let mut harness = Harness::new(false);
    harness.start = Duration::from_millis(200);
    say(&harness, &options, "hangs", &url, Duration::from_secs(5))
        .await
        .expect("the turn waits on a tool server for ever")
        .unwrap();
    assert!(world.asked.lock().unwrap()[0].get("tools").is_none());
}

/// A turn that ends itself says why to whoever listens and in what's kept,
/// and the conversation goes on with the next message.
#[tokio::test]
async fn a_turn_that_ends_itself_says_why() {
    let most = super::super::defaults().rounds;
    for (does, asked, why) in [
        (
            Does::Cuts,
            2,
            link_model_contract::chat::TURN_CUT.to_string(),
        ),
        (Does::CallsForEver, most as usize, rounds_made(most)),
    ] {
        let (world, options, url) = world(does).await;
        let harness = Harness::new(false);
        let thread = format!("ends-{}", does as u8);
        let turn = say(&harness, &options, &thread, &url, Duration::from_secs(30));
        turn.await.expect("the turn never ended").unwrap();
        assert_eq!(world.asked.lock().unwrap().len(), asked);
        let kept = threads::read(&thread).unwrap();
        crate::runtime::conversation::check_complete(&kept).unwrap();
        assert_eq!(kept.last().unwrap().text, why);
    }
}

/// A tool left out for its size takes none of the room of the next.
#[tokio::test]
async fn a_tool_left_out_takes_no_room() {
    let (world, options, url) = world(Does::Crowds).await;
    let harness = Harness::new(false);
    let turn = say(&harness, &options, "crowds", &url, Duration::from_secs(20));
    turn.await.unwrap().unwrap();
    let asked = world.asked.lock().unwrap();
    let offered = asked[0]["tools"].as_array().unwrap();
    assert!(offered.len() < 24, "{} offered", offered.len());
    let small = offered
        .iter()
        .any(|t| t["function"]["name"] == "kit__small");
    assert!(small, "the small one was left out");
}

/// A server that closes its stream right after a whole call, its last line
/// unended, has the call made and is asked again. One that closes so after
/// words alone may have stopped midway, and says so.
#[tokio::test]
async fn a_stream_that_only_closes_has_its_call_made() {
    let (world, options, url) = world(Does::Closes).await;
    let harness = Harness::new(false);
    let turn = say(&harness, &options, "closes", &url, Duration::from_secs(20));
    turn.await.unwrap().unwrap();
    assert_eq!(*world.calls.lock().unwrap(), 1);
    let kept = threads::read("closes").unwrap();
    assert_eq!(kept.last().unwrap().text, "done");
}
