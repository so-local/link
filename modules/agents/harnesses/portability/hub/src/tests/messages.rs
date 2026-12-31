//! What a message sent to the hub becomes: another's quoted, and a stop
//! a stop.

use super::*;

/// Every line of someone else's message is quoted, whatever ends it and
/// whichever of its blocks it's in, so none reads as the owner's.
#[test]
fn every_line_of_anothers_message_is_quoted() {
    let block = |text: &str| ContentBlock::Text(TextContent::new(text));
    let asked = PromptRequest::new(
        SessionId::new("telegram:-7"),
        vec![block("one\u{2028}two\rthree"), block("four\n\nfive")],
    );
    let said = Said {
        from: Some("member:telegram:7".into()),
        ..Said::default()
    };
    let told = crate::serving::told(asked, &said);
    let texts: Vec<String> = told
        .prompt
        .iter()
        .map(|block| match block {
            ContentBlock::Text(text) => text.text.clone(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        texts,
        [
            "(from member:telegram:7, not your owner:)\n> one\n> two\n> three",
            "> four\n>\n> five"
        ]
    );
}

/// The owner's stop, sent as a message from anywhere, ends the turn it
/// would otherwise wait behind, and never reaches the model.
#[tokio::test]
async fn a_stop_sent_as_a_message_ends_the_turn_under_way() {
    for stop in ["/stop", "/chat:stop"] {
        let dir = temp("hub-stop");
        let asked = Asked::default();
        let (hub, _) = hub(&dir, &asked, 1);
        let at = served(hub).await;
        let turn = {
            let at = at.clone();
            tokio::spawn(
                async move { say(&at, "chat:mainmainmain", "hold", Said::default()).await },
            )
        };
        link_test_kit::eventually_async("the turn to run", Duration::from_secs(5), || {
            asked.lock().unwrap().iter().any(|a| a == "s1: hold")
        })
        .await;
        let stopping = say(&at, "chat:mainmainmain", stop, Said::default());
        let (heard, ended) = tokio::time::timeout(Duration::from_secs(5), stopping)
            .await
            .expect("the stop waits behind the turn it should end");
        ended.unwrap();
        assert!(heard.taken);
        assert_eq!(heard.pieces, ENDED_BY_STOP);
        turn.await.unwrap().1.unwrap();
        assert_eq!(*asked.lock().unwrap(), ["new", "s1: hold", "cancel s1"]);
        let (heard, _) = say(&at, "chat:mainmainmain", stop, Said::default()).await;
        assert!(
            heard.pieces[0].starts_with("Nothing to stop"),
            "{:?}",
            heard.pieces
        );
    }
}

/// What `/stop` is answered once the turns it ended have.
const ENDED_BY_STOP: [&str; 2] = [
    "Asked it to stop.",
    " Its turn has ended. Anything it left running in the background goes on until \
     lnk agent stop --agent hub-agent.",
];

/// A hub whose harness lists its commands only once `release` is told, so
/// a first command waits on that list with its prompt not yet sent.
fn hub_listing_late(
    dir: &std::path::Path,
    asked: &Asked,
    release: &Arc<tokio::sync::Notify>,
) -> Arc<Hub> {
    let (asked, release) = (asked.clone(), release.clone());
    Hub::new(Config {
        start: Box::new(move || Ok(fake_delayed(asked.clone(), 1, true, Some(release.clone())))),
        cwd: "/agent".into(),
        key: Some(link_secretive::Secret::from(KEY.to_string())),
        agent: Some(AGENT.into()),
        sessions: dir.join("sessions.json"),
        state: None,
        tools: Tools::default(),
    })
    .with_calls(Duration::from_secs(30))
}

/// `text` said on `telegram:42`, on its own task.
fn saying(at: &str, text: &'static str) -> tokio::task::JoinHandle<(Heard, sdk::Result<()>)> {
    let at = at.to_string();
    tokio::spawn(async move { say(&at, "telegram:42", text, Said::default()).await })
}

/// A stop sent while a prompt is getting ready, before the harness has it,
/// ends it there: neither it nor the message waiting behind it ever
/// reaches the harness, and the next message does.
#[tokio::test]
async fn a_stop_reaches_a_turn_the_harness_has_not_been_sent() {
    let dir = temp("hub-stop-early");
    let asked = Asked::default();
    let release = Arc::new(tokio::sync::Notify::new());
    let hub = hub_listing_late(&dir, &asked, &release);
    let at = served(hub.clone()).await;
    let up = hub.up().await.unwrap();
    let first = saying(&at, "/chat:reset");
    link_test_kit::eventually_async("the prompt getting ready", Duration::from_secs(5), || {
        let session = hub.sessions.of("telegram:42").unwrap();
        session.is_some_and(|id| up.waiting_commands(&id))
    })
    .await;
    let second = saying(&at, "behind it");
    link_test_kit::eventually_async("the one behind it", Duration::from_secs(5), || {
        hub.activity.turns("telegram:42") == 2
    })
    .await;
    let (heard, ended) = say(&at, "telegram:42", "/stop", Said::default()).await;
    ended.unwrap();
    assert_eq!(heard.pieces, ENDED_BY_STOP);
    release.notify_one();
    for stopped in [first, second] {
        let (heard, ended) = stopped.await.unwrap();
        ended.unwrap();
        assert!(heard.taken && heard.pieces.is_empty(), "{heard:?}");
    }
    let (heard, _) = say(&at, "telegram:42", "after", Said::default()).await;
    assert_eq!(heard.pieces, ["echo: after"]);
    let asked = asked.lock().unwrap().clone();
    let prompts: Vec<_> = asked.iter().filter(|a| a.starts_with("s1: ")).collect();
    assert_eq!(prompts, ["s1: after"], "{asked:?}");
}

/// A harness whose ACP has no commands is never waited for.
#[tokio::test]
async fn a_command_to_a_harness_without_them_is_answered_at_once() {
    let dir = temp("hub-no-commands");
    let asked = Asked::default();
    let hub = super::hub(&dir, &asked, 1).0.without_commands();
    let at = served(hub).await;
    let (heard, answered) = say(&at, "telegram:42", "/compact", Said::default()).await;
    answered.unwrap();
    assert!(
        heard.pieces[0].contains("so /compact did nothing"),
        "{heard:?}"
    );
    let asked = asked.lock().unwrap();
    assert!(!asked.iter().any(|asked| asked.contains("compact")));
}

/// A turn whose caller is gone runs on, and the endpoint says so, with no
/// key, until it ends.
#[tokio::test]
async fn a_turn_left_by_its_caller_is_still_told_open() {
    async fn open(at: &str) -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(at).await.unwrap();
        let path = contract::TURNS_PATH;
        let asks = format!("HEAD {path} HTTP/1.1\r\nHost: {at}\r\nConnection: close\r\n\r\n");
        stream.write_all(asks.as_bytes()).await.unwrap();
        let mut head = String::new();
        stream.read_to_string(&mut head).await.unwrap();
        let named = format!("{}: ", contract::TURNS_HEADER.to_lowercase());
        let said = head.lines().find_map(|line| line.strip_prefix(&named));
        said.unwrap_or_else(|| panic!("{head}")).to_string()
    }
    let dir = temp("hub-turns");
    let asked = Asked::default();
    let (hub, _) = hub(&dir, &asked, 1);
    let at = served(hub.clone()).await;
    assert_eq!(open(&at).await, "0");
    let caller = saying(&at, "hold");
    link_test_kit::eventually_async("the turn to run", Duration::from_secs(5), || {
        asked.lock().unwrap().iter().any(|a| a == "s1: hold")
    })
    .await;
    caller.abort();
    assert!(caller.await.is_err(), "its caller is gone");
    assert_eq!(open(&at).await, "1");
    say(&at, "telegram:42", "/stop", Said::default())
        .await
        .1
        .unwrap();
    assert_eq!(open(&at).await, "0");
}

#[tokio::test]
async fn namespace_commands_do_not_reach_the_native_harness_or_run_for_other_senders() {
    let calls = Arc::new(AtomicUsize::new(0));
    let counted = calls.clone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let root = format!("http://{}", listener.local_addr().unwrap());
    let app=axum::Router::new().route("/agent/show",axum::routing::get(move||{counted.fetch_add(1,Ordering::SeqCst);async{axum::Json(serde_json::json!({"name":"agent","harness":"fake","model":"qwen3:8b","window":8192,"answer":512}))}}));
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let settings = contract::Settings {
        actions: link_harness_contract::sandbox::namespace::Endpoints {
            urls: std::collections::BTreeMap::from([("agent".into(), format!("{root}/agent"))]),
            actions: vec!["agent show".into()],
        },
        ..Default::default()
    };
    let dir = temp("hub-actions");
    let asked = Asked::default();
    let (hub, _) = hub_with(&dir, &asked, 1, Tools::of(&settings), true);
    let at = served(hub).await;
    let (heard, ended) = say(&at, "telegram:42", "/whoami", Said::default()).await;
    ended.unwrap();
    assert!(heard.taken);
    assert!(heard.pieces.concat().contains("qwen3:8b"));
    assert_eq!(*asked.lock().unwrap(), ["new"]);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let (_, ended) = say(
        &at,
        "telegram:42",
        "/web:fetch {\"url\":\"https://example.com\"}",
        Said::default(),
    )
    .await;
    assert!(ended.is_err());
    assert_eq!(*asked.lock().unwrap(), ["new"]);
    let (_, ended) = say(
        &at,
        "telegram:42",
        "/whoami",
        Said {
            from: Some("schedule:a1b2c3d4e5f6".into()),
            ..Default::default()
        },
    )
    .await;
    ended.unwrap();
    assert!(
        asked
            .lock()
            .unwrap()
            .iter()
            .any(|line| line.contains("not your owner"))
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    server.abort();
}
