use super::*;

/// A model request has its own ID (`hr-` and 16 hex), which its answer
/// keeps with the time to its first text. It names itself in
/// `x-link-request` only to an endpoint said to read it
/// (`names_requests`): by default, no provider is sent the header.
#[tokio::test]
async fn a_request_names_itself_only_where_its_endpoint_reads_it() {
    for names_requests in [false, true] {
        let (id, head) = asked(names_requests).await;
        let named = head.contains(&format!("x-link-request: {id}"));
        assert_eq!(named, names_requests, "{head}");
        assert_eq!(head.contains("x-link-request"), names_requests, "{head}");
    }
}

/// The ID of one request to a model, `names_requests` as given, and the
/// head the endpoint was sent, lowercase.
async fn asked(names_requests: bool) -> (String, String) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let served = tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let mut head = Vec::new();
        let mut buf = [0u8; 4096];
        while !head.windows(4).any(|w| w == b"\r\n\r\n") {
            let n = s.read(&mut buf).await.unwrap();
            head.extend_from_slice(&buf[..n]);
        }
        let body = r#"{"model":"m","choices":[{"message":{"content":"Hi"}}],"usage":{"prompt_tokens":1,"completion_tokens":1}}"#;
        s.write_all(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await
        .unwrap();
        String::from_utf8_lossy(&head).to_lowercase()
    });
    link_fetch::install_crypto_provider();
    let model = Model {
        provider: "openrouter".into(),
        name: Some("m".into()),
        base_url: Some(format!("http://127.0.0.1:{port}/v1")),
        names_requests,
        ..Model::default()
    };
    let messages = [message("user", "hi")];
    let prompt = Prompt {
        offers: &[],
        chat: None,
        spans: &[],
        parent: None,
        data: None,
        cache: link_model_contract::chat::Cache::Unasked,
        system: "",
        messages: &messages,
        tools: &[],
        answer: 100,
        window: 1000,
        price: None,
        above: &[],
        thinking: Think::default(),
        fast: false,
    };
    let (pieces, _rx) = mpsc::channel(8);
    let (_stop, cancelled) = tokio::sync::watch::channel(false);
    let event = answer(
        &reqwest::Client::new(),
        &model,
        &prompt,
        &pieces,
        false,
        cancelled,
    )
    .await
    .unwrap();
    let id = event.request_id.clone().expect("an ID");
    assert!(
        id.len() == 19 && id.starts_with("hr-") && id[3..].bytes().all(|b| b.is_ascii_hexdigit()),
        "{id}"
    );
    assert!(event.first_token_ms.is_some_and(|ms| ms >= 1), "{event:?}");
    (id, served.await.unwrap())
}
