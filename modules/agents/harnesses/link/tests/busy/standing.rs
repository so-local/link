//! Whose authority a call goes out with: that of the messages its answer
//! read, never of one that came while the answer was written.

use super::*;

/// An MCP server whose one tool is `wait`: the `_meta` of each call it
/// was asked.
async fn noting_tool() -> (String, Arc<Mutex<Vec<Value>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route(
            "/mcp",
            post(
                |State(seen): State<Arc<Mutex<Vec<Value>>>>, Json(message): Json<Value>| async move {
                    let result = match message["method"].as_str().unwrap_or_default() {
                        "initialize" => json!({"protocolVersion": "2025-06-18",
                            "capabilities": {"tools": {}},
                            "serverInfo": {"name": "slow", "version": "1"}}),
                        "tools/list" => json!({"tools": [{"name": "wait",
                            "description": "Waits.", "inputSchema": {"type": "object"}}]}),
                        "tools/call" => {
                            seen.lock().unwrap().push(message["params"]["_meta"].clone());
                            json!({"content": [{"type": "text", "text": "waited"}]})
                        }
                        _ => return axum::http::StatusCode::ACCEPTED.into_response(),
                    };
                    let answer = json!({"jsonrpc": "2.0", "id": message["id"], "result": result});
                    ([("mcp-session-id", "s1")], Json(answer)).into_response()
                },
            )
            .delete(|| async { axum::http::StatusCode::OK }),
        )
        .with_state(seen.clone());
    let port = common::serve(app).await;
    (format!("http://127.0.0.1:{port}/mcp"), seen)
}

fn member(text: &str) -> Event {
    Event {
        from: Some("member:telegram:7".into()),
        hops: 3,
        ..Event::user(text)
    }
}

/// A message that comes while the model answers another lends nothing
/// to the calls of that answer, which carry the first one's standing,
/// sender and hops. The next answer read both, and its calls stand as
/// the lesser, whichever came first.
#[tokio::test]
async fn a_call_stands_as_the_least_its_answer_read() {
    let member = || member("Remember this.");
    let owner = || Event::user("Lunch at noon.");
    let ours = |meta: &Value| {
        assert_eq!(meta["link.local/standing"], "owner", "{meta}");
        assert!(meta.get("link.local/from").is_none(), "{meta}");
        assert_eq!(meta["link.local/hops"], 0, "{meta}");
    };
    let theirs = |meta: &Value| {
        assert_eq!(meta["link.local/standing"], "member", "{meta}");
        assert_eq!(meta["link.local/from"], "member:telegram:7", "{meta}");
        assert_eq!(meta["link.local/hops"], 3, "{meta}");
    };
    // The owner's own calls off what was decided on without it: their
    // message is read first. Anyone else's joins them.
    let seen = steered("standing-first", member(), owner(), 2).await;
    seen.iter().for_each(theirs);
    let seen = steered("standing-last", owner(), member(), 4).await;
    seen[..2].iter().for_each(ours);
    seen[2..].iter().for_each(theirs);
    let seen = steered("standing-owner", owner(), owner(), 2).await;
    seen.iter().for_each(ours);
}

/// `event` sent to `world`'s conversation.
fn send(world: &World, event: Event) -> tokio::task::JoinHandle<anyhow::Result<Asked>> {
    let (harness, agent, thread) = (
        world.harness.clone(),
        world.agent.clone(),
        world.thread.clone(),
    );
    tokio::spawn(async move {
        let (pieces, mut received) = tokio::sync::mpsc::channel::<String>(64);
        let drained = tokio::spawn(async move { while received.recv().await.is_some() {} });
        let asked = harness.ask(&agent, &thread, event, pieces, None).await;
        drained.await?;
        asked
    })
}

/// The `_meta` of the `calls` made: two of the answer to `first`, where
/// they're made, and two after `second`, sent while it was written.
async fn steered(name: &str, first: Event, second: Event, calls: usize) -> Vec<Value> {
    let (url, seen) = noting_tool().await;
    let world = world(name, "", common::Hold::Until, Some(&url)).await;
    let first = send(&world, first);
    world.asked_times(1).await;
    let second = send(&world, second).await.unwrap().unwrap();
    assert_eq!(second, Asked::Steered);
    world.asked.stand_in.let_go();
    first.await.unwrap().unwrap();
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.len(), calls, "{seen:#?}");
    seen
}
