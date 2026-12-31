mod counted;
mod data_rule;
mod left_out;
mod refused;

use super::*;
use axum::{
    Json, Router,
    routing::{get, post},
};
use link_sandbox_route::Unsaid;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

async fn runtime() -> (u16, tokio::task::JoinHandle<()>, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let app=Router::new()
        .route("/v1/models",get(||async{Json(json!({"data":[{"id":"qwen3:8b","root":"/home/alice/secret.gguf"},{"id":"/home/alice/secret.gguf"},{"id":"another"}]}))}))
        .route("/api/ps",get(||async{Json(json!({"models":[{"name":"qwen3:8b","path":"/home/alice/secret.gguf"}]}))}))
        .route("/api/show",post(||async{Json(json!({"details":{"family":"qwen3"},"modelfile":"/home/alice/secret.gguf"}))}))
        .route("/v1/chat/completions",post(move|Json(body):Json<Value>|{counted.fetch_add(1,Ordering::SeqCst);async move {
            assert_eq!(body["model"],"qwen3:8b");
            Json(json!({"model":"/home/alice/private.gguf","choices":[{"message":{"content":"hello","tool_calls":[{"id":"c1","function":{"name":"file__read","arguments":"{\"file_path\":\"a\"}"}}]}}],"usage":{"prompt_tokens":12,"completion_tokens":3}}))
        }}))
        .route("/v1/embeddings",post(||async{Json(json!({"data":[{"embedding":[0.5,1.0]}],"host":"/home/alice"}))}))
        .route("/tokenize",post(||async{Json(json!({"tokens":[1,2,3],"host":"/home/alice"}))}));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (port, task, calls)
}
pub(super) fn agent_one() -> Identity {
    Identity {
        agent: "agent-one".into(),
        service: "s1s2s3s4s5s6".into(),
        ..Identity::default()
    }
}
fn grant(port: u16) -> Api {
    Api {
        transcribe: None,
        window: None,
        answer: None,
        backend: Backend::Local { port },
        name: "qwen3:8b".into(),
        allow: Some(vec!["qwen3:8b".into()]),
        fallback: false,
    }
}
async fn ask(grant: &Api, method: &str, action: &str, body: Value, settings: &Path) -> String {
    let (mut client, server) = tokio::io::duplex(1024);
    let body = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(&body).unwrap()
    };
    let head = format!(
        "{method} /_link/model/{action} HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let who = agent_one();
    let serving = serve(
        Unsaid(server),
        head.as_bytes(),
        body,
        grant,
        settings,
        &who,
        "direct",
    );
    let reading = async {
        let mut bytes = Vec::new();
        client.read_to_end(&mut bytes).await.unwrap();
        String::from_utf8(bytes).unwrap()
    };
    let (_, answer) = tokio::join!(serving, reading);
    answer
}
fn body(answer: &str) -> Value {
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    serde_json::from_str(answer.split_once("\r\n\r\n").unwrap().1).unwrap()
}

#[tokio::test]
async fn namespace_actions_project_only_their_own_answer_types() {
    let (port, task, _) = runtime().await;
    let grant = grant(port);
    let dir = link_test_kit::TempDir::new("typed-model");
    assert_eq!(
        body(&ask(&grant, "GET", "list", Value::Null, &dir).await),
        json!(["qwen3:8b"])
    );
    assert_eq!(
        body(&ask(&grant, "GET", "show", Value::Null, &dir).await)["endpoint"],
        json!({"ready":true,"loaded":["qwen3:8b"]})
    );
    assert_eq!(
        body(&ask(&grant, "POST", "embed", json!({"texts":["hello"]}), &dir).await),
        json!({"vectors":[[0.5,1.0]]})
    );
    assert_eq!(
        body(&ask(&grant, "POST", "count", json!({"text":"hello"}), &dir).await),
        json!({"tokens":3})
    );
    let chat=ask(&grant,"POST","chat",json!({"system":"system","messages":[{"role":"user","text":"hello","calls":[],"answers":[],"thinking":[],"parts":[]}],"answer":512,"window":8192}),&dir).await;
    assert!(chat.starts_with("HTTP/1.1 200"), "{chat}");
    let events: Vec<chat::Stream> = chat
        .split_once("\r\n\r\n")
        .unwrap()
        .1
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let chat::Stream::Answer { answer } = events.last().unwrap() else {
        panic!("no completed answer")
    };
    assert_eq!(answer.text, "hello");
    assert_eq!(answer.calls[0].name, "file__read");
    assert_eq!(answer.tokens.uncached, Some(12));
    // The embeddings above gave no usage, so they're a gap beside the chat.
    assert_eq!(
        body(&ask(&grant, "GET", "usage", Value::Null, &dir).await),
        json!({"requests":2,"unmetered":1,"tokens":{"uncached":12,"cache_read":0,"output":3}})
    );
    assert!(!chat.contains("alice"));
    task.abort();
}
#[tokio::test]
async fn each_chat_call_is_kept_part_by_part() {
    let (port, task, _) = runtime().await;
    let grant = grant(port);
    let dir = link_test_kit::TempDir::new("model-context");
    let message =
        json!({"role":"user","text":"hello","calls":[],"answers":[],"thinking":[],"parts":[]});
    let tool = json!({"name":"file__read","description":"Reads a file","schema":{"type":"object"}});
    let asked = json!({"system":"Be brief.","messages":[message],"tools":[tool],"answer":512,"window":8192,"chat":"main"});
    let chat = ask(&grant, "POST", "chat", asked, &dir).await;
    assert!(chat.starts_with("HTTP/1.1 200"), "{chat}");
    // Without a name, a chat is its opening message's.
    let unnamed = json!({"system":"Be brief.","messages":[message],"answer":512,"window":8192});
    let chat = ask(&grant, "POST", "chat", unnamed, &dir).await;
    assert!(chat.starts_with("HTTP/1.1 200"), "{chat}");

    let context: api::Context = serde_json::from_value(body(
        &ask(&grant, "POST", "context", json!({"chat":"main"}), &dir).await,
    ))
    .unwrap();
    assert_eq!(context.chats.len(), 2);
    let report = context.chat.expect("main's report");
    assert_eq!(report.chat, "main");
    assert_eq!(report.latest.window, Some(8192));
    let paths: Vec<&str> = report
        .latest
        .parts
        .iter()
        .map(|s| s.path.as_str())
        .collect();
    assert_eq!(
        paths,
        ["tools/file__read", "instructions", "conversation/user"]
    );
    let tokens: u64 = report.latest.parts.iter().map(|s| s.tokens).sum();
    assert_eq!(tokens, 12, "the measured prompt, split");
    assert!(
        report
            .latest
            .parts
            .iter()
            .all(|s| s.how == link_model_contract::context::How::Apportioned)
    );

    // The latest chat without a body; no words of the prompt in it.
    let latest = ask(&grant, "POST", "context", Value::Null, &dir).await;
    let latest: api::Context = serde_json::from_value(body(&latest)).unwrap();
    assert!(latest.chat.expect("latest").chat.starts_with("opening-"));
    let kept = std::fs::read_dir(super::super::context::dir(&dir, "agent-one").unwrap()).unwrap();
    for file in kept.filter_map(Result::ok) {
        let text = std::fs::read_to_string(file.path()).unwrap();
        assert!(
            !text.contains("Be brief") && !text.contains("hello"),
            "{text}"
        );
    }
    task.abort();
}
#[tokio::test]
async fn a_composed_system_prompt_is_counted_by_its_spans() {
    let (port, task, _) = runtime().await;
    let grant = grant(port);
    let dir = link_test_kit::TempDir::new("model-spans");
    let system = "You are Scout.\n\nYour notes: the harbour opens at six.";
    let message =
        json!({"role":"user","text":"hello","calls":[],"answers":[],"thinking":[],"parts":[]});
    let asked = json!({
        "system": system, "messages": [message], "answer": 512, "window": 8192, "chat": "main",
        "spans": [{"name": "persona", "start": 0, "end": 14},
                  {"name": "notes", "start": 16, "end": system.len()}]
    });
    let chat = ask(&grant, "POST", "chat", asked, &dir).await;
    assert!(chat.starts_with("HTTP/1.1 200"), "{chat}");
    let context: api::Context = serde_json::from_value(body(
        &ask(&grant, "POST", "context", Value::Null, &dir).await,
    ))
    .unwrap();
    let report = context.chat.expect("main's report");
    let paths: Vec<&str> = report
        .latest
        .parts
        .iter()
        .map(|s| s.path.as_str())
        .collect();
    assert_eq!(
        paths,
        [
            "instructions/persona",
            "instructions",
            "instructions/notes",
            "conversation/user"
        ]
    );
    task.abort();
}
#[tokio::test]
async fn a_call_unanswered_is_never_kept() {
    // No runtime on the port: the chat fails, and nothing is kept.
    let held = link_test_kit::HeldNumber::port();
    let grant = grant(held.port_number());
    let dir = link_test_kit::TempDir::new("model-unanswered");
    let message =
        json!({"role":"user","text":"hello","calls":[],"answers":[],"thinking":[],"parts":[]});
    let asked = json!({"system":"s","messages":[message],"answer":512,"window":8192,"chat":"main"});
    let chat = ask(&grant, "POST", "chat", asked, &dir).await;
    assert!(chat.contains("\"error\""), "{chat}");
    // It says why, in Link's words, and what shows what runs.
    let said = format!("nothing answers on port {}", held.port_number());
    assert!(chat.contains(&said), "{chat}");
    assert!(chat.contains("lnk model runtime list"), "{chat}");
    assert!(chat.contains("\"kind\":\"unreached\""), "{chat}");
    let context: api::Context = serde_json::from_value(body(
        &ask(&grant, "POST", "context", Value::Null, &dir).await,
    ))
    .unwrap();
    assert!(context.chats.is_empty() && context.chat.is_none());
}
#[tokio::test]
async fn request_cannot_change_the_backend_or_escape_the_model_allow_list() {
    let (port, task, calls) = runtime().await;
    let grant = grant(port);
    let dir = link_test_kit::TempDir::new("model-deny");
    for input in [
        json!({"text":"hello","url":"http://elsewhere"}),
        json!({"text":"hello","name":"another"}),
    ] {
        let answer = ask(&grant, "POST", "count", input, &dir).await;
        assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    }
    let answer = ask(&grant, "GET", "list?surprise=1", Value::Null, &dir).await;
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    task.abort();
}
/// A refusal says why when the reason is the caller's own request,
/// and a provider's refusal its status and message, its key taken out.
#[tokio::test]
async fn a_refusal_says_why_without_the_credential() {
    let (port, task, calls) = runtime().await;
    let mut grant = grant(port);
    grant.answer = Some(1024);
    let dir = link_test_kit::TempDir::new("model-said");
    let chat = json!({"system":"system","messages":[],"answer":4096,"window":8192});
    let answer = ask(&grant, "POST", "chat", chat, &dir).await;
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    assert!(
        answer.contains("the request's answer, 4096 tokens, is more than the 1024 granted"),
        "{answer}"
    );
    let answer = ask(
        &grant,
        "POST",
        "count",
        json!({"text":"hello","name":"another"}),
        &dir,
    )
    .await;
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    task.abort();
    let said = refused_by_provider(
        reqwest::StatusCode::FORBIDDEN,
        br#"{"error":{"message":"key sk-or-secret1 may not use this model"}}"#,
        &Credentials::of("sk-or-secret1"),
    );
    assert_eq!(
        said,
        "the model provider answered 403 Forbidden: key <credential> may not use this model"
    );
    assert_eq!(
        refused_by_provider(
            reqwest::StatusCode::BAD_GATEWAY,
            b"<html>",
            &Credentials::default()
        ),
        "the model provider answered 502 Bad Gateway"
    );
}
#[test]
fn routes_are_generated_only_for_the_declared_program_surface() {
    let bridge = link_sandbox_route::Bridge {
        socket: "/tmp/model.sock".into(),
        start: Vec::new(),
    };
    let mut routes =
        link_model_contract::route::actions::routes(bridge.clone(), grant(11434)).unwrap();
    assert_eq!(routes.len(), 8);
    assert!(routes.iter().all(|route| route.needs_url_secret));
    assert!(!routes.iter().any(|route| route.prefix.ends_with("/set")));
    let mut fallback = grant(11434);
    fallback.fallback = true;
    routes.extend(link_model_contract::route::actions::routes(bridge, fallback).unwrap());
    link_sandbox_route::check_routes(&routes).unwrap();
    assert!(serde_json::from_str::<chat::Chat>(r#"{"provider":"openai"}"#).is_err());
}

#[tokio::test]
async fn leaving_a_chat_cancels_the_provider_before_it_answers() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (started, waiting) = tokio::sync::oneshot::channel();
    let provider = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let (head, rest) = link_sandbox_route::http::read_head(&mut socket)
            .await
            .unwrap();
        let length = RequestHead::parse(&head).unwrap().length().unwrap() as usize;
        let mut missing = vec![0; length.saturating_sub(rest.len())];
        socket.read_exact(&mut missing).await.unwrap();
        started.send(()).unwrap();
        let mut byte = [0; 1];
        assert_eq!(socket.read(&mut byte).await.unwrap(), 0);
    });
    let dir = link_test_kit::TempDir::new("cancel-model-action");
    let config = dir.to_path_buf();
    let (client, server) = tokio::io::duplex(4096);
    let serving = tokio::spawn(async move {
        let body=serde_json::to_vec(&json!({"system":"system","messages":[{"role":"user","text":"hello"}],"answer":512,"window":8192})).unwrap();
        let head = format!(
            "POST /_link/model/chat HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        serve(
            Unsaid(server),
            head.as_bytes(),
            body,
            &grant(port),
            &config,
            &agent_one(),
            "direct",
        )
        .await
    });
    waiting.await.unwrap();
    drop(client);
    assert!(
        tokio::time::timeout(Duration::from_secs(2), serving)
            .await
            .unwrap()
            .unwrap()
            .is_err()
    );
    tokio::time::timeout(Duration::from_secs(2), provider)
        .await
        .unwrap()
        .unwrap();
}

/// A provider that reads one chat request whole, then writes `answer`, a
/// streamed answer's head and body as they go on the wire, and closes.
async fn streaming(answer: &'static [u8]) -> (u16, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let provider = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let (head, rest) = link_sandbox_route::http::read_head(&mut socket)
            .await
            .unwrap();
        let length = RequestHead::parse(&head).unwrap().length().unwrap() as usize;
        let mut missing = vec![0; length.saturating_sub(rest.len())];
        socket.read_exact(&mut missing).await.unwrap();
        socket.write_all(answer).await.unwrap();
        socket.flush().await.unwrap();
    });
    (port, provider)
}

/// The stream's events, each line of the bridge's answer after its head.
fn events(answer: &str) -> Vec<Value> {
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    answer
        .split_once("\r\n\r\n")
        .unwrap()
        .1
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

async fn chat_with(answer: &'static [u8]) -> Vec<Value> {
    let (port, provider) = streaming(answer).await;
    let dir = link_test_kit::TempDir::new("model-cut-short");
    let chat = json!({"system":"system","messages":[{"role":"user","text":"hello"}],"answer":512,"window":8192});
    let said = ask(&grant(port), "POST", "chat", chat, &dir).await;
    tokio::time::timeout(Duration::from_secs(5), provider)
        .await
        .unwrap()
        .unwrap();
    events(&said)
}

/// An answer that streamed, then met its provider's error event (as
/// Anthropic's overloaded one), is cut short by a failing provider, never
/// a refused request.
#[tokio::test]
async fn a_provider_failing_partway_cuts_the_answer_short() {
    let events = chat_with(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n\
          data: {\"choices\":[{\"delta\":{\"content\":\"Runway is\"}}]}\n\n\
          data: {\"error\":{\"message\":\"Overloaded\",\"type\":\"server_error\"}}\n\n",
    )
    .await;
    assert_eq!(events[0], json!({"event":"text","text":"Runway is"}));
    let last = events.last().unwrap();
    assert_eq!(last["event"], "error", "{events:?}");
    assert_eq!(last["kind"], "overloaded", "{last}");
    let message = last["message"].as_str().unwrap();
    assert!(message.starts_with("the answer was cut short"), "{message}");
    assert!(!message.contains("refused"), "{message}");
}

/// A stream that drops after text went out is cut short as unreached.
#[tokio::test]
async fn a_dropped_stream_cuts_the_answer_short() {
    let events = chat_with(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n\
          3c\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"Runway is\"}}]}\n\n\r\n",
    )
    .await;
    assert_eq!(events[0], json!({"event":"text","text":"Runway is"}));
    let last = events.last().unwrap();
    assert_eq!(last["kind"], "unreached", "{events:?}");
    let message = last["message"].as_str().unwrap();
    assert!(message.starts_with("the answer was cut short"), "{message}");
    assert!(message.contains("stopped answering"), "{message}");
}

/// The same error event before any text went out is its provider busy,
/// which a fallback model may answer instead: not cut short, not refused.
#[tokio::test]
async fn a_provider_busy_before_any_text_is_overloaded() {
    let events = chat_with(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n\
          data: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n",
    )
    .await;
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["kind"], "overloaded", "{events:?}");
    let message = events[0]["message"].as_str().unwrap();
    assert!(message.ends_with("is busy: try again shortly"), "{message}");
    assert!(
        events[0]["said"]
            .as_str()
            .unwrap_or_default()
            .contains("Overloaded"),
        "{events:?}"
    );
}

/// A model refused before any text says why apart: a rate limit, busy,
/// failing, or an account with no credit, each with its next step, and
/// carries what the model said for the agent's log. The user met "the
/// model is busy or failing" with no reason anywhere on Dec 15 2026.
#[tokio::test]
async fn a_refused_model_says_why() {
    for (status, kind, provider, words) in [
        (
            "429 Too Many Requests",
            "rate_limited",
            "test-limit per minute",
            "rate limit",
        ),
        (
            "529 Overloaded",
            "overloaded",
            "test-busy Overloaded",
            "busy",
        ),
        (
            "500 Internal Server Error",
            "failing",
            "test-down",
            "failing",
        ),
        (
            "400 Bad Request",
            "no_credit",
            "Your credit balance is too low",
            "out of credit, its provider's",
        ),
    ] {
        let body = format!(r#"{{"error":{{"type":"test_error","message":"{provider}"}}}}"#);
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{body}",
            body.len()
        );
        let events = chat_with(Box::leak(response.into_bytes().into_boxed_slice())).await;
        let last = events.last().unwrap();
        assert_eq!(last["kind"], kind, "{status}: {events:?}");
        let message = last["message"].as_str().unwrap();
        assert!(message.contains(words), "{status}: {message}");
        assert!(!message.contains(provider), "{status}: {message}");
        let said = last["said"].as_str().unwrap_or_default();
        assert!(said.contains(provider), "{status}: {last}");
    }
}

/// A hosted provider that answers busy may mean this account, and may say
/// for how long: that's told, and nothing here waits it out.
#[tokio::test]
async fn a_busy_provider_says_how_long_to_wait() {
    let chat =
        json!({"system":"s","messages":[{"role":"user","text":"hi"}],"answer":512,"window":8192});
    let dir = link_test_kit::TempDir::new("model-busy");
    for (asks, told) in [
        ("", "it can't answer now"),
        ("Retry-After: 5400\r\n", "try again in 90 minutes"),
        ("Retry-After: soon\r\n", "it can't answer now"),
    ] {
        let busy = answered("503 Service Unavailable", &json!({}));
        let busy = busy.replacen("\r\n", &format!("\r\n{asks}"), 1);
        let said = hosted_with("chat", chat.clone(), busy, &dir).await;
        let events = events(&said);
        assert_eq!(
            events.last().unwrap()["message"],
            format!("its provider is busy, or you've used a lot in a short time: {told}")
        );
    }
}

#[test]
fn a_failure_after_text_is_never_a_refusal() {
    let refused = anyhow::anyhow!("the model answered 400 Bad Request");
    assert!(matches!(
        failure(&refused, false),
        (chat::Failure::Refused, false)
    ));
    assert!(matches!(
        failure(&refused, true),
        (chat::Failure::Overloaded, true)
    ));
    let cut = anyhow::Error::new(chat::client::CutShort {
        kind: chat::Failure::TooLong,
        why: "the answer was cut short: model answer exceeds byte budget".into(),
        tokens: None,
    });
    assert!(matches!(
        failure(&cut, true),
        (chat::Failure::TooLong, true)
    ));
    for backend in [Backend::Local { port: 11434 }] {
        for kind in [
            chat::Failure::Unreached,
            chat::Failure::TooLong,
            chat::Failure::RateLimited,
            chat::Failure::Overloaded,
            chat::Failure::Failing,
            chat::Failure::NoCredit,
            chat::Failure::Refused,
        ] {
            let said = cut_short(kind, &backend);
            assert!(said.starts_with("the answer was cut short: "), "{said}");
            assert!(!said.contains("refused"), "{said}");
        }
    }
}

/// A provider that refuses the key it was sent (HTTP 401) is the key's
/// failure, `unauthorized`, never a refused request to change.
#[tokio::test]
async fn a_refused_key_is_unauthorized() {
    let events = chat_with(
        b"HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: 71\r\nConnection: close\r\n\r\n\
          {\"error\":{\"type\":\"authentication_error\",\"message\":\"invalid x-api-key\"}}",
    )
    .await;
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["kind"], "unauthorized", "{events:?}");
}

/// A provider that answers 402, its account unable to pay (as
/// OpenRouter's "requires more credits"), says so, never the
/// generic refused request, so its owner knows where to look.
#[tokio::test]
async fn an_account_that_cant_pay_says_so() {
    let events = chat_with(
        b"HTTP/1.1 402 Payment Required\r\nContent-Type: application/json\r\nContent-Length: 61\r\nConnection: close\r\n\r\n\
          {\"error\":{\"code\":402,\"message\":\"This request requires more\"}}",
    )
    .await;
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["kind"], "no_credit", "{events:?}");
    let message = events[0]["message"].as_str().unwrap();
    assert!(message.contains("can't pay"), "{message}");
    assert!(
        !message.contains("requires more"),
        "Link's own words: {message}"
    );
}

/// The words of a hosted model's refused key name one command, and it
/// alone: `lnk agent model set` with the agent's model and its ID, which
/// hands over the key in the provider's variable wherever the agent runs.
/// Words follow it, so the sentence's end mark never touches the command
/// a person copies.
#[test]
fn a_refused_key_names_the_one_command_that_hands_over_the_right_one() {
    let hosted = Backend::Hosted {
        hosted: link_model_contract::route::Hosted {
            provider: "anthropic".into(),
            key: link_model_contract::route::HostedKey::Model,
            placeholder: link_secretive::Secret::from("placeholder".to_string()),
            made_for: Default::default(),
            server_tools: false,
            at: None,
            models: None,
        },
    };
    let model = chat::client::Model {
        provider: "anthropic".into(),
        name: Some("claude-haiku-5-5".into()),
        base_url: None,
        api_key: link_secretive::Secret::from("sk-ant-wrong".to_string()),
        names_requests: false,
    };
    let said = failed(
        chat::Failure::Unauthorized,
        &Limited::default(),
        &hosted,
        &model,
        "hc85it9vr8dy",
    );
    let (words, rest) = said.split_once("lnk ").expect("it names a command");
    assert!(!rest.contains("lnk "), "it names one command: {said}");
    let command = "agent model set anthropic/claude-haiku-5-5 --agent agent:hc85it9vr8dy ";
    let after = rest.strip_prefix(command).unwrap_or_else(|| {
        panic!("the command, then a space, as a person copies it up to the space: {said}")
    });
    assert!(!after.is_empty(), "words follow the command: {said}");
    assert!(words.contains("key"), "{said}");
    // Whose key it was, and the variable the right one goes in.
    assert!(words.contains("Anthropic's"), "{said}");
    assert!(after.contains("ANTHROPIC_API_KEY"), "{said}");
    assert!(!said.contains("sk-ant-wrong"), "{said}");
}

/// The key a hosted grant's calls are sent with.
const REAL_KEY: &str = "sk-proj-not-a-real-secret";

pub(super) fn hosted_grant() -> Api {
    use link_model_contract::route::{Hosted, HostedKey};
    let made = link_sandbox_route::Placeholders::new().unwrap();
    let secret = link_secretive::Secret::from(REAL_KEY.to_string());
    let key = HostedKey::Handed(secret.duplicate());
    Api {
        backend: Backend::Hosted {
            hosted: Hosted::new(&made, "openai", key, &secret, false),
        },
        ..grant(0)
    }
}

/// `action` of a hosted model whose provider answers `answer`, whatever
/// it's asked.
pub(super) async fn hosted_with(action: &str, input: Value, answer: String, dir: &Path) -> String {
    let answer: &'static [u8] = answer.into_bytes().leak();
    let (port, provider) = streaming(answer).await;
    let grant = hosted_grant();
    let asking = ask(&grant, "POST", action, input, dir);
    let said = endpoint::TEST_PROVIDER.scope(port, asking).await;
    tokio::time::timeout(Duration::from_secs(5), provider)
        .await
        .unwrap()
        .unwrap();
    said
}
pub(super) fn answered(status: &str, body: &Value) -> String {
    let body = body.to_string();
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
}

/// A hosted provider that repeats the key it was sent, which the bridge
/// added outside the sandbox: no action's answer holds it.
#[tokio::test]
async fn a_refusal_repeating_the_real_key_is_told_without_it() {
    let dir = link_test_kit::TempDir::new("model-key-said");
    let error = json!({"error": {"message": format!("key {REAL_KEY} may not do this")}});
    let refused = answered("400 Bad Request", &error);
    let embed = hosted_with("embed", json!({"texts": ["hello"]}), refused, &dir).await;
    assert!(embed.contains("400 Bad Request"), "{embed}");
    assert!(embed.contains("may not do this"), "{embed}");
    assert!(!embed.contains(REAL_KEY), "{embed}");
    let busy = answered("503 Service Unavailable", &error);
    let chat =
        json!({"system":"s","messages":[{"role":"user","text":"hi"}],"answer":512,"window":8192});
    let chat = hosted_with("chat", chat, busy, &dir).await;
    assert!(chat.contains("may not do this"), "{chat}");
    assert!(!chat.contains(REAL_KEY), "{chat}");
}

fn counted(dir: &Path) -> link_measure_contract::client::Tokens {
    link_measure_contract::client::tokens::read(dir, "agent-one").unwrap_or_default()
}

/// A request whose usage never came: sent, so counted, and shown as a gap.
fn a_gap() -> link_measure_contract::client::Tokens {
    link_measure_contract::client::Tokens {
        requests: 1,
        unmetered: 1,
        ..Default::default()
    }
}

/// A caller that hangs up once it has the text it wanted still made its
/// request, which its provider may bill.
#[tokio::test]
async fn a_chat_left_after_its_text_is_counted_without_usage() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let runtime = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        link_sandbox_route::http::read_head(&mut socket)
            .await
            .unwrap();
        let text = "data: {\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\n\n";
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n";
        socket
            .write_all(format!("{head}{text}").as_bytes())
            .await
            .unwrap();
        // The rest, with its usage, never comes while the caller waits.
        let mut left = Vec::new();
        link_format::Reported::reported(
            socket.read_to_end(&mut left).await,
            "read to the bridge's end",
        );
    });
    let dir = link_test_kit::TempDir::new("model-left");
    let (mut client, server) = tokio::io::duplex(4096);
    let body =
        json!({"system":"s","messages":[{"role":"user","text":"hi"}],"answer":512,"window":8192})
            .to_string();
    let head = format!(
        "POST /_link/model/chat HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let grant = grant(port);
    let who = agent_one();
    let serving = serve(
        Unsaid(server),
        head.as_bytes(),
        body.into_bytes(),
        &grant,
        &dir,
        &who,
        "direct",
    );
    let leaving = async {
        let mut got = Vec::new();
        let mut piece = [0; 256];
        while !String::from_utf8_lossy(&got).contains("hello") {
            let n = client.read(&mut piece).await.unwrap();
            assert!(n > 0, "it ended before its text");
            got.extend_from_slice(&piece[..n]);
        }
        drop(client);
    };
    let both = async { tokio::join!(serving, leaving) };
    let (served, ()) = tokio::time::timeout(Duration::from_secs(10), both)
        .await
        .unwrap();
    assert!(served.is_err());
    assert_eq!(counted(&dir), a_gap());
    runtime.await.unwrap();
}

/// A voice note goes to a hosted provider as the form its API takes.
#[tokio::test]
async fn a_hosted_provider_hears_a_voice_note() {
    let dir = link_test_kit::TempDir::new("model-hosted-voice");
    let voice = json!({"name": "qwen3:8b",
        "audio": {"kind": "voice", "media": "audio/ogg", "bytes": "T2dnUw=="}});
    let answer = answered("200 OK", &json!({"text": "hello there"}));
    let said = hosted_with("transcribe", voice, answer, &dir).await;
    assert_eq!(body(&said), json!({"text": "hello there"}), "{said}");
}

/// A provider that takes each request whole, sends its answer's first
/// words and holds the rest.
#[cfg(target_os = "linux")]
pub(super) async fn provider_holding() -> (u16, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let provider = tokio::spawn(async move {
        let mut open = tokio::task::JoinSet::new();
        while let Ok((mut socket, _)) = listener.accept().await {
            open.spawn(async move {
                let (head, rest) = link_sandbox_route::http::read_head(&mut socket)
                    .await
                    .unwrap();
                let length = RequestHead::parse(&head).unwrap().length().unwrap();
                let left = length - rest.len() as u64;
                tokio::io::copy(&mut (&mut socket).take(left), &mut tokio::io::sink())
                    .await
                    .unwrap();
                let words = json!({"type": "response.output_text.delta", "delta": "first words"});
                let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n";
                socket
                    .write_all(format!("{head}data: {words}\n\n").as_bytes())
                    .await
                    .unwrap();
                std::future::pending::<()>().await;
            });
        }
    });
    (port, provider)
}

/// The answer's end is sent before its count is written: another holds the
/// counts' file, and the caller has its whole answer all the same. What
/// reads the count next still finds it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_answers_end_waits_for_no_count() {
    let (port, task, _) = runtime().await;
    let dir = link_test_kit::TempDir::new("model-end");
    let grant = grant(port);
    let chat = || json!({"name":"qwen3:8b","system":"s","messages":[{"role":"user","text":"hi"}],"answer":512,"window":8192});
    ask(&grant, "POST", "chat", chat(), &dir).await;
    let locked =
        std::fs::File::open(link_measure_contract::client::tokens::dir(&dir).join(".lock"))
            .unwrap();
    locked.lock().unwrap();
    let (mut client, server) = tokio::io::duplex(1 << 16);
    let sent = serde_json::to_vec(&chat()).unwrap();
    let head = format!(
        "POST /_link/model/chat HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
        sent.len()
    );
    let settings = dir.to_path_buf();
    let serving = tokio::spawn(async move {
        serve(
            Unsaid(server),
            head.as_bytes(),
            sent,
            &grant,
            &settings,
            &agent_one(),
            "direct",
        )
        .await
    });
    let mut answer = String::new();
    let whole = client.read_to_string(&mut answer);
    tokio::time::timeout(Duration::from_secs(5), whole)
        .await
        .expect("the answer waited for its count")
        .unwrap();
    assert_eq!(events(&answer).pop().unwrap()["event"], "answer");
    let usage = tokio::spawn({
        let (grant, dir) = (self::grant(port), dir.to_path_buf());
        async move { ask(&grant, "GET", "usage", Value::Null, &dir).await }
    });
    locked.unlock().unwrap();
    assert_eq!(body(&usage.await.unwrap())["requests"], 2);
    serving.await.unwrap().unwrap();
    task.abort();
}
/// An answer that was paid for is given even when its count can't be
/// written.
#[tokio::test]
async fn an_answer_is_given_when_its_count_cant_be_written() {
    let (port, task, _) = runtime().await;
    let dir = link_test_kit::TempDir::new("model-uncounted");
    // A file where the counts' folder would be.
    let counts = link_measure_contract::client::tokens::dir(&dir);
    std::fs::create_dir_all(counts.parent().unwrap()).unwrap();
    std::fs::write(&counts, "").unwrap();
    let chat = json!({"name":"qwen3:8b","system":"s","messages":[{"role":"user","text":"hi"}],"answer":512,"window":8192});
    let answer = ask(&grant(port), "POST", "chat", chat, &dir).await;
    let last = events(&answer).pop().unwrap();
    assert_eq!(last["event"], "answer", "{answer}");
    let texts = json!({"texts": ["hello"]});
    let vectors = ask(&grant(port), "POST", "embed", texts, &dir).await;
    assert!(vectors.starts_with("HTTP/1.1 200"), "{vectors}");
    task.abort();
}
