//! Whose turn a large request waits for, on every route that takes one:
//! its own agent's, never another's.

use std::time::Duration;

use link_model_contract::route::ModelKey;
use link_sandbox_binding::Identity;
use link_sandbox_route::Unsaid;
use link_sandbox_route::pool::{Pool, WayOut};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

use super::hosted::room::{Room, TEST_ROOM};
use super::{hosted, local, usage};

/// Larger than the test's room lets by without a turn.
const LONG: usize = 2 << 20;
const PLACEHOLDER: &str = "sk-link-wire-x";

/// Each route a large request can take, and where it's asked.
const ROUTES: [(&str, &str); 3] = [
    ("hosted", "/_link/model/v1/responses"),
    ("a runtime's own", "/v1/chat/completions"),
    ("a runtime's action", "/_link/model/chat"),
];

/// Who asks in a test that doesn't say.
pub(super) static NOBODY: Identity = Identity {
    agent: String::new(),
    service: String::new(),
    owner: String::new(),
    teams: Vec::new(),
};

fn agent(name: &str) -> Identity {
    Identity {
        agent: name.into(),
        ..Identity::default()
    }
}

/// A runtime, or a provider, that answers every chat, however long.
async fn runtime() -> (u16, tokio::task::JoinHandle<()>) {
    let answer = || async { r#"{"choices":[{"message":{"content":"hello"}}]}"# };
    let read = move |_: axum::body::Bytes| answer();
    let app = axum::Router::new()
        .fallback(axum::routing::any(read))
        .layer(axum::extract::DefaultBodyLimit::disable());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let serving = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (port, serving)
}

/// `who`'s call for `path` carried on `wire`, its body to come.
async fn carried(who: Identity, path: &str, port: u16, wire: DuplexStream) -> anyhow::Result<()> {
    let head = format!(
        "POST {path} HTTP/1.1\r\nAuthorization: Bearer {PLACEHOLDER}\r\nContent-Length: {LONG}\r\n\r\n"
    );
    let (head, rest) = (head.as_bytes(), Vec::new());
    let counter = usage::Counter::new();
    if path != ROUTES[0].1 {
        return local::relay_request(Unsaid(wire), head, rest, port, &who, None, &counter).await;
    }
    let key = ModelKey {
        provider: "openai".into(),
        key: "sk-real-key".to_string().into(),
        placeholder: PLACEHOLDER.to_string().into(),
        ..ModelKey::default()
    };
    let whose = hosted::Whose(who.agent.clone());
    let (pool, way) = (Pool::new(), WayOut::new(&who, "direct"));
    let dial = |_| async move { Ok(tokio::net::TcpStream::connect(("127.0.0.1", port)).await?) };
    hosted::relay_built(
        Unsaid(wire),
        head,
        rest,
        None,
        &whose,
        &key,
        false,
        &pool,
        way,
        &counter,
        dial,
    )
    .await
}

/// A chat of `LONG` bytes, as `path` takes one.
fn chat(path: &str) -> Vec<u8> {
    let whole = |text: &str| {
        match path {
            "/_link/model/chat" => {
                serde_json::json!({"name": "m", "system": "", "answer": 9, "window": 9,
            "messages": [{"role": "user", "text": text}]})
            }
            "/v1/chat/completions" => {
                serde_json::json!({"model": "m", "messages": [{"role": "user", "content": text}]})
            }
            _ => serde_json::json!({"model": "m", "input": text}),
        }
        .to_string()
    };
    whole(&"x".repeat(LONG - whole("").len())).into_bytes()
}

/// What `who` is told of a large request sent whole.
async fn told(who: &str, path: &str, port: u16) -> String {
    let (mut program, wire) = tokio::io::duplex(1 << 16);
    let asking = async move {
        program.write_all(&chat(path)).await.unwrap();
        let mut told = String::new();
        program.read_to_string(&mut told).await.unwrap();
        told
    };
    let both = async { tokio::join!(carried(agent(who), path, port, wire), asking) };
    let within = tokio::time::timeout(Duration::from_secs(20), both);
    let (carried, told) = within
        .await
        .unwrap_or_else(|_| panic!("no answer to {who} on {path}"));
    // One turned away is told so, and is an error here.
    assert_eq!(carried.is_ok(), told.starts_with("HTTP/1.1 200 "), "{told}");
    told
}

/// An agent's large request is taken in once its last one has been,
/// whichever route each is on, so it never fills the bridge with bodies:
/// one that waits too long is told so with none of it kept. Another
/// agent's waits for neither, though both ask one runtime.
#[tokio::test]
async fn an_agents_large_requests_arrive_one_at_a_time() {
    let room = Room::new(4 * LONG, Duration::from_millis(50), 1 << 20);
    let room: &'static Room = Box::leak(Box::new(room));
    let (port, serving) = runtime().await;
    let mut wrong = Vec::new();
    TEST_ROOM
        .scope(room, async {
            for (name, path) in ROUTES {
                let (mut slow, wire) = tokio::io::duplex(1 << 16);
                let first = TEST_ROOM.scope(room, carried(agent("one"), path, port, wire));
                let first = tokio::spawn(first);
                let body = chat(path);
                let (most, last) = body.split_at(LONG - 2);
                // Taken in as far as its last bytes, which don't come yet.
                slow.write_all(most).await.unwrap();
                for (beside, path) in ROUTES {
                    if !told("one", path, port).await.starts_with("HTTP/1.1 503 ") {
                        wrong.push(format!("{beside} went beside {name}"));
                    }
                    if !told("two", path, port).await.starts_with("HTTP/1.1 200 ") {
                        wrong.push(format!("another agent's {beside} waited for {name}"));
                    }
                }
                slow.write_all(last).await.unwrap();
                let reading = async move { slow.read_to_end(&mut Vec::new()).await };
                let ended = async { tokio::join!(first, reading) };
                let ended = tokio::time::timeout(Duration::from_secs(20), ended).await;
                ended.expect("the first ends").0.unwrap().unwrap();
                let after = told("one", path, port).await;
                assert!(after.starts_with("HTTP/1.1 200 "), "{name} after: {after}");
            }
        })
        .await;
    serving.abort();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A large request whose body stops coming gives its turn up, long before
/// the most an action may take.
#[tokio::test(start_paused = true)]
async fn a_body_that_stops_coming_ends_on_every_route() {
    for (name, path) in ROUTES {
        let (port, serving) = runtime().await;
        let (_program, wire) = tokio::io::duplex(1 << 16);
        let began = tokio::time::Instant::now();
        carried(agent("one"), path, port, wire).await.unwrap_err();
        assert!(began.elapsed() < Duration::from_secs(150), "{name}");
        serving.abort();
    }
}
