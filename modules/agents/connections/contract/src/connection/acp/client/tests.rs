use super::*;

#[test]
fn a_message_is_its_text_then_its_parts() {
    let parts = [
        Part {
            media: "image/png".into(),
            name: None,
            bytes: vec![1],
        },
        Part {
            media: "application/pdf".into(),
            name: Some("a.pdf".into()),
            bytes: vec![2],
        },
    ];
    let wire = serde_json::to_value(blocks("look", &parts).unwrap()).unwrap();
    assert_eq!(wire[0], serde_json::json!({"type": "text", "text": "look"}));
    assert_eq!(wire[1]["type"], "image");
    assert_eq!(wire[1]["mimeType"], "image/png");
    assert_eq!(wire[2]["resource"]["uri"], "file:///a.pdf");
    assert_eq!(wire[2]["resource"]["mimeType"], "application/pdf");
    // A photo needs no caption.
    assert_eq!(blocks("", &parts[..1]).unwrap().len(), 1);
}

#[test]
fn who_said_it_is_checked_before_it_is_sent() {
    let person = Speaker {
        from: "member:telegram:42",
        name: Some("Zoë"),
        hops: 1,
    };
    let said = said(Some(person), Some(&["memory__search".into()])).unwrap();
    assert_eq!(said.from.as_deref(), Some("member:telegram:42"));
    assert_eq!(said.from_name.as_deref(), Some("Zoë"));
    // A teammate goes by its name on the team, the reply's address.
    let teammate = |name| Speaker {
        from: "agent:a1b2c3d4e5f6",
        name: Some(name),
        hops: 1,
    };
    let said = super::said(Some(teammate("cfo")), None).unwrap();
    assert_eq!(said.from_name.as_deref(), Some("cfo"));
    let said = super::said(Some(teammate("Zoë")), None).unwrap();
    assert_eq!(said.from_name, None);
    let nobody = Speaker {
        from: "nobody",
        name: None,
        hops: 0,
    };
    assert!(super::said(Some(nobody), None).is_err());
    assert!(super::said(None, Some(&["not a tool".into()])).is_err());
}

/// A harness whose model's provider refused for credit says only its
/// provider's words, a 402 and a body naming a URL: the owner is told
/// what to settle, in Link's words, as the Link harness's chat does.
#[test]
fn a_harness_relaying_a_402_says_the_account_cant_pay() {
    let relayed = r#"Internal error: turn failed: 402: {"message":"This request requires more credits, or fewer max_tokens. To increase, visit https://openrouter.ai/settings/credits","code":402}"#;
    for error in [
        sdk::Error::internal_error().data(relayed),
        sdk::Error::new(-32603, relayed),
    ] {
        let said = refused(error, Account::default())
            .downcast::<Answered>()
            .unwrap()
            .why;
        assert!(said.contains("can't pay"), "{said}");
        assert!(!said.contains("openrouter.ai"), "Link's own words: {said}");
    }
    // Another refusal, its words as they are.
    let other = refused(
        sdk::Error::internal_error().data("turn failed: 500: down"),
        Account::default(),
    );
    assert!(other.to_string().contains("500: down"), "{other}");
}

/// A refused key is told with its provider, its variable and the command
/// that hands over another, by the agent's settings, in a terminal and to
/// its owner in a chat. Nobody else in the chat is told why.
#[test]
fn a_refused_key_is_told_with_what_fixes_it() {
    use crate::connection::pairing::why_unanswered;
    use link_model_contract::chat::{Failure, refusal::Refusal};
    let error = super::super::Failed {
        why: "turn failed".into(),
        refusal: Refusal::new(Failure::Unauthorized, Default::default()),
        answered: false,
    };
    let bridge = Bridge {
        keyed: Some(Keyed {
            provider: "anthropic".into(),
            model: "claude-sonnet-5-6".into(),
            agent: "work".into(),
        }),
        ..Default::default()
    };
    let error = refused(error.into(), Account::of(&bridge));
    let names = |said: &str| {
        for word in [
            "Anthropic's",
            "lnk agent model set anthropic/claude-sonnet-5-6 --agent work ",
            "ANTHROPIC_API_KEY",
        ] {
            assert!(said.contains(word), "{word}: {said}");
        }
    };
    names(&error.to_string());
    names(&why_unanswered(&bridge, &error, true));
    let others = why_unanswered(&bridge, &error, false);
    assert_eq!(others, "This agent can't answer now.");
}

/// A harness that takes the connection and answers nothing: the wait for
/// its state ends, and says so.
#[tokio::test]
async fn a_silent_harness_ends_the_wait_for_its_state() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tell, asked) = oneshot::channel();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        // Its `initialize` came, and nothing goes back.
        socket.next().await.unwrap().unwrap();
        let _ = tell.send(());
        while socket.next().await.is_some() {}
    });
    let bridge = Bridge {
        agent: "main".into(),
        endpoint: format!("http://127.0.0.1:{port}{}", super::super::ACP_PATH),
        ..Default::default()
    };
    let waiting = tokio::spawn(async move {
        exported(
            &bridge,
            link_agent_state_protocol::Kind::ALL.to_vec(),
            |_| true,
        )
        .await
    });
    asked.await.unwrap();
    // Its longest waits pass at once, with the harness silent.
    tokio::time::pause();
    let ended = tokio::time::timeout(std::time::Duration::from_secs(3600), waiting)
        .await
        .expect("it waited an hour")
        .unwrap();
    let why = format!("{:#}", ended.unwrap_err());
    assert!(why.contains("didn't answer"), "{why}");
}

/// A turn quiet for an hour while a tool it called runs, or while its
/// message waits behind another, is waited for: only its harness says when
/// it's over.
#[tokio::test]
async fn a_quiet_turn_is_waited_for() {
    use super::super::fake::{self, Turn};
    let (tell, asked) = oneshot::channel();
    let tell = Mutex::new(Some(tell));
    let harness = fake::serve_script(
        |_| {
            #[expect(
                clippy::disallowed_methods,
                reason = "a turn an hour long, its clock paused"
            )]
            let built = async {
                tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
                "Built.".to_string()
            };
            let call = ("run__command".into(), "run command cargo build".into());
            Turn::Working(vec![call], futures_util::stream::once(built).boxed())
        },
        |_| Vec::new(),
        move |_| {
            if let Some(tell) = tell.lock().unwrap().take() {
                let _ = tell.send(());
            }
        },
    )
    .await;
    let bridge = Bridge {
        agent: "main".into(),
        endpoint: harness.endpoint.clone(),
        ..Bridge::default()
    };
    let asking = tokio::spawn(async move {
        let (progress, _) = tokio::sync::watch::channel(crate::Progress::default());
        crate::ask(&bridge, "telegram:42", "Build it.", &progress).await
    });
    asked.await.unwrap();
    tokio::time::pause();
    assert_eq!(asking.await.unwrap().unwrap(), "Built.");
}

/// The methods of the first `lines` that `stream` asks, each but the last
/// answered, and its socket, still open.
async fn reads(
    stream: tokio::net::TcpStream,
    lines: usize,
) -> (
    Vec<String>,
    tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
) {
    let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
    let mut read = Vec::new();
    while read.len() < lines {
        let Some(Ok(Message::Text(line))) = socket.next().await else {
            break;
        };
        let asked: serde_json::Value = serde_json::from_str(&line).unwrap();
        read.push(asked["method"].as_str().unwrap().to_string());
        if read.len() < lines {
            let result = match read.len() {
                1 => serde_json::json!({"protocolVersion": 1}),
                _ => serde_json::json!({}),
            };
            let answer = serde_json::json!({"jsonrpc": "2.0", "id": asked["id"], "result": result});
            socket
                .send(Message::Text(answer.to_string().into()))
                .await
                .unwrap();
        }
    }
    (read, socket)
}

/// A harness that ends as its conversation is opened never had the message:
/// the next one is asked it. One that ends with the message may have begun
/// it, so nobody is asked again.
#[tokio::test]
async fn a_message_is_asked_again_only_of_a_harness_that_never_had_it() {
    for (cut_after, again) in [(1, true), (2, true), (3, false)] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let prompts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let had = prompts.clone();
        let harness = tokio::spawn(async move {
            // The first ends early; every one after, once it has the message.
            let mut lines = cut_after;
            while let Ok((stream, _)) = listener.accept().await {
                let (read, socket) = reads(stream, lines).await;
                drop(socket);
                lines = 3;
                if read.iter().any(|method| method == "session/prompt") {
                    had.fetch_add(1, Ordering::SeqCst);
                }
            }
        });
        let bridge = Bridge {
            agent: "main".into(),
            endpoint: format!("http://127.0.0.1:{port}{}", super::super::ACP_PATH),
            ..Bridge::default()
        };
        let asked = asked(
            &bridge,
            "telegram:42",
            "Hello",
            &[],
            Default::default(),
            Arc::default(),
        );
        let asked = tokio::time::timeout(std::time::Duration::from_secs(20), asked).await;
        // Each harness here ends without an answer.
        let why = match asked.expect("it's asked within seconds") {
            Ok(_) => panic!("nothing took it"),
            Err(why) => why,
        };
        // It has the message, so its asker is told that, never to ask again.
        let cut = why.downcast_ref::<Answered>().is_some_and(|why| why.cut);
        assert!(cut, "{why:#}");
        assert!(why.to_string().contains("has your message"), "{why:#}");
        assert_eq!(
            prompts.load(Ordering::SeqCst),
            1,
            "cut after {cut_after}, again: {again}: {why}"
        );
        harness.abort();
    }
}

/// A harness that takes a message and then nothing more, its connection
/// still open, is stuck: its asker hears so within minutes. One that has
/// the message may still finish it, so nobody is told to ask again.
#[tokio::test]
async fn a_stuck_harness_is_given_up_on() {
    for (lines, has_it) in [(1, false), (3, true)] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tell, stuck) = oneshot::channel();
        let harness = tokio::spawn(async move {
            let stream = loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                // A look whether it's up is answered, and let go.
                let mut head = [0u8; 4];
                stream.peek(&mut head).await.unwrap();
                if &head == b"HEAD" {
                    use tokio::io::AsyncWriteExt;
                    stream.write_all(b"HTTP/1.0 200 OK\r\n\r\n").await.unwrap();
                    continue;
                }
                break stream;
            };
            let (read, socket) = reads(stream, lines).await;
            assert_eq!(read.contains(&"session/prompt".to_string()), has_it);
            tell.send(()).unwrap();
            // It reads nothing from here on, and never closes.
            std::future::pending::<()>().await;
            drop(socket);
        });
        let bridge = Bridge {
            agent: "main".into(),
            endpoint: format!("http://127.0.0.1:{port}{}", super::super::ACP_PATH),
            ..Bridge::default()
        };
        let asking = tokio::spawn(async move {
            let (progress, _) = tokio::sync::watch::channel(crate::Progress::default());
            crate::ask(&bridge, "telegram:42", "Hello", &progress).await
        });
        stuck.await.unwrap();
        tokio::time::pause();
        let ended = tokio::time::timeout(std::time::Duration::from_secs(300), asking)
            .await
            .expect("a stuck harness is still waited for");
        let why = ended.unwrap().unwrap_err();
        assert!(format!("{why:#}").contains("stopped answering"), "{why:#}");
        let cut = why.downcast_ref::<Answered>().is_some_and(|why| why.cut);
        assert_eq!(cut, has_it, "{why:#}");
        tokio::time::resume();
        harness.abort();
    }
}

/// A harness that goes on asking and reads no answer is let go of. Its
/// answers are more than the socket itself holds: each names what was
/// asked.
#[tokio::test]
async fn a_harness_that_reads_no_answer_is_let_go() {
    use tokio::io::AsyncWriteExt;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let harness = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
        let asked = Message::Text(json_request(&"m".repeat(1000)).into());
        for _ in 0..10_000 {
            // Let go of: no more is taken.
            if socket.feed(asked.clone()).await.is_err() {
                return;
            }
        }
        if socket.get_mut().flush().await.is_ok() {
            std::future::pending::<()>().await;
        }
    });
    let bridge = Bridge {
        agent: "main".into(),
        endpoint: format!("http://127.0.0.1:{port}/acp"),
        ..Bridge::default()
    };
    let recover = recover(&bridge, Recover::default());
    let ended = tokio::time::timeout(std::time::Duration::from_secs(20), recover)
        .await
        .expect("every answer was held");
    let err = format!("{:#}", ended.unwrap_err());
    assert!(err.contains("reads no answer"), "{err}");
    harness.abort();
}

/// What was asked is limited in all, not only in how many answers.
#[test]
fn what_was_asked_has_a_limit_in_all() {
    let unread = Unread::default();
    unread.asked(&json_request("a")).unwrap();
    // As long as a line may be.
    unread.lines()[0].1 = crate::constants::ACP_LINE_MAX + 1;
    unread.asked(&json_request("a")).unwrap_err();
}

/// What an answer is owed for, and that each one sent makes room.
#[test]
fn answers_read_make_room() {
    let request = json_request("a");
    let (told, answer) = (
        r#"{"jsonrpc":"2.0","method":"a"}"#,
        r#"{"jsonrpc":"2.0","id":1,"result":null}"#,
    );
    let batch = format!("[{request},{told},{answer},1]");
    let owed = [
        (request.as_str(), 1),
        (told, 0),
        (answer, 0),
        (r#"{"id":1,"result":1,"error":2}"#, 0),
        ("not JSON", 1),
        (&batch, 2),
    ];
    for (line, owed) in owed {
        assert_eq!(asks(line), owed, "{line}");
    }
    let unread = Unread::default();
    for _ in 0..3 * crate::constants::ACP_UNREAD {
        unread.asked(&request).unwrap();
        unread.sent(&request);
        unread.sent(told);
        assert_eq!(unread.lines().len(), 1, "only an answer makes room");
        unread.sent(answer);
    }
    for _ in 0..crate::constants::ACP_UNREAD {
        unread.asked(&request).unwrap();
    }
    unread.asked(&request).unwrap_err();
}

fn json_request(method: &str) -> String {
    serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": method}).to_string()
}
