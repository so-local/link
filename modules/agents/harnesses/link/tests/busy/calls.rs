//! A tool call that runs past its spec's time, cancelled and told so,
//! and a cancel that names the call it cancels.

use super::*;
use std::time::Instant;

/// A call takes as long as its spec lets it, then is cancelled, and the
/// model told so.
#[tokio::test]
async fn a_call_takes_as_long_as_its_spec_says() {
    let (url, seen) = slow_tool(Duration::from_secs(30), ended()).await;
    let world = world(
        "timeout",
        "[tool.slow]\ntimeout = \"1s\"\n\n[connections]\nask_wait = \"1s\"\n",
        Duration::ZERO,
        Some(&url),
    )
    .await;
    let started = Instant::now();
    let (asked, _) = world.ask("Wait twice.").await.unwrap().unwrap();
    assert!(matches!(asked, Asked::Answered(_)));
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(*seen.lock().unwrap(), (2, 2));
    let events = world.events();
    let answers: Vec<&Event> = events.iter().filter(|e| e.role == event::TOOL).collect();
    assert_eq!(answers.len(), 2);
    for answer in answers {
        assert!(answer.failed);
        // Its own second and the second it may wait to be allowed.
        assert_eq!(
            answer.text,
            "It took longer than 2s, and was cancelled before it answered: its outcome is \
             unknown, so don't assume it did or didn't happen."
        );
    }
}

/// A call cancelled names its own request, even when its server ended
/// the session it was first sent in and it was sent again in a new one.
#[tokio::test]
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
async fn a_cancel_names_the_call_it_cancels() {
    // The calls that waited, by id, and the ids cancelled.
    type Seen = Arc<Mutex<(Vec<Value>, Vec<Value>, bool)>>;
    let seen: Seen = Arc::default();
    let app = Router::new()
        .route(
            "/mcp",
            post(
                |State(seen): State<Seen>, Json(message): Json<Value>| async move {
                    let id = message["id"].clone();
                    match message["method"].as_str().unwrap_or_default() {
                        "initialize" => {
                            let answer = json!({"jsonrpc": "2.0", "id": id,
                                "result": {"protocolVersion": "2025-06-18",
                                "capabilities": {"tools": {}},
                                "serverInfo": {"name": "slow", "version": "1"}}});
                            ([("mcp-session-id", "s1")], Json(answer)).into_response()
                        }
                        "tools/list" => Json(json!({"jsonrpc": "2.0", "id": id,
                            "result": {"tools": [{"name": "wait", "description": "Waits.",
                            "inputSchema": {"type": "object"}}]}}))
                        .into_response(),
                        "tools/call" => {
                            // The first call finds its session gone.
                            let gone = !std::mem::replace(&mut seen.lock().unwrap().2, true);
                            if gone {
                                return axum::http::StatusCode::NOT_FOUND.into_response();
                            }
                            seen.lock().unwrap().0.push(id);
                            tokio::time::sleep(Duration::from_secs(30)).await;
                            axum::http::StatusCode::ACCEPTED.into_response()
                        }
                        "notifications/cancelled" => {
                            let cancelled = message["params"]["requestId"].clone();
                            seen.lock().unwrap().1.push(cancelled);
                            axum::http::StatusCode::ACCEPTED.into_response()
                        }
                        _ => axum::http::StatusCode::ACCEPTED.into_response(),
                    }
                },
            )
            .delete(|| async { axum::http::StatusCode::OK }),
        )
        .with_state(seen.clone());
    let url = format!("http://127.0.0.1:{}/mcp", common::serve(app).await);
    let world = world(
        "cancel-ids",
        "[tool.slow]\ntimeout = \"1s\"\n\n[connections]\nask_wait = \"1s\"\n",
        Duration::ZERO,
        Some(&url),
    )
    .await;
    let (asked, _) = world.ask("Wait twice.").await.unwrap().unwrap();
    assert!(matches!(asked, Asked::Answered(_)));
    let (mut waited, mut cancelled, _) = seen.lock().unwrap().clone();
    let key = |v: &Value| v.as_u64();
    waited.sort_by_key(key);
    cancelled.sort_by_key(key);
    assert_eq!(waited.len(), 2, "{waited:?}");
    assert_eq!(cancelled, waited);
}

/// A turn that loses its lease as a tool works for it tells the tool, as
/// a stop does: nobody will take its answer.
#[tokio::test]
async fn a_lost_lease_cancels_its_calls() {
    let (url, seen) = slow_tool(Duration::from_secs(30), ended()).await;
    let own = "[turns]\nrenew = \"1s\"\nlapse = \"60s\"\n";
    let world = world("lost-lease", own, Duration::ZERO, Some(&url)).await;
    let asked = world.ask("Wait twice.");
    link_test_kit::eventually_async("both calls", Duration::from_secs(10), || {
        seen.lock().unwrap().0 == 2
    })
    .await;
    // Another process holds the conversation now.
    let folder = world.root.join("files/chats/telegram-42").join(TURN);
    let mut lease: Value = serde_json::from_slice(&std::fs::read(&folder).unwrap()).unwrap();
    lease["holder"] = "another".into();
    std::fs::write(&folder, lease.to_string()).unwrap();
    asked.await.unwrap().unwrap_err();
    link_test_kit::eventually_async("both cancelled", Duration::from_secs(5), || {
        seen.lock().unwrap().1 == 2
    })
    .await;
}
