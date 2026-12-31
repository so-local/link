//! The local runtimes' route, against runtimes served here.

/// Where the tests that aren't about tokens count them.
static UNCOUNTED: crate::bridge::usage::Counter = crate::bridge::usage::Counter::new();
use super::*;
use crate::bridge::turns::NOBODY;
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;

#[test]
fn only_inference_passes() {
    for (method, target) in [
        ("POST", "/api/chat"),
        ("POST", "/api/generate"),
        ("POST", "/v1/chat/completions"),
        ("POST", "/v1/audio/transcriptions"),
        // Codex's, and Claude Code's, which asks with a query.
        ("POST", "/v1/responses"),
        ("POST", "/v1/messages?beta=true"),
        ("POST", "/api/chat?stream=true"),
    ] {
        assert!(allowed(method, target), "{method} {target}");
    }
    for (method, target) in [
        ("GET", "/api/tags"),
        ("GET", "/api/ps"),
        ("GET", "/api/version"),
        ("GET", "/health"),
        ("POST", "/api/pull"),
        ("POST", "/api/push"),
        ("POST", "/api/create"),
        ("DELETE", "/api/delete"),
        ("POST", "/api/copy"),
        ("POST", "/api/blobs/sha256:x"),
        ("GET", "/api/chat"),
        // A runtime's saved answers, and what else is under them.
        ("GET", "/v1/responses/resp_1"),
        ("DELETE", "/v1/responses/resp_1"),
        ("POST", "/v1/responses/resp_1/cancel"),
        ("GET", "/v1/messages"),
        ("POST", "/v1/messages/batches"),
        ("POST", "/api/%70ull"),
        ("POST", "/api/chat/../pull"),
        ("POST", "//api/chat"),
        ("GET", "/v1/models/../../api/pull"),
        ("GET", "/v1/models/"),
        // Each runtime's own details of a model: Link's
        // `/_link/model/show` answers them, in one shape.
        ("POST", "/api/show"),
        ("GET", "/props"),
        ("GET", "/api/v0/models/qwen3-8b"),
        ("GET", "/v1/models/qwen3:8b"),
        ("GET", "/v1/models/library/llama3"),
        ("GET", "/_link/model/show?name=a"),
        // Answered by the bridge, never relayed.
        ("GET", "/v1/models"),
        ("POST", "/API/SHOW"),
        ("POST", "/api/%73how"),
        ("POST", "/api//show"),
        ("POST", "/api/show/"),
        ("GET", "/PROPS"),
        ("POST", "/props"),
        ("HEAD", "/props"),
        ("GET", "/props/x"),
        ("GET", "/props/../api/pull"),
        ("GET", "/api/v0/models/"),
        ("GET", "/api/v0/models/../../api/pull"),
        ("GET", "/api/v0/models/%2e%2e/x"),
        ("GET", "/api/v0/models/a/b"),
        ("GET", "/api/v0/models/a//b"),
        ("POST", "/api/v0/models/x"),
    ] {
        assert!(!allowed(method, target), "{method} {target}");
    }
}

#[test]
fn the_verb_names_the_port_and_keeps_the_path() {
    let (port, head) = unprefixed(
        b"POST /_link/here/11434/api/chat?x=1 HTTP/1.1\r\nHost: 127.0.0.1:40781\r\n\
          Content-Length: 2\r\n\r\n",
    )
    .unwrap();
    assert_eq!(port, 11434);
    assert_eq!(
        String::from_utf8(head).unwrap(),
        "POST /api/chat?x=1 HTTP/1.1\r\nHost: 127.0.0.1:11434\r\nContent-Length: 2\r\n\r\n"
    );
    let (_, head) = unprefixed(b"GET /_link/here/11434 HTTP/1.1\r\n\r\n").unwrap();
    assert!(head.starts_with(b"GET / HTTP/1.1\r\n"));
    for bad in [
        &b"GET /_link/here/x/api/tags HTTP/1.1\r\n\r\n"[..],
        b"GET /_link/here//api/tags HTTP/1.1\r\n\r\n",
        b"GET /_link/here/99999/api/tags HTTP/1.1\r\n\r\n",
    ] {
        assert!(unprefixed(bad).is_err(), "{}", String::from_utf8_lossy(bad));
    }
}

#[test]
fn a_request_is_one_request_on_its_connection() {
    let head = rewrite(
        b"POST /api/chat HTTP/1.1\r\nHost: localhost:11434\r\nConnection: keep-alive\r\n\
          Accept-Encoding: gzip\r\nContent-Length: 2\r\n\r\n",
    )
    .unwrap();
    assert_eq!(
        head,
        "POST /api/chat HTTP/1.1\r\nHost: localhost:11434\r\nContent-Length: 2\r\n\
         Accept-Encoding: identity\r\nConnection: close\r\n\r\n"
    );
    for bad in [
        &b"GET / HTTP/1.1\r\nUpgrade: websocket\r\n\r\n"[..],
        b"POST /api/chat HTTP/1.1\r\nContent-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n",
        b"POST /api/chat HTTP/1.1\r\nTransfer-Encoding: gzip, chunked\r\n\r\n",
        b"PRI * HTTP/2.0\r\n\r\n",
        b"POST /api/pull HTTP/1.1\r\n\r\n",
        b"POST /api/chat HTTP/1.1 extra\r\n\r\n",
        // A second request hidden where a server that ends a line at
        // a bare \n would read it, and headers hidden the same way.
        b"POST /api/chat HTTP/1.1\r\nX: a\n\nPOST /api/pull HTTP/1.1\r\n\r\n",
        b"POST /api/chat HTTP/1.1\r\nX: a\nConnection: keep-alive\r\n\r\n",
        b"POST /api/chat HTTP/1.1\r\nX: a\rTransfer-Encoding: chunked\r\n\r\n",
        b"POST /api/chat HTTP/1.1\r\nX: a\r\n Transfer-Encoding: chunked\r\n\r\n",
        b"POST /api/chat HTTP/1.1\r\nContent-Length: 0\r\nContent-Length: 9\r\n\r\n",
    ] {
        assert!(rewrite(bad).is_err(), "{}", String::from_utf8_lossy(bad));
    }
}

/// A runtime that answers every request with its own request line,
/// and counts them.
async fn runtime() -> (u16, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = seen.clone();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let log = log.clone();
            tokio::spawn(async move {
                let (head, _) = read_head(&mut s).await.unwrap();
                let line = String::from_utf8_lossy(&head)
                    .lines()
                    .next()
                    .unwrap()
                    .to_string();
                log.lock().unwrap().push(line.clone());
                let body = format!("saw {line}");
                let _ = s
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await;
            });
        }
    });
    (port, seen)
}

async fn ask(port: u16, request: &str) -> String {
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    tokio::spawn(relay(
        link_sandbox_route::Unsaid(server),
        port,
        &NOBODY,
        None,
        &UNCOUNTED,
    ));
    client.write_all(request.as_bytes()).await.unwrap();
    let mut got = String::new();
    tokio::time::timeout(
        std::time::Duration::from_secs(5),
        client.read_to_string(&mut got),
    )
    .await
    .unwrap()
    .unwrap();
    got
}

/// A program is told its runtime isn't there in fixed words. How the
/// connection failed is the caller's to log.
#[tokio::test]
async fn a_runtime_unreached_is_told_in_fixed_words() {
    // Held from other tests and bound by nothing: a Mac leaves a call to a
    // port bound and not listened on to time out, where Linux refuses it.
    let held = link_test_kit::HeldNumber::port();
    let port = held.port_number();
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    client
        .write_all(b"POST /v1/chat/completions HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}")
        .await
        .unwrap();
    let relayed = relay(
        link_sandbox_route::Unsaid(server),
        port,
        &NOBODY,
        None,
        &UNCOUNTED,
    );
    let relayed = tokio::time::timeout(std::time::Duration::from_secs(20), relayed);
    let err = relayed.await.expect("the request never ended").unwrap_err();
    let mut told = String::new();
    client.read_to_string(&mut told).await.unwrap();
    let body = told.split_once("\r\n\r\n").unwrap().1;
    let fixed =
        format!("Link's sandbox: couldn't reach the model on port {port}: is its server running?");
    assert_eq!(body.trim_end(), fixed);
    assert!(format!("{err:#}").contains("refused"), "{err:#}");
}

/// Everything a runtime is sent on the connection `sent` comes by, up
/// to its end, `later` sent once the runtime has answered.
async fn reaching(sent: &[u8], later: &[u8]) -> Vec<u8> {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let runtime = async {
        let (mut s, _) = listener.accept().await.unwrap();
        let (mut got, rest) = read_head(&mut s).await.unwrap();
        got.extend_from_slice(&rest);
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
            .await
            .unwrap();
        s.read_to_end(&mut got).await.unwrap();
        got
    };
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    let relayed = relay(
        link_sandbox_route::Unsaid(server),
        port,
        &NOBODY,
        None,
        &UNCOUNTED,
    );
    let asking = async {
        client.write_all(sent).await.unwrap();
        let mut answer = Vec::new();
        while !answer.ends_with(b"ok") {
            assert!(client.read_buf(&mut answer).await.unwrap() > 0);
        }
        client.write_all(later).await.unwrap();
        drop(client);
    };
    let all = async { tokio::join!(runtime, relayed, asking) };
    let (got, relayed, ()) = tokio::time::timeout(std::time::Duration::from_secs(20), all)
        .await
        .expect("the request never ended");
    relayed.unwrap();
    got
}

/// Only the request that was checked reaches the runtime: what follows
/// its body, sent with it or after its answer, never does, however the
/// body's end is told.
#[tokio::test]
async fn nothing_after_the_request_reaches_the_runtime() {
    let next = b"POST /api/pull HTTP/1.1\r\nContent-Length: 0\r\n\r\n";
    let large = vec![b'x'; MAX_WHOLE + 100_000];
    let chunks = b"3\r\n{\"a\r\n4;of=mine\r\n\":1}\r\n0\r\nX-Said: after\r\n\r\n";
    for (what, framing, body, reaches) in [
        ("none", String::new(), &b""[..], &b""[..]),
        ("a length", "Content-Length: 2\r\n".into(), b"{}", b"{}"),
        (
            "a large body",
            format!("Content-Length: {}\r\n", large.len()),
            &large,
            &large,
        ),
        (
            "chunks",
            "Transfer-Encoding: chunked\r\n".into(),
            chunks,
            b"3\r\n{\"a\r\n4\r\n\":1}\r\n0\r\n\r\n",
        ),
    ] {
        let mut sent = format!("POST /api/chat HTTP/1.1\r\n{framing}\r\n").into_bytes();
        sent.extend_from_slice(body);
        sent.extend_from_slice(next);
        let got = reaching(&sent, next).await;
        let end = got.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        assert!(
            got[end..] == *reaches,
            "{what}: {} bytes, ending {:?}",
            got.len() - end,
            String::from_utf8_lossy(&got[got.len().saturating_sub(80)..])
        );
    }
}

/// A length only some servers read is refused, never passed on for the
/// runtime to read its own way.
#[test]
fn a_length_is_digits_alone() {
    for bad in ["+5", "5, 5", "0x5", "", "-1", "99999999999999999999999"] {
        let head = format!("POST /api/chat HTTP/1.1\r\nContent-Length: {bad}\r\n\r\n");
        assert!(rewrite(head.as_bytes()).is_err(), "{bad}");
    }
}

/// A runtime that never answers holds no connection past the idle
/// time.
#[tokio::test]
async fn a_silent_runtime_ends_when_idle() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (s, _) = listener.accept().await.unwrap();
        std::future::pending::<()>().await;
        drop(s);
    });
    let (_client, server) = tokio::io::duplex(64 * 1024);
    let idle = std::time::Duration::from_millis(300);
    let relayed = link_sandbox_route::io::TEST_IDLE.scope(
        idle,
        relay_request(
            link_sandbox_route::Unsaid(server),
            b"POST /api/chat HTTP/1.1\r\n\r\n",
            Vec::new(),
            port,
            &NOBODY,
            None,
            &UNCOUNTED,
        ),
    );
    let ended = tokio::time::timeout(std::time::Duration::from_secs(5), relayed)
        .await
        .expect("a silent runtime held the connection open");
    assert!(format!("{:#}", ended.unwrap_err()).contains("nothing crossed"));
}

/// The runtime answers as if its connection stays open (no
/// `Connection` header, or `keep-alive`), but closes it after the
/// one request the proxy sends: the client is told so, every head
/// through an interim one, the body as it was, however it's split.
#[test]
fn an_answer_says_its_connection_closes() {
    let answer: &[u8] = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\
        Connection: keep-alive\r\nKeep-Alive: timeout=5\r\n\r\nok";
    let want: &[u8] = b"HTTP/1.1 100 Continue\r\nConnection: close\r\n\r\nHTTP/1.1 200 OK\r\n\
        Content-Length: 2\r\nConnection: close\r\n\r\nok";
    for split in 1..answer.len() {
        let mut closing = Closing::new((), None);
        for piece in answer.chunks(split) {
            closing.take(piece);
        }
        assert_eq!(
            String::from_utf8_lossy(&closing.out),
            String::from_utf8_lossy(want),
            "in pieces of {split}"
        );
    }
}

#[tokio::test]
async fn chat_reaches_the_runtime_and_pull_never_does() {
    let (port, seen) = runtime().await;
    let chat = ask(
        port,
        "POST /api/chat HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}",
    )
    .await;
    assert!(chat.starts_with("HTTP/1.1 200"), "{chat}");
    assert!(chat.contains("\r\nConnection: close\r\n\r\n"), "{chat}");
    assert!(chat.ends_with("saw POST /api/chat HTTP/1.1"), "{chat}");
    let pull = ask(
        port,
        "POST /api/pull HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}",
    )
    .await;
    assert!(pull.starts_with("HTTP/1.1 403"), "{pull}");
    assert!(pull.contains("isn't inference"), "{pull}");
    assert_eq!(*seen.lock().unwrap(), ["POST /api/chat HTTP/1.1"]);

    // No model there: the client is told, not left with a closed
    // connection.
    let free = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let none = free.local_addr().unwrap().port();
    drop(free);
    let gone = ask(
        none,
        "POST /api/chat HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}",
    )
    .await;
    assert!(gone.starts_with("HTTP/1.1 502"), "{gone}");
    assert!(gone.contains(&format!("port {none}")), "{gone}");
}

/// A model's request to a runtime here is taken part by part as it
/// goes; one that isn't JSON is relayed as it is, taking nothing.
#[tokio::test]
async fn a_models_request_is_taken_part_by_part() {
    static TAKING: crate::bridge::usage::Counter = crate::bridge::usage::Counter::new();
    let (port, _) = runtime().await;
    let body = r#"{"model":"qwen3:8b","messages":[{"role":"user","content":"hi"}]}"#;
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    tokio::spawn(relay(
        link_sandbox_route::Unsaid(server),
        port,
        &NOBODY,
        None,
        &TAKING,
    ));
    let request = format!(
        "POST /api/chat HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    client.write_all(request.as_bytes()).await.unwrap();
    let mut got = String::new();
    client.read_to_string(&mut got).await.unwrap();
    assert!(got.starts_with("HTTP/1.1 200"), "{got}");
    let asked = TAKING.take_asked().expect("taken");
    assert_eq!(asked.model.as_deref(), Some("qwen3:8b"));
    let paths: Vec<&str> = asked.parts.iter().map(|p| p.path.as_str()).collect();
    assert_eq!(paths, ["conversation/user"]);
    let plain = ask(
        port,
        "POST /api/chat HTTP/1.1\r\nContent-Length: 3\r\n\r\na=b",
    )
    .await;
    assert!(plain.starts_with("HTTP/1.1 200"), "{plain}");
    assert!(UNCOUNTED.take_asked().is_none());
}

/// A runtime that answers with the body it was sent.
async fn echo() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let (head, mut body) = read_head(&mut stream).await.unwrap();
            let length = RequestHead::parse(&head).unwrap().length().unwrap() as usize;
            while body.len() < length {
                stream.read_buf(&mut body).await.unwrap();
            }
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
            stream.write_all(head.as_bytes()).await.unwrap();
            stream.write_all(&body).await.unwrap();
        }
    });
    port
}

/// Codex's Responses request and Claude Code's Messages request reach the
/// runtime with the program's own tools, and none that the runtime would
/// run itself, reaching past the sandbox for the program.
#[tokio::test]
async fn an_agents_own_tools_reach_the_runtime_and_the_runtimes_never_do() {
    let port = echo().await;
    let post = |path: &str, body: Value| {
        let body = body.to_string();
        format!(
            "POST {path} HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    };
    let sent = |got: String| -> Value {
        let (head, body) = got.split_once("\r\n\r\n").unwrap();
        assert!(head.starts_with("HTTP/1.1 200"), "{got}");
        serde_json::from_str(body).unwrap()
    };
    let responses = json!({
        "model": "qwen3:8b", "input": "hi", "stream": true,
        "tools": [
            {"type": "function", "name": "read", "parameters": {"type": "object"}},
            {"type": "web_search"},
            {"type": "mcp", "server_label": "x", "server_url": "https://x.example/mcp"},
        ],
    });
    let got = sent(ask(port, &post("/v1/responses", responses)).await);
    assert_eq!(got["model"], "qwen3:8b");
    assert_eq!(got["stream"], true);
    assert_eq!(got["tools"].as_array().unwrap().len(), 1, "{got}");
    assert_eq!(got["tools"][0]["name"], "read");
    let messages = json!({
        "model": "qwen3:8b", "max_tokens": 9,
        "messages": [{"role": "user", "content": "hi"}],
        "tools": [
            {"name": "read", "input_schema": {"type": "object"}},
            {"type": "web_search_20260209", "name": "web_search"},
        ],
        "mcp_servers": [{"type": "url", "url": "https://x.example/mcp", "name": "x"}],
    });
    let got = sent(ask(port, &post("/v1/messages?beta=true", messages)).await);
    assert_eq!(got["messages"][0]["content"], "hi");
    assert_eq!(got["tools"].as_array().unwrap().len(), 1, "{got}");
    assert_eq!(got["tools"][0]["name"], "read");
    assert!(got.get("mcp_servers").is_none(), "{got}");
}

/// A runtime with no such API is said to have none, with what does work,
/// whichever way it ends its answer. One that has the API and not the
/// model says so in its own words, as does any other path.
#[tokio::test]
async fn a_runtime_without_the_api_is_said_to_have_none() {
    let answers = |head: &'static str, body: &'static str| async move {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let mut kept = Vec::new();
            while let Ok((mut stream, _)) = listener.accept().await {
                read_head(&mut stream).await.unwrap();
                let answer = format!("HTTP/1.1 {head}\r\n\r\n{body}");
                stream.write_all(answer.as_bytes()).await.unwrap();
                // Never closed where its answer says its own end.
                if head.contains(':') {
                    kept.push(stream);
                }
            }
        });
        port
    };
    let post = |path: &str| format!("POST {path} HTTP/1.1\r\nContent-Length: 2\r\n\r\n{{}}");
    for (head, body) in [
        ("404 Not Found\r\nContent-Length: 18", "404 page not found"),
        (
            "404 Not Found\r\nTransfer-Encoding: chunked",
            "16\r\n{\"detail\":\"Not Found\"}\r\n0\r\n\r\n",
        ),
        ("405 Method Not Allowed", "no"),
        ("501 Not Implemented\r\nContent-Length: 0", ""),
    ] {
        let port = answers(head, body).await;
        for path in ["/v1/responses", "/v1/messages"] {
            let got = ask(port, &post(path)).await;
            assert!(got.starts_with("HTTP/1.1 404"), "{head}: {got}");
            assert!(got.contains(&format!("has no {path}")), "{head}: {got}");
            assert!(got.contains("lnk agent harness set link"), "{head}: {got}");
        }
        // Passed on until it closes.
        if !head.contains(':') {
            let chat = ask(port, &post("/v1/chat/completions")).await;
            assert!(chat.starts_with("HTTP/1.1 405"), "{head}: {chat}");
        }
    }
    let missing = "{\"error\":{\"message\":\"model 'x' not found\"}}";
    let port = answers("404 Not Found", missing).await;
    let got = ask(port, &post("/v1/responses")).await;
    assert!(got.contains(missing), "{got}");
}

/// One whose tools can't be read doesn't reach the runtime: not JSON, or
/// sent in chunks.
#[tokio::test]
async fn an_agents_request_that_cant_be_read_is_refused() {
    let (port, seen) = runtime().await;
    for path in ["/v1/responses", "/v1/messages"] {
        for rest in [
            "Content-Length: 3\r\n\r\na=b",
            "Transfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n",
        ] {
            let got = ask(port, &format!("POST {path} HTTP/1.1\r\n{rest}")).await;
            assert!(got.starts_with("HTTP/1.1 403"), "{path}: {got}");
        }
    }
    assert!(seen.lock().unwrap().is_empty());
}

/// A model's details are answered by the route in Link's shape, the
/// runtime's own answer never relayed; one it can't map, refused.
#[tokio::test]
async fn a_models_details_are_links_never_the_runtimes() {
    use axum::{Json, Router, routing::post};
    let app = Router::new().route(
        "/api/show",
        post(|| async {
            Json(serde_json::json!({"modelfile": "FROM /home/sam/x.gguf",
                "details": {"family": "llama"}}))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let shown = async |port: u16, target: &str| {
        let (mut client, server) = tokio::io::duplex(64 * 1024);
        let head = format!("GET {target} HTTP/1.1\r\n\r\n");
        let relayed = relay_request(
            link_sandbox_route::Unsaid(server),
            head.as_bytes(),
            Vec::new(),
            port,
            &NOBODY,
            None,
            &UNCOUNTED,
        );
        let _ = relayed.await;
        let mut answer = String::new();
        tokio::io::AsyncReadExt::read_to_string(&mut client, &mut answer)
            .await
            .unwrap();
        answer
    };
    let answer = shown(port, "/_link/model/show?name=llama3:8b").await;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(
        answer.ends_with(
            r#"{"name":"llama3:8b","family":"llama","endpoint":{"ready":false,"loaded":[]}}"#
        ),
        "{answer}"
    );
    assert!(!answer.contains("/home/sam"), "{answer}");
    // Ollama's own route, asked from the sandbox: refused.
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    let refused = relay_request(
        link_sandbox_route::Unsaid(server),
        b"POST /api/show HTTP/1.1\r\nContent-Length: 0\r\n\r\n",
        Vec::new(),
        port,
        &NOBODY,
        None,
        &UNCOUNTED,
    )
    .await;
    assert!(refused.is_err());
    let mut answer = String::new();
    tokio::io::AsyncReadExt::read_to_string(&mut client, &mut answer)
        .await
        .unwrap();
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    // A runtime that says nothing Link reads of it: refused.
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let quiet = silent.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(silent, Router::new()).await.unwrap() });
    let answer = shown(quiet, "/_link/model/show?name=other/model").await;
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
}

/// A runtime's route is held to its agent's list of models: one off it is
/// refused before the runtime hears of it, one on it is sent as it was
/// read, and one that names none is for the agent's own.
#[tokio::test]
async fn a_runtime_is_asked_only_for_the_models_listed() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let echo = |body: String| async move { body };
    let app = axum::Router::new().fallback(axum::routing::any(echo));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let only = ["mine".to_string(), "small:latest".to_string()];
    let told = async |path: &str, framing: &str, body: &str| {
        let (mut client, server) = tokio::io::duplex(64 * 1024);
        let head = format!("POST {path} HTTP/1.1\r\n{framing}\r\n\r\n");
        let (head, rest) = (head.as_bytes(), body.as_bytes().to_vec());
        let server = link_sandbox_route::Unsaid(server);
        let relayed = relay_request(server, head, rest, port, &NOBODY, Some(&only), &UNCOUNTED);
        let asking = async move {
            client.write_all(b"").await.unwrap();
            let mut told = String::new();
            client.read_to_string(&mut told).await.unwrap();
            told
        };
        tokio::join!(relayed, asking).1
    };
    for path in ["/v1/chat/completions", "/api/chat", "/v1/embeddings"] {
        for (body, named) in [
            (r#"{"model": "mine"}"#, Some("mine")),
            (r#"{"model":   "small"}"#, Some("small")),
            (r#"{"stream": false}"#, Some("mine")),
            (r#"{"model": "dear", "model": "mine"}"#, Some("mine")),
            (r#"{"model": "dear"}"#, None),
            (r#"{"model": "mine", "MODEL": "dear"}"#, None),
            ("not JSON", None),
        ] {
            let length = format!("Content-Length: {}", body.len());
            let told = told(path, &length, body).await;
            let Some(named) = named else {
                assert!(told.starts_with("HTTP/1.1 403 "), "{path} {body}: {told}");
                continue;
            };
            assert!(told.starts_with("HTTP/1.1 200 "), "{path} {body}: {told}");
            let heard = told.split_once("\r\n\r\n").unwrap().1;
            let heard: serde_json::Value = serde_json::from_str(heard).unwrap();
            assert_eq!(heard["model"], named, "{path} {body}");
        }
    }
    let chunked = told("/api/chat", "Transfer-Encoding: chunked", "").await;
    assert!(chunked.starts_with("HTTP/1.1 403 "), "{chunked}");
    assert!(chunked.contains("says its length"), "{chunked}");
}

/// How long an answer that's due may take.
const ANSWERED: std::time::Duration = std::time::Duration::from_secs(10);

/// A voice note is a form: under a list it's held by the model it names, as
/// a request in JSON is.
#[tokio::test]
async fn a_voice_note_is_held_to_the_models_listed() {
    let (port, seen) = runtime().await;
    let only = ["mine".to_string(), "whisper".to_string()];
    for (model, status) in [("whisper", "200"), ("dear", "403")] {
        let form = format!(
            "--b1\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n{model}\r\n\
             --b1\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.ogg\"\r\n\r\n\
             OggS\r\n--b1--\r\n"
        );
        let head = format!(
            "POST /v1/audio/transcriptions HTTP/1.1\r\n\
             Content-Type: multipart/form-data; boundary=b1\r\nContent-Length: {}\r\n\r\n",
            form.len()
        );
        let (mut client, server) = tokio::io::duplex(64 * 1024);
        let answered = async move {
            let mut got = String::new();
            client.read_to_string(&mut got).await.unwrap();
            got
        };
        let stream = link_sandbox_route::Unsaid(server);
        let relayed = relay_request(
            stream,
            head.as_bytes(),
            form.into_bytes(),
            port,
            &NOBODY,
            Some(&only),
            &UNCOUNTED,
        );
        let both = async { tokio::join!(relayed, answered).1 };
        let got = tokio::time::timeout(ANSWERED, both)
            .await
            .expect("no answer");
        assert!(
            got.starts_with(&format!("HTTP/1.1 {status}")),
            "{model}: {got}"
        );
    }
    assert_eq!(
        *seen.lock().unwrap(),
        ["POST /v1/audio/transcriptions HTTP/1.1"]
    );
}

/// A body that stops coming is answered with why, never only closed on.
#[tokio::test]
async fn a_body_cut_short_is_said_so() {
    let (port, seen) = runtime().await;
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    let relayed = relay_request(
        link_sandbox_route::Unsaid(server),
        b"POST /api/chat HTTP/1.1\r\nContent-Length: 9\r\n\r\n",
        b"{}".to_vec(),
        port,
        &NOBODY,
        None,
        &UNCOUNTED,
    );
    let answered = async move {
        client.shutdown().await.unwrap();
        let mut got = String::new();
        client.read_to_string(&mut got).await.unwrap();
        got
    };
    let both = async { tokio::join!(relayed, answered).1 };
    let got = tokio::time::timeout(ANSWERED, both)
        .await
        .expect("no answer");
    assert!(got.contains("didn't arrive whole"), "{got}");
    assert!(seen.lock().unwrap().is_empty());
}
