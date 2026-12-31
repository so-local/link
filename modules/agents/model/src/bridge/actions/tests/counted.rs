//! Actions counted by the route they're asked on.

use super::*;
use crate::bridge::{local, turns::NOBODY};

/// An action asked on a local runtime's own route is counted by that
/// route, as a request in the runtime's API is.
#[tokio::test]
async fn an_action_on_a_runtimes_route_is_counted() {
    let (port, task, _) = runtime().await;
    let counter = crate::bridge::usage::Counter::new();
    let (mut client, server) = tokio::io::duplex(4096);
    let body = json!({"name":"qwen3:8b","system":"s","messages":[{"role":"user","text":"hi"}],"answer":512,"window":8192})
        .to_string();
    let head = format!(
        "POST /_link/model/chat HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    let body = body.into_bytes();
    let serving = local::relay_request(
        Unsaid(server),
        head.as_bytes(),
        body,
        port,
        &NOBODY,
        None,
        &counter,
    );
    let mut answer = String::new();
    let (served, read) = tokio::join!(serving, client.read_to_string(&mut answer));
    served.unwrap();
    read.unwrap();
    let now = counter.now();
    assert_eq!(
        (now.requests, now.unmetered, now.uncached, now.output),
        (1, 0, 12, 3)
    );
    assert!(counter.take_asked().is_some());
    task.abort();
}

/// An attempt that failed after its provider reported usage is metered
/// as an answer is, each bucket apart, since its provider bills it. Its
/// usage may be short, so it's a gap too.
#[tokio::test]
async fn a_failed_attempts_usage_is_metered_bucket_by_bucket() {
    let (port, provider) = streaming(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n\
          data: {\"choices\":[{\"delta\":{\"content\":\"Runway is\"}}],\"usage\":{\"prompt_tokens\":50,\"completion_tokens\":9,\"prompt_tokens_details\":{\"cached_tokens\":20},\"completion_tokens_details\":{\"reasoning_tokens\":4}}}\n\n\
          data: {\"error\":{\"message\":\"Overloaded\",\"type\":\"server_error\"}}\n\n",
    )
    .await;
    let dir = link_test_kit::TempDir::new("model-failed-metered");
    let chat = json!({"system":"system","messages":[{"role":"user","text":"hello"}],"answer":512,"window":8192});
    let said = ask(&grant(port), "POST", "chat", chat, &dir).await;
    tokio::time::timeout(Duration::from_secs(5), provider)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(events(&said).last().unwrap()["event"], "error");
    let metered = link_measure_contract::client::tokens::read(&dir, "agent-one").unwrap();
    assert_eq!(
        metered,
        link_measure_contract::client::Tokens {
            requests: 1,
            unmetered: 1,
            uncached: 30,
            cache_read: 20,
            output: 5,
            thinking: 4,
            ..Default::default()
        }
    );
}

/// Embeddings and transcriptions are counted as a chat is: by the usage
/// their answer gives, or as a gap. What the provider refused, or never
/// got, isn't.
#[tokio::test]
async fn every_action_that_spends_is_counted() {
    let texts = json!({"texts": ["hello"]});
    let vectors = json!([{"embedding": [0.5]}]);
    let voice = json!({"name": "qwen3:8b",
        "audio": {"kind": "voice", "media": "audio/ogg", "bytes": "T2dnUw=="}});
    let measured = link_measure_contract::client::Tokens {
        requests: 1,
        uncached: 7,
        ..Default::default()
    };
    let refused = answered("400 Bad Request", &json!({"error": {"message": "no"}}));
    let none = Default::default();
    for (name, action, input, answer, counts) in [
        (
            "embed-gap",
            "embed",
            texts.clone(),
            answered("200 OK", &json!({"data": vectors})),
            a_gap(),
        ),
        (
            "embed-usage",
            "embed",
            texts.clone(),
            answered(
                "200 OK",
                &json!({"data": vectors, "usage": {"prompt_tokens": 7}}),
            ),
            measured,
        ),
        (
            "embed-unreadable",
            "embed",
            texts.clone(),
            answered("200 OK", &json!({"data": []})),
            a_gap(),
        ),
        ("embed-refused", "embed", texts, refused.clone(), none),
        (
            "heard",
            "transcribe",
            voice.clone(),
            answered("200 OK", &json!({"text": "hello"})),
            a_gap(),
        ),
        ("heard-refused", "transcribe", voice, refused, none),
    ] {
        let dir = link_test_kit::TempDir::new(name);
        let (port, provider) = streaming(answer.into_bytes().leak()).await;
        ask(&grant(port), "POST", action, input, &dir).await;
        provider.await.unwrap();
        assert_eq!(counted(&dir), counts, "{name}");
    }
}
