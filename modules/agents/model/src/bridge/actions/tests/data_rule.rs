//! The typed model actions under the owner's data rule.

use super::*;

/// Runs the calling test again alone, over a home of its own; true in
/// that run. The home is short, as the relay's socket is under it.
fn own_home() -> bool {
    const FIXTURE: &str = "LNK_TEST_MODEL_ACTIONS_FIXTURE";
    if std::env::var_os(FIXTURE).is_some() {
        return true;
    }
    let home = link_test_kit::TempDir::short_by_real_path("model-home");
    let test = std::thread::current();
    let log = home.join("fixture.log");
    let mut command =
        link_test_kit::process::rerun(test.name().expect("a named test"), &home, &log).unwrap();
    command.env(FIXTURE, "1");
    let run = link_test_kit::ChildGroup::spawn(&mut command).unwrap();
    let status = link_test_kit::eventually(
        "the model actions' fixture",
        Duration::from_secs(30),
        || run.try_status().unwrap(),
    );
    assert!(
        status.success(),
        "{status}\n{}",
        link_test_kit::process::rerun_said(&log)
    );
    false
}

/// Every action that takes a prompt is held to the owner's data rule: a
/// chat says so by its own kind, which a fallback answers, and every other
/// says why, before anything is sent.
#[tokio::test]
async fn a_providers_actions_are_held_to_the_data_rule() {
    if !own_home() {
        return;
    }
    let policy = link_files::layout::Hidden::ModelPolicy.try_path().unwrap();
    std::fs::create_dir_all(policy.parent().unwrap()).unwrap();
    std::fs::write(&policy, "schema = 1\n[filter]\ndata = \"zero_retention\"\n").unwrap();
    let made = link_sandbox_route::Placeholders::new().unwrap();
    let secret = link_secretive::Secret::from("sk-proj-not-a-real-secret".to_string());
    let grant = |provider: &str| Api {
        backend: Backend::Hosted {
            hosted: link_model_contract::route::Hosted::new(
                &made,
                provider,
                link_model_contract::route::HostedKey::Handed(
                    link_secretive::Duplicate::duplicate(&secret),
                ),
                &secret,
                false,
            ),
        },
        ..grant(1)
    };
    let dir = link_test_kit::TempDir::new("model-data-rule");
    let chat = json!({"system":"system","messages":[{"role":"user","text":"hello"}],"answer":512,"window":8192});
    for provider in ["anthropic", "openai"] {
        let events = events(&ask(&grant(provider), "POST", "chat", chat.clone(), &dir).await);
        assert_eq!(events.len(), 1, "{events:?}");
        assert_eq!(events[0]["kind"], "data_rule", "{events:?}");
        let message = events[0]["message"].as_str().unwrap();
        assert!(message.contains("zero_retention_agreements"), "{message}");
    }
    for (action, body) in [
        ("embed", json!({"texts":["hello"]})),
        ("count", json!({"text":"hello"})),
        (
            "transcribe",
            json!({"name": "a-transcriber",
                "audio": {"kind": "voice", "media": "audio/ogg", "bytes": "T2dnUw=="}}),
        ),
    ] {
        let said = ask(&grant("openai"), "POST", action, body, &dir).await;
        assert!(said.starts_with("HTTP/1.1 403"), "{action}: {said}");
        assert!(said.contains("so Link sent nothing"), "{action}: {said}");
    }
}

/// A chat that says `data`, asked through the bridge of a model
/// OpenRouter answers, stood in for by `status` and `answer`: the hosts
/// its one request was sent for, and the bridge's last event.
async fn asked_of_openrouter(
    data: Option<&str>,
    status: u16,
    answer: Value,
) -> (Value, chat::Stream) {
    let (sent, mut received) = tokio::sync::mpsc::unbounded_channel();
    let app = Router::new().route(
        "/v1/chat/completions",
        post(move |Json(body): Json<Value>| {
            sent.send(body["provider"].clone()).unwrap();
            let status = axum::http::StatusCode::from_u16(status).unwrap();
            async move { (status, Json(answer)) }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let provider = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let mut input = json!({"system":"s","messages":[{"role":"user","text":"hello"}],
        "answer":512,"window":8192});
    if let Some(data) = data {
        input["data"] = json!(data);
    }
    let input: chat::Chat = serde_json::from_value(input).unwrap();
    let model = chat::client::Model {
        provider: "openrouter".into(),
        name: Some("moonshotai/kimi-k3.1-pro".into()),
        base_url: Some(format!("http://127.0.0.1:{port}/v1")),
        ..Default::default()
    };
    let made = link_sandbox_route::Placeholders::new().unwrap();
    let secret = link_secretive::Secret::from(REAL_KEY.to_string());
    let key = link_model_contract::route::HostedKey::Model;
    let hosted = Backend::Hosted {
        hosted: link_model_contract::route::Hosted::new(&made, "openrouter", key, &secret, false),
    };
    link_fetch::install_crypto_provider();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let dir = link_test_kit::TempDir::new("model-data");
    let (mut caller, server) = tokio::io::duplex(1 << 16);
    let mut server = Unsaid(server);
    let prompt = input.prompt();
    let asked = chat::client::Ask::of(&model, &prompt)
        .map(|(ask, body)| (ask, serde_json::to_vec(&body).unwrap()));
    let count = Count::Agent {
        settings: &dir,
        agent: "",
    };
    chatting(
        &mut server,
        &client,
        &model,
        &Credentials::default(),
        &hosted,
        asked,
        None,
        1 << 16,
        count,
        "",
    )
    .await
    .unwrap();
    drop(server);
    let mut said = String::new();
    caller.read_to_string(&mut said).await.unwrap();
    provider.abort();
    let last = serde_json::from_str(said.lines().last().unwrap()).unwrap();
    (received.recv().await.unwrap(), last)
}

/// A caller's data rule reaches the hosts that answer when it's stricter
/// than the owner's, here Link's default, and never loosens the owner's.
#[tokio::test]
async fn a_chat_tightens_the_owners_data_rule_and_never_loosens_it() {
    let deny = json!({"data_collection": "deny"});
    let answer = json!({"choices":[{"message":{"content":"hi"}}]});
    for (data, hosts) in [
        (None, deny.clone()),
        (Some("no_training"), deny.clone()),
        (Some("training_allowed"), deny),
        (
            Some("zero_retention"),
            json!({"data_collection": "deny", "zdr": true}),
        ),
    ] {
        let (asked, last) = asked_of_openrouter(data, 200, answer.clone()).await;
        assert_eq!(asked, hosts, "{data:?}");
        assert!(matches!(last, chat::Stream::Answer { .. }), "{last:?}");
    }
}

/// A chat no host may answer is a data rule's failure, which says the
/// rule it went under: the one it asked for, else the owner's.
#[tokio::test]
async fn a_chat_no_host_may_answer_says_the_rule_it_asked_for() {
    let none = json!({"error":{"message":"No endpoints found matching your data policy"}});
    for (data, says) in [
        (Some("zero_retention"), "no training and nothing kept"),
        (None, "no training on your prompts"),
    ] {
        let (_, last) = asked_of_openrouter(data, 404, none.clone()).await;
        let chat::Stream::Error { kind, message, .. } = last else {
            panic!("no error: {last:?}")
        };
        assert!(matches!(kind, chat::Failure::DataRule), "{kind:?}");
        assert!(message.contains(says), "{message}");
    }
}

/// A data rule the bridge doesn't know is refused before the model is
/// asked, never taken as none.
#[tokio::test]
async fn a_chat_with_an_unknown_data_rule_is_refused() {
    let (port, task, calls) = runtime().await;
    let dir = link_test_kit::TempDir::new("model-data-unknown");
    let chat = json!({"system":"s","messages":[{"role":"user","text":"hello"}],
        "answer":512,"window":8192,"data":"keep_an_hour"});
    let answer = ask(&grant(port), "POST", "chat", chat, &dir).await;
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    assert!(answer.contains("keep_an_hour"), "{answer}");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    task.abort();
}

/// A chat that asks for a stricter rule than its owner's is held to it by
/// a provider that answers itself, as [`a_chat_tightens_the_owners_data_rule_and_never_loosens_it`]
/// holds OpenRouter's hosts: said by its kind, with nobody reached.
#[tokio::test]
async fn a_chats_own_data_rule_holds_with_a_direct_provider() {
    if !own_home() {
        return;
    }
    let policy = link_files::layout::Hidden::ModelPolicy.try_path().unwrap();
    std::fs::create_dir_all(policy.parent().unwrap()).unwrap();
    std::fs::write(&policy, "schema = 1\n[filter]\ndata = \"no_training\"\n").unwrap();
    let made = link_sandbox_route::Placeholders::new().unwrap();
    let secret = link_secretive::Secret::from("sk-proj-not-a-real-secret".to_string());
    let dir = link_test_kit::TempDir::new("model-chat-data-rule");
    for provider in ["anthropic", "openai"] {
        // The way out: it notes who's asked for, and lets nothing through.
        let way = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let via = format!("http://{}", way.local_addr().unwrap());
        let (reached, mut asked) = tokio::sync::mpsc::unbounded_channel();
        let out = tokio::spawn(async move {
            loop {
                let (mut stream, _) = way.accept().await.unwrap();
                let (head, _) = link_sandbox_route::http::read_head(&mut stream)
                    .await
                    .unwrap();
                let line = String::from_utf8_lossy(&head);
                reached
                    .send(line.lines().next().unwrap_or_default().to_owned())
                    .unwrap();
                stream
                    .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
                    .await
                    .unwrap();
            }
        });
        let grant = Api {
            backend: Backend::Hosted {
                hosted: link_model_contract::route::Hosted::new(
                    &made,
                    provider,
                    link_model_contract::route::HostedKey::Handed(
                        link_secretive::Duplicate::duplicate(&secret),
                    ),
                    &secret,
                    false,
                ),
            },
            ..grant(1)
        };
        let chat = json!({"system":"system","messages":[{"role":"user","text":"hello"}],
            "answer":512,"window":8192,"data":"zero_retention"});
        let bytes = serde_json::to_vec(&chat).unwrap();
        let head = format!(
            "POST /_link/model/chat HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            bytes.len()
        );
        let (mut client, server) = tokio::io::duplex(1 << 16);
        let who = agent_one();
        let serving = serve(
            Unsaid(server),
            head.as_bytes(),
            bytes,
            &grant,
            &dir,
            &who,
            &via,
        );
        let reading = async {
            let mut said = String::new();
            client.read_to_string(&mut said).await.unwrap();
            said
        };
        let (_, said) = tokio::join!(serving, reading);
        out.abort();
        assert_eq!(asked.try_recv().ok(), None, "{provider} was reached");
        assert_eq!(events(&said)[0]["kind"], "data_rule", "{said}");
    }
}

/// A chat that asks for nothing kept has OpenRouter keep no answer of its
/// own, as the owner's rule for all has: the whole request, as sent.
#[tokio::test]
async fn a_chat_that_asks_for_nothing_kept_has_openrouter_keep_no_answer() {
    if !own_home() {
        return;
    }
    use link_model_contract::route::{Hosted, HostedKey};
    let policy = link_files::layout::Hidden::ModelPolicy.try_path().unwrap();
    std::fs::create_dir_all(policy.parent().unwrap()).unwrap();
    let made = link_sandbox_route::Placeholders::new().unwrap();
    let secret = link_secretive::Secret::from(REAL_KEY.to_string());
    let dir = link_test_kit::TempDir::new("model-chat-kept-answer");
    let answer = json!({"choices":[{"message":{"content":"hi"},"finish_reason":"stop"}]});
    for (owners, own) in [
        ("zero_retention", None),
        ("no_training", Some("zero_retention")),
    ] {
        let rule = format!("schema = 1\n[filter]\ndata = \"{owners}\"\n");
        std::fs::write(&policy, rule).unwrap();
        let handed = HostedKey::Handed(link_secretive::Duplicate::duplicate(&secret));
        let grant = Api {
            backend: Backend::Hosted {
                hosted: Hosted::new(&made, "openrouter", handed, &secret, false),
            },
            ..grant(0)
        };
        let (sent, mut received) = tokio::sync::mpsc::unbounded_channel();
        let reply = answer.clone();
        let app = Router::new().fallback(move |request: axum::extract::Request| {
            let kept = request.headers().get("x-openrouter-cache").cloned();
            sent.send(kept).unwrap();
            async move { Json(reply) }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let provider = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let mut chat = json!({"system":"s","messages":[{"role":"user","text":"hello"}],
            "answer":512,"window":8192});
        if let Some(own) = own {
            chat["data"] = json!(own);
        }
        let asking = ask(&grant, "POST", "chat", chat, &dir);
        let said = endpoint::TEST_PROVIDER.scope(port, asking).await;
        provider.abort();
        let kept = received.recv().await.expect(&said);
        assert_eq!(
            kept.as_ref().map(|kept| kept.as_bytes()),
            Some(&b"false"[..]),
            "owner's {owners}, the chat's {own:?}"
        );
    }
}
