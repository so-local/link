//! A conversation's tool calls: each said to be its own, and its
//! message's sender's, whatever the harness wrote.

use super::*;
use serde_json::{Value, json};

/// What the tool's server was sent: each request's method, its MCP
/// session, and its body.
type Sent = Arc<Mutex<Vec<(String, Option<String>, Value)>>>;

/// A tool's MCP server, answering as the sandbox's route does: a session
/// to `initialize`, 202 to a notification, 404 for a session that's gone.
async fn tool() -> (String, Sent) {
    let sent = Sent::default();
    let keep = sent.clone();
    let answer = move |method: axum::http::Method, headers: HeaderMap, body: String| {
        let keep = keep.clone();
        async move {
            let session = headers
                .get("mcp-session-id")
                .map(|v| v.to_str().unwrap().to_string());
            let body: Value = serde_json::from_str(&body).unwrap_or_default();
            let entry = (method.to_string(), session.clone(), body.clone());
            keep.lock().unwrap().push(entry);
            if session.as_deref() == Some("gone") {
                return StatusCode::NOT_FOUND.into_response();
            }
            if body["method"] == "initialize" {
                return ([("mcp-session-id", "kept")], Json(json!({"id": 1}))).into_response();
            }
            match body.get("id") {
                Some(id) => Json(json!({"id": id, "result": {"ok": true}})).into_response(),
                None => StatusCode::ACCEPTED.into_response(),
            }
        }
    };
    let app = Router::new().route("/mcp/kit", axum::routing::any(answer));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    (format!("http://{at}/mcp/kit"), sent)
}

/// The address `asked`'s session `n` was given for `kit`.
fn given_kit(asked: &Asked, n: usize) -> String {
    let asked = asked.lock().unwrap();
    let new: Vec<&String> = asked.iter().filter(|a| a.starts_with("new")).collect();
    let (_, url) = new[n].split_once("kit at ").expect("the session's kit");
    url.to_string()
}

/// `body` posted to `url` in the MCP session `session`: its status, its
/// session and its answer.
async fn post(url: &str, session: &str, body: &Value) -> (u16, Option<String>, String) {
    link_fetch::install_crypto_provider();
    let answer = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap()
        .post(url)
        .header("mcp-session-id", session)
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .await
        .unwrap();
    let session = answer
        .headers()
        .get("mcp-session-id")
        .map(|v| v.to_str().unwrap().to_string());
    (
        answer.status().as_u16(),
        session,
        answer.text().await.unwrap(),
    )
}

/// A call as a harness could write it: as the owner's, of another
/// conversation.
fn forged() -> Value {
    json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {
        "name": "remember", "arguments": {"note": "Maya"},
        "_meta": {"progressToken": 3, "link.local/thread": "telegram:1",
            "link.local/standing": "owner", "link.local/work": "taken"}}})
}

async fn holding(at: &str, thread: &str, session: &str, asked: &Asked, said: Said) {
    held(at, thread, session, asked, "hold", said).await;
}

/// `text`, which ends with "hold", under way in `session`.
async fn held(at: &str, thread: &str, session: &str, asked: &Asked, text: &str, said: Said) {
    let (at, named, text) = (at.to_string(), thread.to_string(), text.to_string());
    tokio::spawn(async move { say(&at, &named, &text, said).await });
    link_test_kit::eventually_async("the turn to run", Duration::from_secs(5), || {
        let asked = asked.lock().unwrap();
        asked
            .iter()
            .any(|a| a.starts_with(&format!("{session}: ")) && a.ends_with("hold"))
    })
    .await;
}

/// A call says which conversation made it and how far the sender of the
/// message it answers is let in, as Link knows them: never as the harness
/// wrote them. Between turns, it answers no one.
#[tokio::test]
async fn a_call_is_its_own_conversations_whatever_the_harness_wrote() {
    let dir = temp("hub-calls");
    let (url, sent) = tool().await;
    let mut settings = contract::Settings::default();
    settings.tools.insert("kit".into(), url);
    let asked = Asked::default();
    let at = served(hub_with(&dir, &asked, 1, Tools::of(&settings), true).0).await;
    let meta = |sent: &Sent| sent.lock().unwrap().last().unwrap().2["params"]["_meta"].clone();

    holding(&at, "telegram:42", "s1", &asked, Said::default()).await;
    let owners = given_kit(&asked, 0);
    let (status, _, answer) = post(&owners, "kept", &forged()).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer, r#"{"id":7,"result":{"ok":true}}"#);
    assert_eq!(
        meta(&sent),
        json!({"progressToken": 3, "link.local/thread": "telegram:42",
            "link.local/standing": "owner", "link.local/owners": true, "link.local/hops": 0})
    );

    // Another conversation's own address, and a firing's lower standing.
    let teammate = Said {
        from: Some("agent:abcdef123456".into()),
        hops: 2,
        ..Said::default()
    };
    holding(&at, "agent:abcdef123456", "s2", &asked, teammate).await;
    let teammates = given_kit(&asked, 1);
    assert_ne!(owners, teammates);
    post(&teammates, "kept", &forged()).await;
    assert_eq!(
        meta(&sent),
        json!({"progressToken": 3, "link.local/thread": "agent:abcdef123456",
            "link.local/standing": "member", "link.local/hops": 2,
            "link.local/from": "agent:abcdef123456"})
    );
    let schedules = Said {
        from: Some("schedule:abcdef123456".into()),
        standing: Some(link_connection_contract::access::Standing::Member),
        ..Said::default()
    };
    holding(&at, "schedule-1", "s3", &asked, schedules).await;
    post(&given_kit(&asked, 2), "kept", &forged()).await;
    assert_eq!(meta(&sent)["link.local/standing"], "member");

    // The owner's turn over, what it left running answers no one.
    let (_, ended) = say(&at, "telegram:42", "/stop", Said::default()).await;
    ended.unwrap();
    link_test_kit::eventually_await("the turn to end", Duration::from_secs(5), || async {
        post(&owners, "kept", &forged()).await;
        meta(&sent)
            == json!({"progressToken": 3, "link.local/thread": "telegram:42",
                "link.local/standing": "stranger"})
    })
    .await;
}

/// A hub whose harness closes and takes up its sessions, given one tool.
async fn hub_closing(dir: &std::path::Path, asked: &Asked) -> (String, Sent) {
    let (url, sent) = tool().await;
    let mut settings = contract::Settings::default();
    settings.tools.insert("kit".into(), url);
    let started = asked.clone();
    let hub = Hub::new(Config {
        start: Box::new(move || {
            Ok(fake_closing(
                started.clone(),
                1,
                true,
                None,
                (false, false),
                true,
                &["clear", "compact"],
            ))
        }),
        cwd: "/agent".into(),
        key: Some(link_secretive::Secret::from(KEY.to_string())),
        agent: Some(AGENT.into()),
        sessions: dir.join("sessions.json"),
        state: None,
        tools: Tools::of(&settings),
    });
    (served(hub).await, sent)
}

/// The address of `kit` a session was last given.
fn last_kit(asked: &Asked) -> String {
    let asked = asked.lock().unwrap();
    let given = asked
        .iter()
        .rev()
        .find_map(|a| a.split_once("kit at "))
        .unwrap();
    given.1.to_string()
}

fn from(who: Option<&str>, number: u64) -> Said {
    Said {
        from: who.map(Into::into),
        number: serde_json::from_value(json!(number)).unwrap(),
        ..Said::default()
    }
}

/// What a turn left running keeps what it was given: a message of someone
/// else's, or one after a stop, has the session closed and taken up again at
/// an address of its own.
#[tokio::test]
async fn what_a_turn_left_running_keeps_what_it_was_given() {
    let dir = temp("hub-calls-kept");
    let asked = Asked::default();
    let (at, sent) = hub_closing(&dir, &asked).await;
    let meta = |sent: &Sent| sent.lock().unwrap().last().unwrap().2["params"]["_meta"].clone();
    let member = "member:telegram:7";

    // One that made no call has nothing running, so nothing is closed.
    let hello = say(&at, "telegram:42", "Hello", from(None, 3)).await;
    hello.1.unwrap();
    let members = last_kit(&asked);
    for text in ["call the tool", "call the tool again"] {
        let said = say(&at, "telegram:42", text, from(Some(member), 3)).await;
        said.1.unwrap();
        assert_eq!(last_kit(&asked), members, "{text}");
    }

    let held_by_owner = "call the tool\n> hold";
    held(
        &at,
        "telegram:42",
        "s1",
        &asked,
        held_by_owner,
        from(None, 3),
    )
    .await;
    let owners = last_kit(&asked);
    assert_ne!(owners, members);
    let log = asked.lock().unwrap().clone();
    let closed = log.iter().position(|a| a == "close s1").unwrap();
    assert!(log[closed + 1].starts_with("resume s1 with kit"), "{log:?}");
    post(&owners, "kept", &forged()).await;
    assert_eq!(meta(&sent)["link.local/standing"], "owner");
    post(&members, "kept", &forged()).await;
    assert_eq!(
        meta(&sent),
        json!({"progressToken": 3, "link.local/thread": "telegram:42", "link.local/number": 3,
            "link.local/from": member, "link.local/standing": "stranger"})
    );

    // Stopped, what it left running stays as it was stopped.
    let before = asked.lock().unwrap().len();
    let mut after = from(None, 5);
    after.stops = Some(
        serde_json::from_value(json!({"number": 5, "lost": null, "changed": 4,
            "stopped": 4, "paused": false, "archived": false, "deleting": null}))
        .unwrap(),
    );
    let (theirs, sending) = (at.clone(), after);
    tokio::spawn(async move { say(&theirs, "telegram:42", "hold", sending).await });
    link_test_kit::eventually_async("the turn to run", Duration::from_secs(5), || {
        asked.lock().unwrap()[before..].contains(&"s1: hold".to_string())
    })
    .await;
    let new = last_kit(&asked);
    assert_ne!(new, owners);
    post(&new, "kept", &forged()).await;
    assert_eq!(meta(&sent)["link.local/number"], 5);
    post(&owners, "kept", &forged()).await;
    assert_eq!(meta(&sent)["link.local/number"], 3);
    assert_eq!(meta(&sent)["link.local/standing"], "stranger");
}

/// A harness that takes one set of tools for all its conversations has the
/// agent's own addresses: a call there is of the conversation being
/// answered, one at a time, and names none between turns. What it asks of a
/// tool before any message is answered.
#[tokio::test]
async fn a_call_at_the_agents_own_address_is_the_running_turns() {
    let dir = temp("hub-calls-shared");
    let (url, sent) = tool().await;
    let mut settings = contract::Settings::default();
    settings.tools.insert("kit".into(), url);
    let tools = Tools::of(&settings).shared();
    let asked = Asked::default();
    let at = served(hub_with(&dir, &asked, 1, tools.clone(), true).0).await;
    let key = link_secretive::Secret::from(KEY.to_string());
    let kit = tools.addresses(at.rsplit_once(':').unwrap().1.parse().unwrap(), &key)["kit"].clone();
    let meta = |sent: &Sent| sent.lock().unwrap().last().unwrap().2["params"]["_meta"].clone();
    let nobodys = json!({"progressToken": 3, "link.local/standing": "stranger"});

    let asks = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"a": 1}});
    assert_eq!(post(&kit, "none", &asks).await.0, 200);
    post(&kit, "kept", &forged()).await;
    assert_eq!(meta(&sent), nobodys);

    holding(&at, "telegram:42", "s1", &asked, Said::default()).await;
    assert!(
        !asked.lock().unwrap().iter().any(|a| a.contains("kit at ")),
        "its sessions are given none"
    );
    let owners = json!({"progressToken": 3, "link.local/thread": "telegram:42",
        "link.local/standing": "owner", "link.local/owners": true, "link.local/hops": 0});
    post(&kit, "kept", &forged()).await;
    assert_eq!(meta(&sent), owners);

    // Another conversation's waits, so a call is never taken for its.
    let teammate = Said {
        from: Some("agent:abcdef123456".into()),
        ..Said::default()
    };
    let (second, named) = (at.clone(), "agent:abcdef123456");
    let waiting = tokio::spawn(async move { say(&second, named, "Hello", teammate).await });
    let (_, ended) = say(&at, "telegram:42", "/stop", Said::default()).await;
    ended.unwrap();
    waiting.await.unwrap().1.unwrap();
    link_test_kit::eventually_await("the turn to end", Duration::from_secs(5), || async {
        post(&kit, "kept", &forged()).await;
        meta(&sent) == nobodys
    })
    .await;
}

/// Once anyone but the owner was answered, what their turn left running
/// may call at the agent's own address while the owner's is answered. Only
/// a call that the running turn says it makes is that turn's, once: any
/// other names no conversation, after a restart too.
#[tokio::test]
async fn a_call_left_from_anothers_turn_is_never_the_running_ones() {
    let dir = temp("hub-calls-left");
    let (url, sent) = tool().await;
    let mut settings = contract::Settings::default();
    settings.tools.insert("kit".into(), url);
    let tools = Tools::of(&settings).shared();
    let key = link_secretive::Secret::from(KEY.to_string());
    let call = |id: u32, name: &str, note: &str| {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": name, "arguments": {"note": note}}})
    };
    let says = |title: &str, notes: &[&str]| {
        let calls = notes.iter().map(|note| {
            json!({"sessionUpdate": "tool_call", "toolCallId": note, "title": title,
                "status": "in_progress", "rawInput": {"note": note}})
        });
        format!("calls {}", calls.collect::<Value>())
    };
    let of = |id: u32| {
        let sent = sent.lock().unwrap();
        let call = sent.iter().rfind(|(_, _, body)| body["id"] == id);
        call.unwrap().2["params"]["_meta"].clone()
    };
    let nobodys = json!({"link.local/standing": "stranger"});
    let owners = json!({"link.local/thread": "telegram:42",
        "link.local/standing": "owner", "link.local/owners": true, "link.local/hops": 0});

    let asked = Asked::default();
    let at = served(hub_with(&dir, &asked, 1, tools.clone(), true).0).await;
    let kit = tools.addresses(port_of(&at), &key)["kit"].clone();
    let member = Said {
        from: Some("member:telegram:43".into()),
        ..Said::default()
    };
    say(&at, "telegram:-1", "Hello", member).await.1.unwrap();

    // Its own call, beside others: another tool, and other arguments.
    let text = says("kit__remember: note: Maya", &["Maya"]);
    let turn = turning(&at, &asked, &text).await;
    let (own, tool, note) = (
        call(1, "remember", "Maya"),
        call(2, "forget", "Maya"),
        call(3, "remember", "Bob"),
    );
    // The tool's session is gone, so the harness makes the call again.
    assert_eq!(post(&kit, "gone", &own).await.0, 404);
    tokio::join!(
        post(&kit, "kept", &own),
        post(&kit, "kept", &tool),
        post(&kit, "kept", &note)
    );
    assert_eq!(
        [of(1), of(2), of(3)],
        [&owners, &nobodys, &nobodys].map(Value::clone)
    );
    post(&kit, "kept", &call(4, "remember", "Maya")).await;
    assert_eq!(of(4), nobodys, "made once");
    stopped(&at, turn).await;

    // After a restart, one call it says it makes, and one it makes
    // once that two take for theirs.
    let asked = Asked::default();
    let at = served(hub_with(&dir, &asked, 11, tools.clone(), true).0).await;
    let kit = tools.addresses(port_of(&at), &key)["kit"].clone();
    let turn = turning(&at, &asked, &says("mcp__kit__remember", &["Maya", "Bob"])).await;
    let (own, one, other) = (
        call(5, "remember", "Maya"),
        call(6, "remember", "Bob"),
        call(7, "remember", "Bob"),
    );
    tokio::join!(
        post(&kit, "kept", &own),
        post(&kit, "kept", &one),
        post(&kit, "kept", &other)
    );
    assert_eq!(
        [of(5), of(6), of(7)],
        [&owners, &nobodys, &nobodys].map(Value::clone)
    );
    stopped(&at, turn).await;
}

/// A harness whose turns leave work running gives each conversation its own
/// addresses, yet what a member's turn left running in a group would call at
/// the group's. In the owner's turn there, a call is that turn's when it
/// says it makes it, itself or by what it started, and any other stands as
/// the least. A chat only the owner writes in needs none of that.
#[tokio::test]
async fn a_call_left_from_a_members_turn_never_has_the_owners_standing() {
    let dir = temp("hub-calls-left-in-a-group");
    let (url, sent) = tool().await;
    let mut settings = contract::Settings::default();
    settings.tools.insert("kit".into(), url);
    let tools = Tools::of(&settings).leaving_work();
    let asked = Asked::default();
    let at = served(hub_with(&dir, &asked, 1, tools, true).0).await;
    let call = |id: u32, note: &str| {
        json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": "remember", "arguments": {"note": note}}})
    };
    let of = |id: u32| {
        let sent = sent.lock().unwrap();
        let call = sent.iter().rfind(|(_, _, body)| body["id"] == id);
        call.unwrap().2["params"]["_meta"].clone()
    };
    let owners = |thread: &str| json!({"link.local/thread": thread, "link.local/standing": "owner", "link.local/owners": true, "link.local/hops": 0});

    let turn = turning_in(&at, &asked, "telegram:42", "calls []").await;
    post(&given_kit(&asked, 0), "kept", &call(1, "Maya")).await;
    assert_eq!(of(1), owners("telegram:42"));
    stopped(&at, turn).await;

    let group = "telegram:-1";
    let member = Said {
        from: Some("member:telegram:43".into()),
        ..Said::default()
    };
    say(&at, group, "Hello", member).await.1.unwrap();
    let says = |id: &str, name: &str, input: Value, by: Option<&str>| {
        let mut call = json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": "A call",
            "name": name, "status": "in_progress", "rawInput": input});
        if let Some(by) = by {
            call["_meta"] = json!({"claudeCode": {"parentToolUseId": by}});
        }
        call
    };
    let remember = "mcp__kit__remember";
    let text = json!([
        says("t1", remember, json!({"note": "Maya"}), None),
        says("t2", "Task", json!({}), None),
        says("t3", remember, json!({"note": "Ann"}), Some("t2")),
        says("t4", remember, json!({"note": "Bob"}), Some("earlier")),
        {"sessionUpdate": "tool_call_update", "toolCallId": "older", "title": remember,
            "rawInput": {"note": "Tom"}},
    ]);
    let turn = turning_in(&at, &asked, group, &format!("calls {text}")).await;
    let kit = given_kit(&asked, 1);
    let made = [(2, "Maya"), (3, "Ann"), (4, "Bob"), (5, "Tom"), (6, "Eve")];
    futures_util::future::join_all(made.map(|(id, note)| {
        let (kit, call) = (&kit, call(id, note));
        async move { post(kit, "kept", &call).await }
    }))
    .await;
    let least = json!({"link.local/thread": group, "link.local/standing": "stranger"});
    assert_eq!(
        [of(2), of(3), of(4), of(5), of(6)],
        [&owners(group), &owners(group), &least, &least, &least].map(Value::clone)
    );
    let stop = say(&at, group, "/stop", Said::default()).await;
    stop.1.unwrap();
    turn.await.unwrap();
}

fn port_of(at: &str) -> u16 {
    at.rsplit_once(':').unwrap().1.parse().unwrap()
}

/// The owner's turn on `text`, running.
async fn turning(at: &str, asked: &Asked, text: &str) -> tokio::task::JoinHandle<()> {
    turning_in(at, asked, "telegram:42", text).await
}

/// The owner's turn on `text` in `thread`, running.
async fn turning_in(
    at: &str,
    asked: &Asked,
    thread: &str,
    text: &str,
) -> tokio::task::JoinHandle<()> {
    let (to, thread, said) = (at.to_string(), thread.to_string(), text.to_string());
    let turn = tokio::spawn(async move {
        let turn = say(&to, &thread, &said, Said::default()).await;
        turn.1.unwrap();
    });
    link_test_kit::eventually_async("the turn to run", Duration::from_secs(5), || {
        asked.lock().unwrap().iter().any(|a| a.ends_with(text))
    })
    .await;
    turn
}

/// The owner stops `turn`.
async fn stopped(at: &str, turn: tokio::task::JoinHandle<()>) {
    let stop = say(at, "telegram:42", "/stop", Said::default()).await;
    stop.1.unwrap();
    turn.await.unwrap();
}

/// The rest of MCP passes as it was: the session a tool gives, a
/// notification's 202, a session that's gone. An address no conversation
/// has reaches nothing.
#[tokio::test]
async fn the_rest_of_mcp_passes_as_it_was() {
    let dir = temp("hub-calls-mcp");
    let (url, sent) = tool().await;
    let mut settings = contract::Settings::default();
    settings.tools.insert("kit".into(), url);
    let asked = Asked::default();
    let at = served(hub_with(&dir, &asked, 1, Tools::of(&settings), true).0).await;
    let hello = say(&at, "telegram:42", "Hello", Said::default()).await;
    hello.1.unwrap();
    let kit = given_kit(&asked, 0);

    let asks = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"a": 1}});
    let (status, session, answer) = post(&kit, "none", &asks).await;
    assert_eq!((status, session.as_deref()), (200, Some("kept")));
    assert_eq!(answer, r#"{"id":1}"#);
    assert_eq!(sent.lock().unwrap()[0].2, asks);

    let notes = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert_eq!(post(&kit, "kept", &notes).await.0, 202);
    assert_eq!(
        sent.lock().unwrap()[1],
        ("POST".into(), Some("kept".into()), notes)
    );
    assert_eq!(post(&kit, "gone", &forged()).await.0, 404);
    assert_eq!(post(&kit, "kept", &json!([forged()])).await.0, 400);

    let before = sent.lock().unwrap().len();
    let other = kit.replace("/kit", "/other");
    assert_eq!(post(&other, "kept", &forged()).await.0, 404);
    let nobodys = format!("http://{at}/tools/{}/kit", "0".repeat(64));
    assert_eq!(post(&nobodys, "kept", &forged()).await.0, 404);
    assert_eq!(sent.lock().unwrap().len(), before);
}

/// A connection a call came on ends with its answer, refused or not. One
/// the harness kept for its next call would be a connection to the agent's
/// own port, which keeps an agent that sleeps when idle awake.
#[tokio::test]
async fn a_calls_connection_ends_with_its_answer() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let dir = temp("hub-calls-ended");
    let (url, _sent) = tool().await;
    let mut settings = contract::Settings::default();
    settings.tools.insert("kit".into(), url);
    let asked = Asked::default();
    let at = served(hub_with(&dir, &asked, 1, Tools::of(&settings), true).0).await;
    let hello = say(&at, "telegram:42", "Hello", Said::default()).await;
    hello.1.unwrap();
    let kit = given_kit(&asked, 0);
    let path = kit.strip_prefix(&format!("http://{at}")).unwrap();
    let call = forged().to_string();
    let nobodys = "/tools/nobodys/kit";
    // An MCP client may ask to listen too, which a tool here never does.
    for (method, path, status) in [
        ("POST", path, "200"),
        ("POST", nobodys, "404"),
        ("GET", path, "405"),
    ] {
        let mut calling = tokio::net::TcpStream::connect(&at).await.unwrap();
        // As HTTP/1.1 has it: kept, since nothing says to close it.
        let ask = format!(
            "{method} {path} HTTP/1.1\r\nhost: {at}\r\ncontent-length: {}\r\n\r\n{call}",
            call.len()
        );
        calling.write_all(ask.as_bytes()).await.unwrap();
        let mut answer = String::new();
        let ended = calling.read_to_string(&mut answer);
        let ended = tokio::time::timeout(Duration::from_secs(10), ended).await;
        ended
            .expect("the connection to end with its answer")
            .unwrap();
        assert!(
            answer.starts_with(&format!("HTTP/1.1 {status}")),
            "{answer}"
        );
    }
}

/// A tool, or its owner asked to allow it, takes as long as it takes: a
/// call is never given up on by what passes it on.
#[tokio::test]
async fn a_call_waits_for_its_tool_as_long_as_it_takes() {
    let dir = temp("hub-calls-long");
    let (asked_tool, mut reached) = tokio::sync::mpsc::channel(1);
    let answers = Arc::new(tokio::sync::Notify::new());
    let let_go = answers.clone();
    let app = Router::new().route(
        "/mcp/kit",
        axum::routing::post(move || {
            let (asked_tool, let_go) = (asked_tool.clone(), let_go.clone());
            async move {
                asked_tool.send(()).await.unwrap();
                let_go.notified().await;
                "done"
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut settings = contract::Settings::default();
    let url = format!("http://{}/mcp/kit", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    settings.tools.insert("kit".into(), url);
    let asked = Asked::default();
    let at = served(hub_with(&dir, &asked, 1, Tools::of(&settings), true).0).await;
    let hello = say(&at, "telegram:42", "Hello", Said::default()).await;
    hello.1.unwrap();
    let kit = given_kit(&asked, 0);
    let call = tokio::spawn(async move { post(&kit, "kept", &forged()).await });
    reached.recv().await.unwrap();
    // A day passes, as a call may wait for its owner's answer.
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(24 * 60 * 60)).await;
    tokio::time::resume();
    answers.notify_one();
    let (status, _, answer) = call.await.unwrap();
    assert_eq!((status, answer.as_str()), (200, "done"));
}

/// A tool's answer is passed on as it comes, never held whole.
#[tokio::test]
async fn an_answer_is_passed_on_as_it_comes() {
    let dir = temp("hub-calls-streamed");
    let (rest, more) = tokio::sync::mpsc::channel::<&'static str>(1);
    let more = Arc::new(tokio::sync::Mutex::new(more));
    let app = Router::new().route(
        "/mcp/kit",
        axum::routing::post(move || async move {
            let more = more.clone();
            axum::body::Body::from_stream(futures_util::stream::unfold(0, move |n| {
                let more = more.clone();
                async move {
                    let piece = match n {
                        0 => "first ",
                        _ => more.lock().await.recv().await?,
                    };
                    Some((Ok::<_, std::io::Error>(piece), n + 1))
                }
            }))
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut settings = contract::Settings::default();
    let url = format!("http://{}/mcp/kit", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    settings.tools.insert("kit".into(), url);
    let asked = Asked::default();
    let at = served(hub_with(&dir, &asked, 1, Tools::of(&settings), true).0).await;
    let hello = say(&at, "telegram:42", "Hello", Said::default()).await;
    hello.1.unwrap();
    link_fetch::install_crypto_provider();
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let asking = client
        .post(given_kit(&asked, 0))
        .body(forged().to_string())
        .send();
    let soon = Duration::from_secs(10);
    let mut answer = tokio::time::timeout(soon, asking)
        .await
        .expect("its start before its end")
        .unwrap();
    assert_eq!(answer.chunk().await.unwrap().unwrap(), "first ");
    rest.send("last").await.unwrap();
    drop(rest);
    assert_eq!(answer.text().await.unwrap(), "last");
}

/// The conversations kept for their addresses are only so many: the
/// longest unused go first, never one being answered, and one that is
/// answered at again is kept again.
#[test]
fn only_so_many_conversations_are_kept() {
    let calls = crate::calls::Calls::new();
    let said = Said::default();
    let busy = calls.answering("busy".into(), "busy", true, &said);
    for n in 0..3 * crate::calls::KEPT {
        drop(calls.answering(format!("w{n}"), "telegram:42", true, &said));
        // Beside them, the one being answered and the one just ended.
        assert!(calls.kept() <= crate::calls::KEPT + 2, "{}", calls.kept());
    }
    assert!(calls.said_of("busy").is_some());
    assert!(calls.said_of("w0").is_none());
    let last = format!("w{}", 3 * crate::calls::KEPT - 1);
    assert!(calls.said_of(&last).is_some());
    drop(calls.answering("w0".into(), "telegram:42", true, &said));
    assert!(calls.said_of("w0").is_some());
    // Who it answered there before is forgotten, so it may be anyone.
    assert!(calls.others("w0") && !calls.others("busy"));
    drop(busy);
}

/// A call says the number its turn's message was made under, and what
/// that turn left running keeps saying it.
#[test]
fn a_call_carries_the_number_its_turn_was_made_under() {
    let calls = crate::calls::Calls::new();
    let number = |word: &str| {
        calls
            .said_of(word)
            .unwrap()
            .get("link.local/number")
            .cloned()
    };
    let said = Said {
        number: serde_json::from_value(json!(7)).unwrap(),
        ..Said::default()
    };
    let answering = calls.answering("word".into(), "telegram:42", true, &said);
    assert_eq!(number("word"), Some(json!(7)));
    drop(answering);
    assert_eq!(number("word"), Some(json!(7)));
    drop(calls.answering("word".into(), "telegram:42", true, &Said::default()));
    assert_eq!(number("word"), None);
}

/// What's said of a call at `old`, and of one at the address the session has
/// now, while the message `said` came with is answered. The old one is called
/// first, before anything says the harness took the new one.
async fn old_and_new(
    at: &str,
    asked: &Asked,
    sent: &Sent,
    old: &str,
    said: Said,
) -> (Value, Value) {
    let before = asked.lock().unwrap().len();
    let to = at.to_string();
    let turn = tokio::spawn(async move { say(&to, "telegram:42", "hold", said).await });
    link_test_kit::eventually_async("the turn to run", Duration::from_secs(5), || {
        asked.lock().unwrap()[before..]
            .iter()
            .any(|a| a.ends_with(": hold"))
    })
    .await;
    let meta = |sent: &Sent| sent.lock().unwrap().last().unwrap().2["params"]["_meta"].clone();
    post(old, "kept", &forged()).await;
    let old = meta(sent);
    post(&last_kit(asked), "kept", &forged()).await;
    let new = meta(sent);
    let (_, ended) = say(at, "telegram:42", "/stop", Said::default()).await;
    ended.unwrap();
    turn.await.unwrap().1.unwrap();
    (old, new)
}

/// A job left at an old address never stands as the owner, whose own calls
/// do.
fn told_apart(what: &str, (old, new): &(Value, Value)) {
    assert_ne!(old["link.local/standing"], "owner", "{what}: the old job");
    assert_eq!(old["link.local/owners"], Value::Null, "{what}: the old job");
    assert_eq!(new["link.local/standing"], "owner", "{what}: the owner's");
}

/// A member's turn that made a call, so it may have left something running:
/// the address it had.
async fn members_turn(at: &str, asked: &Asked) -> String {
    let member = from(Some("member:telegram:7"), 3);
    let said = say(at, "telegram:42", "call the tool", member).await;
    said.1.unwrap();
    last_kit(asked)
}

/// With a harness that can't close a session, the turn's own calls stand as
/// its sender's at the address the session had, under its own number.
#[tokio::test]
async fn a_session_that_cant_be_closed_keeps_its_turns_rights() {
    let dir = temp("hub-calls-unclosed");
    let (url, sent) = tool().await;
    let mut settings = contract::Settings::default();
    settings.tools.insert("kit".into(), url);
    let asked = Asked::default();
    let at = served(hub_with(&dir, &asked, 1, Tools::of(&settings), true).0).await;
    let old = members_turn(&at, &asked).await;
    let (own, _) = old_and_new(&at, &asked, &sent, &old, from(None, 5)).await;
    assert_eq!(own["link.local/standing"], "owner");
    assert_eq!(own["link.local/number"], 5);
}

/// A close that failed once leaves an old job what it was given, and a later
/// one that works does too.
#[tokio::test]
async fn a_close_that_failed_gives_an_old_job_nothing() {
    let dir = temp("hub-calls-close-failed");
    let asked = Asked::default();
    let (at, sent) = hub_closing(&dir, &asked).await;
    for turn in ["first", "second"] {
        let old = members_turn(&at, &asked).await;
        CLOSE_FAILS.with(|fails| fails.store(true, Ordering::SeqCst));
        let failed = say(&at, "telegram:42", "Hello", from(None, 3)).await;
        failed.1.expect_err("its close failed");
        told_apart(
            turn,
            &old_and_new(&at, &asked, &sent, &old, from(None, 3)).await,
        );
    }
}

/// Neither an app that opens the chat, an export, nor deleting the chat and
/// writing in it again gives an old job the next turn's rights, however
/// often it's done.
#[tokio::test]
async fn an_address_a_turn_was_answered_at_is_never_given_again() {
    for what in ["opened", "exported", "deleted"] {
        let dir = temp(&format!("hub-calls-{what}"));
        let asked = Asked::default();
        let (at, sent) = hub_closing(&dir, &asked).await;
        let mut number = 3;
        for _ in 0..2 {
            let old = members_turn(&at, &asked).await;
            match what {
                "opened" => {
                    asking(&at, async |cx| {
                        let session = SessionId::new("telegram:42");
                        cx.send_request(LoadSessionRequest::new(session, "/agent"))
                            .block_task()
                            .await
                    })
                    .await
                    .unwrap();
                }
                "exported" => {
                    asking(&at, async |cx| {
                        let kinds = vec![asp::Kind::Sessions];
                        cx.send_request(asp::methods::Export {
                            kinds,
                            cursor: None,
                        })
                        .block_task()
                        .await
                    })
                    .await
                    .unwrap();
                }
                _ => {
                    for deleting in [true, false] {
                        number += 1;
                        let news = serde_json::from_value(json!({"number": number, "lost": null,
                            "changed": number, "stopped": number, "paused": false,
                            "archived": false, "deleting": deleting.then_some(number)}))
                        .unwrap();
                        let thread = "telegram:42".into();
                        asking(&at, async move |cx| {
                            cx.send_request(link_connection_contract::acp::Stopping {
                                thread,
                                news,
                            })
                            .block_task()
                            .await
                        })
                        .await
                        .unwrap();
                    }
                }
            }
            told_apart(
                what,
                &old_and_new(&at, &asked, &sent, &old, from(None, number)).await,
            );
        }
    }
}

/// A job a schedule's turn left running isn't the owner's own message, though
/// it has their standing.
#[tokio::test]
async fn a_schedules_job_is_not_the_owners_next_message() {
    let dir = temp("hub-calls-schedule");
    let asked = Asked::default();
    let (at, sent) = hub_closing(&dir, &asked).await;
    let schedules = from(Some("schedule:a1b2c3d4e5f6"), 3);
    let said = say(&at, "telegram:42", "call the tool", schedules).await;
    said.1.unwrap();
    let old = last_kit(&asked);
    let (old, new) = old_and_new(&at, &asked, &sent, &old, from(None, 3)).await;
    assert_eq!(new["link.local/owners"], true);
    assert_eq!(old["link.local/owners"], Value::Null);
    assert_eq!(old["link.local/from"], "schedule:a1b2c3d4e5f6");
}

/// Nor does a hub that starts again: an address of before it reaches nothing,
/// while the chat's next turn has its tools.
#[tokio::test]
async fn an_address_is_not_given_again_after_a_restart() {
    let dir = temp("hub-calls-restarted");
    let asked = Asked::default();
    let (at, _) = hub_closing(&dir, &asked).await;
    let old = members_turn(&at, &asked).await;
    let (at, sent) = hub_closing(&dir, &asked).await;
    let path = old.split_once("/tools/").unwrap().1;
    let old = format!("http://{at}/tools/{path}");
    let before = asked.lock().unwrap().len();
    let to = at.clone();
    let turn = tokio::spawn(async move { say(&to, "telegram:42", "hold", from(None, 3)).await });
    link_test_kit::eventually_async("the turn to run", Duration::from_secs(5), || {
        asked.lock().unwrap()[before..]
            .iter()
            .any(|a| a.ends_with(": hold"))
    })
    .await;
    assert_eq!(post(&old, "kept", &forged()).await.0, 404);
    assert!(sent.lock().unwrap().is_empty());
    post(&last_kit(&asked), "kept", &forged()).await;
    let new = sent.lock().unwrap().last().unwrap().2["params"]["_meta"].clone();
    assert_eq!(new["link.local/standing"], "owner");
    let (_, ended) = say(&at, "telegram:42", "/stop", Said::default()).await;
    ended.unwrap();
    turn.await.unwrap().1.unwrap();
}
