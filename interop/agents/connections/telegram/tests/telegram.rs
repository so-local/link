//! `lnk agent connect telegram` against a fake Bot API: the token is checked with
//! getMe, older messages are skipped, and the first person to send the bot
//! the one-time code in a private chat becomes the only one allowed.

link_test_kit::program!(system);

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    routing::get,
};
use serde_json::{Value, json};

#[derive(Clone, Default)]
struct Bot {
    /// Offsets getUpdates was called with.
    offsets: Arc<Mutex<Vec<String>>>,
}

async fn api(
    State(bot): State<Bot>,
    Path((token, method)): Path<(String, String)>,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Json<Value> {
    // Another program polls this one.
    if token == "bot654321:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDbusy" && method == "getUpdates" {
        return Json(json!({"ok": false, "error_code": 409,
            "description": "Conflict: terminated by other getUpdates request"}));
    }
    if token != "bot123456:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw" {
        return Json(json!({"ok": false, "error_code": 401, "description": "Unauthorized"}));
    }
    match method.as_str() {
        "getMe" => Json(json!({"ok": true, "result": {"username": "my_ai_bot"}})),
        "getUpdates" => {
            let offset = query.get("offset").cloned().unwrap_or_default();
            bot.offsets.lock().unwrap().push(offset.clone());
            let result = match offset.as_str() {
                // The latest update: an old message from someone else.
                "-1" => {
                    json!([{"update_id": 7, "message": {"from": {"id": 666, "first_name": "Old"}}}])
                }
                "8" => json!([
                    // A bot, a stranger with a message holding the code
                    // among others (trying many at once), the code in a
                    // group, and then the owner, with it.
                    {"update_id": 8, "message": {"from": {"id": 99, "is_bot": true, "first_name": "Bot"},
                        "chat": {"type": "private"}, "text": "/start K7Q2M9XA"}},
                    {"update_id": 9, "message": {"from": {"id": 13, "first_name": "Eve"},
                        "chat": {"type": "private"}, "text": "AAK7Q2M9XAZZ"}},
                    {"update_id": 10, "message": {"from": {"id": 14, "first_name": "Mallory"},
                        "chat": {"type": "group"}, "text": "K7Q2M9XA"}},
                    {"update_id": 11, "message": {"from": {"id": 42, "first_name": "Dana"},
                        "chat": {"type": "private"}, "text": "/start k7q2m9xa"}},
                ]),
                _ => json!([]),
            };
            Json(json!({"ok": true, "result": result}))
        }
        _ => Json(json!({"ok": false, "description": "no such method"})),
    }
}

#[tokio::test]
async fn whoever_sends_the_code_becomes_the_owner() {
    let bot = Bot::default();
    let app = Router::new()
        .route("/{token}/{method}", get(api))
        .with_state(bot.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    // SAFETY: the only test in this binary; nothing else reads the environment.
    unsafe {
        std::env::set_var("LNK_TELEGRAM_API", format!("http://{addr}"));
        std::env::set_var("NO_PROXY", "*");
    }

    use link_telegram as telegram;
    let token = concat!("1234", "56:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw");
    assert_eq!(telegram::bot_name(token).await.unwrap(), "my_ai_bot");
    let err = telegram::bot_name(concat!("1234", "56:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsXX"))
        .await
        .unwrap_err();
    assert!(err.to_string().contains("Unauthorized"), "{err}");
    assert!(link_connection_contract::token_refused(&err), "{err:#}");

    // Only one program may read a bot's messages.
    assert_eq!(telegram::bot_id(token), Some(123456));
    assert_eq!(telegram::polled_elsewhere(token).await.unwrap(), None);
    assert_eq!(
        telegram::polled_elsewhere(concat!("6543", "21:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDbusy"))
            .await
            .unwrap(),
        Some(telegram::Elsewhere::Polled)
    );
    // One found only while the code is waited for, since Telegram lets
    // the newest poll in and refuses the one before it.
    let busy = telegram::owner(
        concat!("6543", "21:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDbusy"),
        "K7Q2M9XA",
        Duration::from_secs(10),
    )
    .await
    .unwrap_err();
    assert_eq!(
        busy.downcast_ref::<telegram::Elsewhere>(),
        Some(&telegram::Elsewhere::Polled),
        "{busy:#}"
    );
    bot.offsets.lock().unwrap().clear();

    let (id, name) = telegram::owner(token, "K7Q2M9XA", Duration::from_secs(10))
        .await
        .unwrap();
    assert_eq!((id, name.as_str()), (42, "Dana"));
    // It skipped the old message, and acknowledged Dana's.
    assert_eq!(*bot.offsets.lock().unwrap(), ["-1", "8", "12"]);
}

/// What a bot whose bridge is stopped is asked: its updates, handed out
/// once, and what it sent.
#[derive(Clone, Default)]
struct Stopped {
    updates: Arc<Mutex<Vec<Value>>>,
    sent: Arc<Mutex<Vec<(i64, String)>>>,
    /// Told once it said it's stopping, and when it polls after that.
    stopping: Arc<tokio::sync::Notify>,
    polled: Arc<tokio::sync::Notify>,
    /// The offset it said it had taken to, waiting for nothing.
    taken: Arc<Mutex<Vec<i64>>>,
    /// How often it polled once it said so.
    read_on: Arc<Mutex<usize>>,
}

async fn stopped_api(
    State(bot): State<Stopped>,
    Path((_, method)): Path<(String, String)>,
    body: axum::body::Bytes,
) -> Json<Value> {
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    let result = match method.as_str() {
        "getMe" => json!({"id": 123456, "username": "my_ai_bot"}),
        "getUpdates" if body["timeout"] == 0 => {
            let taken = body["offset"].as_i64().unwrap();
            bot.taken.lock().unwrap().push(taken);
            json!([])
        }
        "getUpdates" => {
            if !bot.sent.lock().unwrap().is_empty() {
                *bot.read_on.lock().unwrap() += 1;
                bot.polled.notify_one();
                std::future::pending::<()>().await;
            }
            let updates = std::mem::take(&mut *bot.updates.lock().unwrap());
            if updates.is_empty() {
                // Nothing more comes before it's stopping, as a long poll
                // waits: then a program that reads on polls again.
                bot.stopping.notified().await;
            }
            json!(updates)
        }
        "sendMessage" => {
            let said = body["text"].as_str().unwrap().to_string();
            let chat = body["chat_id"].as_i64().unwrap();
            bot.sent.lock().unwrap().push((chat, said));
            bot.stopping.notify_waiters();
            // Long enough for a program that reads on to do so.
            let polled = bot.polled.notified();
            if tokio::time::timeout(Duration::from_millis(300), polled)
                .await
                .is_ok()
            {
                eprintln!("it polled again as it stopped");
            }
            json!({"message_id": 1})
        }
        _ => json!(true),
    };
    Json(json!({"ok": true, "result": result}))
}

/// A bridge asked to stop, by its stdin closing or a signal, reads no
/// more, tells each person what became of their messages, and ends: one
/// that waits is to be sent again, and one its harness has is answered
/// later where the harness keeps the answer, or may be half done.
#[tokio::test]
async fn whoever_waits_is_told_when_it_stops() {
    use link_connection_contract::acp::fake;
    const GROUP: i64 = -1001;
    for (keeps, signaled) in [(false, false), (false, true), (true, false)] {
        let bot = Stopped::default();
        let message = |id: i64, from: i64, chat: i64, text: &str| {
            let (kind, entities) = match chat < 0 {
                true => (
                    "supergroup",
                    json!([{"type": "mention", "offset": 0, "length": 10}]),
                ),
                false => ("private", json!([])),
            };
            json!({"update_id": id, "message": {"message_id": id, "text": text,
                "from": {"id": from, "is_bot": false, "first_name": "Dana"},
                "chat": {"id": chat, "type": kind}, "entities": entities}})
        };
        *bot.updates.lock().unwrap() = vec![
            message(1, 42, 42, "first"),
            message(2, 42, 42, "second"),
            message(3, 42, 42, "third"),
            message(4, 13, GROUP, "@my_ai_bot first"),
            message(5, 13, GROUP, "@my_ai_bot second"),
        ];
        let app = Router::new()
            .route("/{token}/{method}", axum::routing::any(stopped_api))
            .with_state(bot.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });
        // A harness that never answers: one message of each chat is with it.
        let harness = fake::serve_script(
            |_| fake::Turn::once(std::future::pending()),
            |_| Vec::new(),
            |_| {},
        )
        .await;
        let home = link_test_kit::TempDir::new("telegram-stopped");
        let bridge = json!({"agent": "main", "endpoint": harness.endpoint,
            "settings": {"bot_token": concat!("1234", "56:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw"),
                "allowed_users": [42]},
            "recover": keeps, "shared": [GROUP.to_string()], "state": home.join("state")});
        let (child, stdin) = bridge_on(&home, addr, bridge);
        link_test_kit::wait::eventually_async(
            "both chats' first messages asked",
            Duration::from_secs(20),
            || harness.asked.lock().unwrap().len() == 2,
        )
        .await;
        let held = match signaled {
            true => {
                child.terminate();
                Some(stdin)
            }
            false => {
                drop(stdin);
                None
            }
        };
        link_test_kit::wait::eventually_async("it to end", Duration::from_secs(20), || {
            child.try_status().unwrap().is_some()
        })
        .await;
        drop(held);
        // Telegram gives the next bridge none of them again.
        assert_eq!(*bot.taken.lock().unwrap(), [6]);
        let mut sent = bot.sent.lock().unwrap().clone();
        sent.sort();
        let begun = "I'm stopping before I finished your message. Some of it may be done \
                     already: ask me when I'm back.";
        let later = "I'm stopping, so what you sent after the message I was on wasn't \
                     answered. Send that again when I'm back.";
        let each = match keeps {
            true => vec![later],
            false => vec![begun, later],
        };
        let mut expected: Vec<(i64, String)> = [GROUP, 42]
            .iter()
            .flat_map(|chat| each.iter().map(|said| (*chat, said.to_string())))
            .collect();
        expected.sort();
        assert_eq!(sent, expected, "keeps: {keeps}, signaled: {signaled}");
        assert_eq!(*bot.read_on.lock().unwrap(), 0, "it read on");
    }
}

/// A bot whose updates Telegram gives until it's asked for later ones, as
/// it does, but that never gets that word: its bridge is killed first.
#[derive(Clone, Default)]
struct Killed {
    updates: Arc<Mutex<Vec<Value>>>,
    sent: Arc<Mutex<Vec<String>>>,
    /// What it answers a message that starts with the first, instead.
    fails: Arc<Mutex<Option<(char, Value)>>>,
    failed: Arc<Mutex<usize>>,
}

async fn killed_api(
    State(bot): State<Killed>,
    Path((_, method)): Path<(String, String)>,
    body: axum::body::Bytes,
) -> Json<Value> {
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    let result = match method.as_str() {
        "getMe" => json!({"id": 123456, "username": "my_ai_bot"}),
        // Its first poll says no offset; the next is lost with the bridge.
        "getUpdates" if body.get("offset").is_none() => json!(*bot.updates.lock().unwrap()),
        "getUpdates" => std::future::pending().await,
        "sendMessage" if body["chat_id"] == -77 => {
            return Json(json!({"ok": false, "error_code": 400,
                "description": "Bad Request: group chat was upgraded to a supergroup chat",
                "parameters": {"migrate_to_chat_id": -1001}}));
        }
        "sendMessage" => {
            let said = body["text"].as_str().unwrap().to_string();
            if let Some((start, answer)) = &*bot.fails.lock().unwrap()
                && said.starts_with(*start)
            {
                *bot.failed.lock().unwrap() += 1;
                return Json(answer.clone());
            }
            bot.sent.lock().unwrap().push(said);
            json!({"message_id": 1})
        }
        _ => json!(true),
    };
    Json(json!({"ok": true, "result": result}))
}

/// A bridge that's killed right after it read its messages, which Telegram
/// then gives again: the harness gets each once, and whoever's it had is
/// told.
#[tokio::test]
async fn a_killed_bridge_answers_each_message_once() {
    use link_connection_contract::acp::fake;
    let message = |id: i64, from: i64, text: &str| {
        json!({"update_id": id, "message": {"message_id": id, "text": text,
            "from": {"id": from, "is_bot": false, "first_name": "Dana"},
            "chat": {"id": from, "type": "private"}}})
    };
    let bot = Killed::default();
    *bot.updates.lock().unwrap() = vec![
        message(1, 42, "first"),
        message(2, 42, "second"),
        message(3, 43, "hello"),
        message(4, 43, "from one denied later"),
    ];
    let app = Router::new()
        .route("/{token}/{method}", axum::routing::any(killed_api))
        .with_state(bot.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    // It answers only what the first bridge never handed on.
    let harness = fake::serve_script(
        |asked| match asked.text.as_str() {
            "first" | "hello" => fake::Turn::once(std::future::pending()),
            _ => fake::Turn::once(std::future::ready("Answered.".to_string())),
        },
        |_| Vec::new(),
        |_| {},
    )
    .await;
    let home = link_test_kit::TempDir::new("telegram-killed");
    std::fs::create_dir(home.join("state")).unwrap();
    let start = |allowed: &[i64]| {
        let bridge = json!({"agent": "main", "endpoint": harness.endpoint,
            "settings": {"bot_token": concat!("1234", "56:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw"),
                "allowed_users": allowed},
            "state": home.join("state")});
        bridge_on(&home, addr, bridge)
    };
    let asked = || -> Vec<String> {
        let mut asked: Vec<String> = (harness.asked.lock().unwrap().iter())
            .map(|asked| asked.text.clone())
            .collect();
        asked.sort();
        asked
    };
    let (mut first, _stdin) = start(&[42, 43]);
    link_test_kit::wait::eventually_async("two asked", Duration::from_secs(20), || {
        asked().len() == 2
    })
    .await;
    first.stop();
    // The second person may no longer talk to the agent.
    let (mut second, _stdin) = start(&[42]);
    link_test_kit::wait::eventually_async("the second bridge's", Duration::from_secs(20), || {
        bot.sent.lock().unwrap().len() == 2
    })
    .await;
    second.stop();
    assert_eq!(asked(), ["first", "hello", "second"]);
    let mut sent = bot.sent.lock().unwrap().clone();
    sent.sort();
    assert_eq!(
        sent,
        [
            "Answered.",
            "I stopped before I finished your last message. Some of it may be done already: ask \
             me about it.",
        ]
    );
}

/// A harness that keeps its answers has a message only once it says it
/// took it: a bridge killed before that leaves its sender to be told, and
/// one after it to the harness. What waited for days is handed on with
/// when it came.
#[tokio::test]
async fn a_message_the_harness_never_took_is_told_of() {
    use link_connection_contract::acp::fake;
    let bot = Killed::default();
    *bot.updates.lock().unwrap() = [(1, 42, "held"), (2, 42, "yes"), (3, 43, "taken")]
        .map(|(id, from, text)| {
            json!({"update_id": id, "message": {"message_id": id, "text": text,
                "from": {"id": from, "is_bot": false, "first_name": "Dana"},
                "chat": {"id": from, "type": "private"}}})
        })
        .to_vec();
    let app = Router::new()
        .route("/{token}/{method}", axum::routing::any(killed_api))
        .with_state(bot.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    let harness = fake::serve_script(
        |asked| match asked.text.as_str() {
            "held" => fake::Turn::Held,
            "taken" => fake::Turn::once(std::future::pending()),
            _ => fake::Turn::once(std::future::ready("Answered.".to_string())),
        },
        |_| Vec::new(),
        |_| {},
    )
    .await;
    let home = link_test_kit::TempDir::new("telegram-untaken");
    let start = || {
        bridge_on(
            &home,
            addr,
            json!({"agent": "main", "endpoint": harness.endpoint, "recover": true,
                "settings": {"bot_token": concat!("1234", "56:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw"),
                    "allowed_users": [42, 43]},
                "state": home.join("state")}),
        )
    };
    std::fs::create_dir(home.join("state")).unwrap();
    let waiting = home.join("state/waiting.json");
    let kept = || -> Value {
        serde_json::from_slice(&std::fs::read(&waiting).unwrap_or_default()).unwrap_or_default()
    };
    let (mut first, _stdin) = start();
    link_test_kit::wait::eventually_async("both begun", Duration::from_secs(20), || {
        let file = kept().to_string();
        let taken = file.contains("harness_keeps");
        taken && file.contains("yes") && harness.asked.lock().unwrap().len() == 2
    })
    .await;
    first.stop();
    let mut days = kept();
    for message in days["messages"].as_array_mut().unwrap() {
        message["at"] = 1_700_000_000.into();
    }
    std::fs::write(&waiting, days.to_string()).unwrap();
    let (mut second, _stdin) = start();
    link_test_kit::wait::eventually_async("both told", Duration::from_secs(20), || {
        bot.sent.lock().unwrap().len() == 2
    })
    .await;
    second.stop();
    let mut sent = bot.sent.lock().unwrap().clone();
    sent.sort();
    assert_eq!(
        sent,
        [
            "Answered.",
            link_connection_contract::constants::LOST_MIDWAY
        ]
    );
    let asked = harness.asked.lock().unwrap();
    let said = &asked.last().unwrap().text;
    assert!(said.contains("came at 2023-11-14T22:13:20Z"), "{said}");
    assert!(said.ends_with("yes"), "{said}");
}

/// A bridge told `bridge`, which speaks to Telegram at `addr`.
fn bridge_on(
    home: &link_test_kit::TempDir,
    addr: std::net::SocketAddr,
    bridge: Value,
) -> (link_test_kit::process::ChildGroup, std::process::ChildStdin) {
    let bridge = link_connection_contract::stated(
        &serde_json::from_value::<link_connection_contract::Bridge>(bridge).unwrap(),
    )
    .unwrap();
    let mut command = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-telegram"), home);
    command
        .arg("bridge")
        .env("LNK_TELEGRAM_API", format!("http://{addr}"))
        .env("NO_PROXY", "*")
        .stdin(std::process::Stdio::piped());
    let mut child = link_test_kit::process::ChildGroup::spawn(&mut command).unwrap();
    let mut stdin = child.take_stdin().unwrap();
    std::io::Write::write_all(&mut stdin, bridge.as_bytes()).unwrap();
    (child, stdin)
}

/// A long answer whose second part Telegram doesn't take, failing itself,
/// telling to wait long, or never asked, is kept, and goes on with that part.
#[tokio::test]
async fn a_long_answer_goes_on_with_the_part_telegram_did_not_take() {
    use link_connection_contract::acp::fake;
    for failure in [
        json!({"ok": false, "error_code": 502, "description": "Bad Gateway"}),
        // Something between that isn't Telegram.
        Value::Null,
        json!({"error": "no upstream"}),
        json!({"ok": false, "error_code": 429, "description": "Too Many Requests",
            "parameters": {"retry_after": 600}}),
    ] {
        let bot = Killed::default();
        *bot.fails.lock().unwrap() = Some(('b', failure.clone()));
        *bot.updates.lock().unwrap() = vec![json!({"update_id": 1, "message": {
            "message_id": 1, "text": "tell me", "chat": {"id": 42, "type": "private"},
            "from": {"id": 42, "is_bot": false, "first_name": "Dana"}}})];
        let app = Router::new()
            .route("/{token}/{method}", axum::routing::any(killed_api))
            .with_state(bot.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });
        let parts = ["a", "b", "c"].map(|part| part.repeat(4000));
        let answer = parts.join("\n\n");
        let harness = fake::serve(move |_| answer.clone(), Vec::new()).await;
        let home = link_test_kit::TempDir::new("telegram-parts");
        std::fs::create_dir(home.join("state")).unwrap();
        let start = || {
            let bridge = json!({"agent": "main", "endpoint": harness.endpoint,
                "settings": {"bot_token": concat!("1234", "56:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw"),
                    "allowed_users": [42]},
                "state": home.join("state")});
            bridge_on(&home, addr, bridge)
        };
        let waiting = home.join("state/waiting.json");
        let (mut first, _stdin) = start();
        link_test_kit::wait::eventually_async("one part sent", Duration::from_secs(20), || {
            let kept = std::fs::read(&waiting).unwrap_or_default();
            let kept: Value = serde_json::from_slice(&kept).unwrap_or_default();
            kept["messages"][0]["parts_sent"] == 1 && *bot.failed.lock().unwrap() > 0
        })
        .await;
        first.stop();
        *bot.fails.lock().unwrap() = None;
        let (mut second, _stdin) = start();
        link_test_kit::wait::eventually_async("the rest", Duration::from_secs(20), || {
            bot.sent.lock().unwrap().len() >= 3
        })
        .await;
        second.stop();
        assert!(*bot.sent.lock().unwrap() == parts, "{failure}");
    }
}

/// `send` says how much of a long message is there before it fails, goes on
/// from there when it's told, and says that one Telegram refuses is.
#[tokio::test]
async fn a_long_message_sent_goes_on_from_what_is_there() {
    let bot = Killed::default();
    let app = Router::new()
        .route("/{token}/{method}", axum::routing::any(killed_api))
        .with_state(bot.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    let parts = ["a", "b", "c"].map(|part| part.repeat(4000));
    let home = link_test_kit::TempDir::new("telegram-send-parts");
    let send = async |chat: &str, sent: usize| {
        let sending = link_connection_contract::stated(
            &serde_json::from_value::<link_connection_contract::SendingOn>(json!({
                "bridge": {"agent": "main", "endpoint": "", "settings": {
                    "bot_token": concat!("1234", "56:AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw"),
                    "allowed_users": [42]}, "shared": ["-77"]},
                "chat": chat, "text": parts.join("\n\n"), "sent": sent}))
            .unwrap(),
        )
        .unwrap();
        let input = home.join("sending.json");
        std::fs::write(&input, sending).unwrap();
        let mut command = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-telegram"), &home);
        command
            .arg("send")
            .env("LNK_TELEGRAM_API", format!("http://{addr}"))
            .env("NO_PROXY", "*")
            .stdin(std::fs::File::open(&input).unwrap());
        let output = tokio::task::spawn_blocking(move || command.output().unwrap());
        let output = output.await.unwrap();
        let said = String::from_utf8(output.stdout).unwrap();
        (output.status.code().unwrap(), said)
    };
    let refused = json!({"ok": false, "error_code": 403, "description": "Forbidden"});
    let failing = json!({"ok": false, "error_code": 502, "description": "Bad Gateway"});
    let part = "{\"parts\":1}\n".to_string();
    for (answer, code) in [
        (refused, link_connection_contract::REPLY_REFUSED.into()),
        (failing, 1),
    ] {
        bot.sent.lock().unwrap().clear();
        *bot.fails.lock().unwrap() = Some(('b', answer));
        assert_eq!(send("42", 0).await, (code, part.clone()));
    }
    *bot.fails.lock().unwrap() = None;
    let (code, said) = send("42", 1).await;
    assert_eq!(code, 0);
    assert_eq!(said, "{\"parts\":2}\n{\"messages\":[\"1\",\"1\"]}\n");
    assert!(*bot.sent.lock().unwrap() == parts);
    // A group that became a supergroup has a new number, which Telegram says.
    bot.sent.lock().unwrap().clear();
    let (code, _) = send("-77", 0).await;
    assert_eq!(code, 0);
    assert!(*bot.sent.lock().unwrap() == parts);
}
