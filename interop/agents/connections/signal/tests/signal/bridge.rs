//! An agent on a harness that speaks no connection answering on Signal, end to end: `lnk agent
//! start` runs the mini harness and, beside it, the Signal module carrying the
//! messages (`lnk-signal bridge`), against a fake `signal-cli` (in
//! `LNK_SIGNAL_CLI`) and a bare chat completions model. The fake passes
//! its stdin and stdout to this test over TCP, so the test answers
//! JSON-RPC as `signal-cli jsonRpc` does.

#![cfg(unix)]

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use link_test_kit::TempDir;
use serde_json::{Value, json};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

use link_harness_conformance::agent::{self, Agent, Shared};

mod refused;

/// An agent on the mini harness, its programs the core's (built in
/// `link-core` beside this folder) and this folder's `lnk-signal`, started
/// with `prepare` given its home.
async fn start_with(
    name: &str,
    section: &str,
    env: &[(&str, String)],
    prepare: impl FnOnce(&std::path::Path, &mut agent::Block),
) -> Agent {
    let programs = agent::programs_beside(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")),
        std::path::Path::new(env!("CARGO_BIN_EXE_lnk-signal")),
    );
    agent::start_fixture(&programs, name, false, section, env, prepare).await
}

/// The agent's number, and its owner's.
const AGENT: &str = "+15557654321";
const OWNER: &str = "+15551234567";
/// A group the agent is in, as signal-cli names it.
const GROUP: &str = "RnJpZW5kcw==";

/// What the fake `signal-cli` holds: notifications to hand out, and what
/// the bridge did.
#[derive(Default)]
struct Fake {
    /// Each run's arguments.
    runs: Vec<String>,
    notifications: Vec<Value>,
    /// How many notifications were handed out.
    handed: usize,
    /// The requests: their method and params.
    requests: Vec<(String, Value)>,
    /// Whether Signal can't be reached: `signal-cli` sends nothing.
    offline: bool,
    /// The error `signal-cli` answers a message that starts with the first.
    fails: Option<(char, Value)>,
    /// What went to the owner's own chat and was answered, in order.
    steps: Vec<String>,
}

/// Answers request `id`, 2 seconds on when it's a `slow` one: signal-cli
/// answers in its own time, and other requests meanwhile.
#[expect(
    clippy::disallowed_methods,
    reason = "a stand-in that is slow, which nothing waits for"
)]
async fn answer(
    fake: Shared<Fake>,
    write: Arc<tokio::sync::Mutex<tokio::net::tcp::OwnedWriteHalf>>,
    reply: Value,
    slow: Option<String>,
) {
    if let Some(step) = slow {
        tokio::time::sleep(Duration::from_secs(2)).await;
        fake.lock().unwrap().steps.push(step);
    }
    let sent = write
        .lock()
        .await
        .write_all(format!("{reply}\n").as_bytes())
        .await;
    if let Err(err) = sent {
        eprintln!("the bridge stopped before {reply}: {err}");
    }
}

/// Runs of the fake, each one connection.
async fn accept(fake: Shared<Fake>, listener: TcpListener) {
    while let Ok((stream, _)) = listener.accept().await {
        tokio::spawn(run(fake.clone(), stream));
    }
}

/// One run: its arguments first, then JSON-RPC, one object per line.
async fn run(fake: Shared<Fake>, stream: TcpStream) {
    let (read, write) = stream.into_split();
    let write = Arc::new(tokio::sync::Mutex::new(write));
    let mut lines = BufReader::new(read).lines();
    loop {
        let next = {
            let mut fake = fake.lock().unwrap();
            let next = fake.notifications.get(fake.handed).cloned();
            if next.is_some() {
                fake.handed += 1;
            }
            next
        };
        if let Some(notification) = next {
            if write
                .lock()
                .await
                .write_all(format!("{notification}\n").as_bytes())
                .await
                .is_err()
            {
                return;
            }
            continue;
        }
        let line = match tokio::time::timeout(Duration::from_millis(50), lines.next_line()).await {
            Ok(Ok(Some(line))) => line,
            Ok(Ok(None) | Err(_)) => return,
            Err(_) => continue,
        };
        if let Some(args) = line.strip_prefix("ARGS ") {
            fake.lock().unwrap().runs.push(args.to_string());
            continue;
        }
        let request: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(request["jsonrpc"], "2.0", "{request}");
        let method = request["method"].as_str().unwrap().to_string();
        let result = match method.as_str() {
            "send" => json!({"timestamp": 1_800_000_000_000u64, "results": []}),
            _ => json!({}),
        };
        let params = request["params"].clone();
        let step = match method.as_str() {
            "sendTyping" => format!("sendTyping stop={}", params["stop"]),
            _ => method.clone(),
        };
        {
            let mut fake = fake.lock().unwrap();
            if params["recipient"] == json!([OWNER]) {
                fake.steps.push(step.clone());
            }
            fake.requests.push((method.clone(), params.clone()));
        }
        let error = {
            let fake = fake.lock().unwrap();
            let said = params["message"].as_str().unwrap_or_default();
            let fails = fake.fails.as_ref();
            match method == "send" {
                true if fake.offline => Some(unsent("NETWORK_FAILURE")),
                true => (fails.filter(|(start, _)| said.starts_with(*start)))
                    .map(|(_, error)| error.clone()),
                false => None,
            }
        };
        let reply = match error {
            Some(error) => json!({"jsonrpc": "2.0", "id": request["id"], "error": error}),
            None => json!({"jsonrpc": "2.0", "id": request["id"], "result": result}),
        };
        let slow = (method == "sendTyping" && params["recipient"] == json!([OWNER]))
            .then(|| format!("{step} answered"));
        tokio::spawn(answer(fake.clone(), write.clone(), reply, slow));
    }
}

/// What `signal-cli` says of a message that reached nobody, for what
/// happened to one person's.
fn unsent(why: &str) -> Value {
    json!({"code": -1, "message": "Failed to send message", "data": {"response": {
        "timestamp": 1, "results": [{"recipientAddress": {"number": OWNER}, "type": why}]}}})
}

/// A `receive` notification of an envelope from `from`.
fn received(from: &str, timestamp: u64, rest: Value) -> Value {
    let mut envelope = json!({"source": from, "sourceNumber": from, "sourceUuid": "u-1",
        "sourceName": "Dana", "sourceDevice": 1, "timestamp": timestamp});
    for (key, value) in rest.as_object().unwrap() {
        envelope[key] = value.clone();
    }
    json!({"jsonrpc": "2.0", "method": "receive",
        "params": {"envelope": envelope, "account": AGENT}})
}

/// A direct text message from `from`.
fn text(from: &str, timestamp: u64, message: &str) -> Value {
    received(
        from,
        timestamp,
        json!({"dataMessage": {"timestamp": timestamp, "message": message,
            "expiresInSeconds": 0, "viewOnce": false}}),
    )
}

/// The messages sent to the owner so far.
fn sent(fake: &Shared<Fake>) -> Vec<String> {
    let fake = fake.lock().unwrap();
    fake.requests
        .iter()
        .filter(|(method, params)| method == "send" && params["recipient"] == json!([OWNER]))
        .map(|(_, params)| params["message"].as_str().unwrap().to_string())
        .collect()
}

/// Waits until what was sent ends with `ending`.
#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
async fn sent_on_signal(fake: &Shared<Fake>, ending: &[&str], agent: &mut Agent) {
    let start = Instant::now();
    loop {
        let sent = sent(fake);
        if sent.ends_with(&ending.iter().map(|s| s.to_string()).collect::<Vec<_>>()) {
            return;
        }
        let head: Vec<String> = sent.iter().map(|s| s.chars().take(80).collect()).collect();
        agent.check(start, &format!("waiting for {ending:.80?}; sent {head:?}"));
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// The agent's number linked in the connection's folder `state`, as
/// `lnk-signal link` leaves it.
fn linked(state: &std::path::Path) {
    let accounts = state.join(".signal-cli/data/data");
    std::fs::create_dir_all(&accounts).unwrap();
    let linked = json!({"accounts": [{"number": AGENT, "path": "123456"}], "version": 2});
    std::fs::write(accounts.join("accounts.json"), linked.to_string()).unwrap();
}

/// A `signal-cli` whose stdin and stdout are the test's connection on
/// `port`, told its arguments first.
fn passed_to(port: u16) -> String {
    format!(
        "#!/bin/bash\nexec 3<>/dev/tcp/127.0.0.1/{port}\nprintf 'ARGS %s\\n' \"$*\" >&3\n\
         cat <&3 &\nexec cat >&3\n"
    )
}

/// Repeated active indicators refresh Signal's typing state. Stopping
/// or sending twice, or restarting typing after either, stays visible.
fn typing_transitions(mut steps: Vec<String>) -> Vec<String> {
    steps.dedup_by(|next, previous| {
        next == previous && previous.as_str() == "sendTyping stop=false"
    });
    steps
}

#[test]
fn typing_refreshes_preserve_stop_and_single_delivery_checks() {
    let expected = ["sendTyping stop=false", "sendTyping stop=true", "send"];
    for refreshes in [1, 2, 300] {
        let steps = std::iter::repeat_n("sendTyping stop=false", refreshes)
            .chain(["sendTyping stop=true", "send"])
            .map(str::to_string)
            .collect();
        assert_eq!(typing_transitions(steps), expected);
    }
    for invalid in [
        vec!["sendTyping stop=true", "send"],
        vec![
            "sendTyping stop=false",
            "sendTyping stop=true",
            "sendTyping stop=true",
            "send",
        ],
        vec![
            "sendTyping stop=false",
            "sendTyping stop=true",
            "send",
            "send",
        ],
        vec![
            "sendTyping stop=false",
            "sendTyping stop=true",
            "sendTyping stop=false",
            "send",
        ],
    ] {
        assert_ne!(
            typing_transitions(invalid.into_iter().map(str::to_string).collect()),
            expected
        );
    }
}

#[expect(clippy::disallowed_methods, reason = "moves onto the testing kit")]
async fn talk_on_signal(name: &str) {
    let fake: Shared<Fake> = Arc::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(accept(fake.clone(), listener));
    // The fake: its stdin and stdout are this test's connection.
    let dir = TempDir::new(&format!("{name}-fake"));
    let program = dir.join("signal-cli");
    link_test_kit::write_program(&program, passed_to(port)).unwrap();

    let section = agent::connection(
        "signal",
        &[],
        &format!("account = \"{AGENT}\"\nallowed_users = [\"{OWNER}\"]"),
        &format!("id = \"{AGENT}\""),
    );
    let state = |home: &std::path::Path| home.join(".lnk/safe/agents/main/connections/signal");
    // Linked already.
    let link = |home: &std::path::Path| {
        linked(&state(home));
        // What an earlier run left, cleared before signal-cli starts.
        let attachments = state(home).join(".signal-cli/data/attachments");
        std::fs::create_dir_all(&attachments).unwrap();
        std::fs::write(attachments.join("old.jpg"), "x").unwrap();
    };
    let env = [("LNK_SIGNAL_CLI", program.display().to_string())];
    let mut agent = start_with(name, &section, &env, |home, _| link(home)).await;

    // A stranger, the owner in a group, a copy of what the agent sent
    // from its phone, and a receipt; then the owner says hello, and it
    // comes again.
    let mut group = text(OWNER, 1002, "Hello, group");
    group["params"]["envelope"]["dataMessage"]["groupInfo"] =
        json!({"groupId": "Z3JvdXA=", "type": "DELIVER"});
    let sync = received(
        AGENT,
        1003,
        json!({"syncMessage": {"sentMessage": {"destinationNumber": OWNER,
            "timestamp": 1003, "message": "Sent from the phone"}}}),
    );
    let receipt = received(
        OWNER,
        1004,
        json!({"receiptMessage": {"when": 1004, "isDelivery": true, "timestamps": [1]}}),
    );
    // A stranger's mention of the agent in a group, and the owner's, which
    // comes again.
    let mention = |from: &str, timestamp: u64| {
        let mut mention = text(from, timestamp, "\u{fffc} hello");
        let data = &mut mention["params"]["envelope"]["dataMessage"];
        data["groupInfo"] = json!({"groupId": GROUP, "groupName": "Friends", "revision": 1,
            "type": "DELIVER"});
        data["mentions"] = json!([{"name": AGENT, "number": AGENT, "uuid": "a-1",
            "start": 0, "length": 1}]);
        mention
    };
    fake.lock().unwrap().notifications.extend([
        text("+15550000000", 1001, "I'm not the owner"),
        group,
        sync,
        receipt,
        mention("+15550000000", 1010),
        mention(OWNER, 1011),
        mention(OWNER, 1011),
        text(OWNER, 1005, "Hello"),
        text(OWNER, 1005, "Hello"),
    ]);
    sent_on_signal(&fake, &["I see 1 messages; the last: Hello"], &mut agent).await;
    // signal-cli takes 2 seconds to answer that typing stopped: the
    // answer goes before then.
    {
        let steps = fake.lock().unwrap().steps.clone();
        let stop = "sendTyping stop=true";
        let stopped = steps.iter().position(|step| step == stop).unwrap();
        assert_eq!(steps[stopped + 1], "send", "{steps:?}");
    }
    // The group's answer, streamed beside the owner's, may end after it.
    let start = Instant::now();
    while !fake
        .lock()
        .unwrap()
        .requests
        .iter()
        .any(|(method, params)| method == "send" && params["groupId"] == GROUP)
    {
        agent.check(start, "waiting for the group's answer");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    {
        let fake = fake.lock().unwrap();
        // Nothing goes to anyone else.
        let elsewhere: Vec<&(String, Value)> = fake
            .requests
            .iter()
            .filter(|(_, params)| {
                params["recipient"] != json!([OWNER]) && params["groupId"] != GROUP
            })
            .collect();
        assert!(
            elsewhere.is_empty(),
            "someone else was answered: {elsewhere:?}"
        );
        // The owner's mention is answered once, in the group: "typing",
        // stopped, then the whole answer.
        let group: Vec<String> = fake
            .requests
            .iter()
            .filter(|(_, params)| params["groupId"] == GROUP)
            .map(|(method, params)| match method.as_str() {
                "sendTyping" => format!("sendTyping stop={}", params["stop"]),
                _ => format!("{method} {}", params["message"].as_str().unwrap()),
            })
            .collect();
        assert_eq!(
            typing_transitions(group),
            [
                "sendTyping stop=false",
                "sendTyping stop=true",
                "send I see 1 messages; the last: hello"
            ],
            "{:?}",
            fake.requests
        );
        // Its own signal-cli, with the account in the agent's folder for
        // Signal.
        let run = &fake.runs[0];
        let data = state(&agent.home).join(".signal-cli/data");
        assert_eq!(
            run,
            &format!(
                "--config {} -a {AGENT} jsonRpc --ignore-stories --ignore-avatars \
                 --ignore-stickers",
                data.display()
            )
        );
        // "Typing" while it's written, stopped, then the whole answer:
        // nothing edited.
        let steps: Vec<String> = fake
            .requests
            .iter()
            .filter(|(_, params)| params["recipient"] == json!([OWNER]))
            .map(|(method, params)| match method.as_str() {
                "sendTyping" => format!("sendTyping stop={}", params["stop"]),
                _ => method.clone(),
            })
            .collect();
        assert_eq!(
            typing_transitions(steps),
            ["sendTyping stop=false", "sendTyping stop=true", "send"],
            "{:?}",
            fake.requests
        );
    }

    // A picture signal-cli didn't keep: the agent is told nothing, the
    // owner why. It remembers the thread: the model is sent the
    // conversation.
    let picture = received(
        OWNER,
        1006,
        json!({"dataMessage": {"timestamp": 1006, "message": null,
            "attachments": [{"contentType": "image/jpeg", "id": "a.jpg", "size": 1}]}}),
    );
    fake.lock()
        .unwrap()
        .notifications
        .extend([picture, text(OWNER, 1007, "And again")]);
    sent_on_signal(
        &fake,
        &[
            "I can read text, images (PNG, JPEG, GIF or WebP), documents (PDF or text) \
             and voice notes only, for now: an image couldn't be downloaded.",
            "I see 3 messages; the last: And again",
        ],
        &mut agent,
    )
    .await;
    agent.remembered("signal-15551234567", &[], 3);
    // The mention without the agent's, in the group's own thread: its id
    // in base64url.
    agent.asked_in_group("signal-g-RnJpZW5kcw", "hello");

    // An answer nobody waits for (a schedule's), through `lnk-signal
    // send` and the running bridge: to the owner, and to the group they
    // mentioned the agent in; never a stranger or a group they didn't.
    let settings = json!({"account": AGENT, "allowed_users": [OWNER]});
    let sent = agent.send_on("signal", &settings, &OWNER[1..], "Good morning.");
    assert!(sent.status.success(), "{sent:?}");
    sent_on_signal(&fake, &["Good morning."], &mut agent).await;
    let sent = agent.send_on("signal", &settings, "g-RnJpZW5kcw", "Good evening.");
    assert!(sent.status.success(), "{sent:?}");
    assert!(
        fake.lock()
            .unwrap()
            .requests
            .iter()
            .any(|(method, params)| {
                method == "send"
                    && params["groupId"] == GROUP
                    && params["message"] == "Good evening."
            })
    );
    for elsewhere in ["15550000000", "g-T3RoZXJz"] {
        let refused = agent.send_on("signal", &settings, elsewhere, "Hi.");
        assert!(!refused.status.success(), "{elsewhere}");
        assert!(
            String::from_utf8_lossy(&refused.stderr).contains("not sending there"),
            "{refused:?}"
        );
    }

    // An answer past Signal's limit is split into more messages, between
    // words where it can: a word longer than one message is cut.
    let long = "x".repeat(2100);
    fake.lock()
        .unwrap()
        .notifications
        .push(text(OWNER, 1008, &long));
    let (head, tail) = long.split_at(1999);
    sent_on_signal(
        &fake,
        &["I see 5 messages; the last:", head, tail],
        &mut agent,
    )
    .await;

    // A picture signal-cli kept reaches the agent, its caption with it.
    let attachments = state(&agent.home).join(".signal-cli/data/attachments");
    std::fs::create_dir_all(&attachments).unwrap();
    std::fs::write(attachments.join("b.jpg"), [0xff, 0xd8, 0xff, 0xe0]).unwrap();
    let picture = received(
        OWNER,
        1009,
        json!({"dataMessage": {"timestamp": 1009, "message": "and this?",
            "attachments": [{"contentType": "image/jpeg", "id": "b.jpg", "size": 4}]}}),
    );
    fake.lock().unwrap().notifications.push(picture);
    // Saved where the agent works, which the message says.
    link_test_kit::eventually_async("the picture's answer", Duration::from_secs(60), || {
        self::sent(&fake).last().is_some_and(|said| {
            said.starts_with("I see 7 messages; the last: and this?")
                && said.contains("work/received/")
                && said.ends_with("[image/jpeg, 4 bytes]")
        })
    })
    .await;

    assert!(!attachments.join("old.jpg").exists());
    // Once read, it's gone, and so is what a stranger or an unanswered
    // message left, wherever its message names it; what another message
    // names, or no message, stays, and nothing outside the folder goes.
    let kept = |name: &str| attachments.join(name).exists();
    link_test_kit::eventually_async("the read picture to go", Duration::from_secs(10), || {
        !kept("b.jpg")
    })
    .await;
    for name in ["s.jpg", "s.jpg.preview", "q.png", "l.png", "other.jpg"] {
        std::fs::write(attachments.join(name), b"x").unwrap();
    }
    let outside = state(&agent.home).join(".signal-cli/data/outside");
    std::fs::write(&outside, b"x").unwrap();
    std::os::unix::fs::symlink(&outside, attachments.join("link.jpg")).unwrap();
    let file = |id: &str| json!({"contentType": "image/jpeg", "id": id, "size": 1});
    fake.lock().unwrap().notifications.push(received(
        "+15550000000",
        1010,
        json!({"dataMessage": {"timestamp": 1010, "message": "look",
            "attachments": [file("s.jpg"), file("link.jpg"), file("../outside")],
            "quote": {"id": 1, "attachments": [{"contentType": "image/png",
                "thumbnail": file("q.png")}]},
            "previews": [{"url": "https://a.example", "image": file("l.png")}]}}),
    ));
    link_test_kit::eventually_async("a stranger's files to go", Duration::from_secs(10), || {
        ["s.jpg", "s.jpg.preview", "q.png", "l.png"]
            .iter()
            .all(|name| !kept(name))
    })
    .await;
    assert!(kept("other.jpg") && outside.exists());

    assert_eq!(fake.lock().unwrap().runs.len(), 1, "signal-cli restarted");
    agent.stop();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_on_the_mini_harness_answers_on_signal() {
    talk_on_signal("signal-open").await;
}

/// `lnk-signal bridge` itself, run with `program` as its `signal-cli` and
/// `bridge` on its stdin, which stays open while what's returned lives.
fn bridge_alone(
    dir: &TempDir,
    program: &std::path::Path,
    bridge: Value,
) -> (link_test_kit::process::ChildGroup, std::process::ChildStdin) {
    linked(&dir.join("state"));
    let mut command = link_test_kit::env::command(env!("CARGO_BIN_EXE_lnk-signal"), dir);
    command
        .arg("bridge")
        .env("LNK_SIGNAL_CLI", program)
        .env("NO_PROXY", "*")
        .stdin(std::process::Stdio::piped())
        .stderr(std::fs::File::create(dir.join("log")).unwrap());
    let mut child = link_test_kit::process::ChildGroup::spawn(&mut command).unwrap();
    let mut stdin = child.take_stdin().unwrap();
    let bridge: link_connection_contract::Bridge = serde_json::from_value(bridge).unwrap();
    let line = link_connection_contract::stated(&bridge).unwrap();
    std::io::Write::write_all(&mut stdin, line.as_bytes()).unwrap();
    (child, stdin)
}

/// A `signal-cli` of the person's own too old for what it's asked is said
/// to be, with the version that isn't.
#[test]
fn an_old_signal_cli_is_said_to_be_old() {
    let dir = TempDir::new("signal-old");
    let program = dir.join("signal-cli");
    let refuses = "#!/bin/sh\necho \"signal-cli: error: unrecognized arguments\" >&2\nexit 1\n";
    link_test_kit::write_program(&program, refuses).unwrap();
    let settings = json!({"account": AGENT, "allowed_users": [OWNER]});
    let bridge = json!({"agent": "main", "endpoint": "http://127.0.0.1:9/acp",
        "settings": settings, "state": dir.join("state")});
    let _running = bridge_alone(&dir, &program, bridge);
    link_test_kit::wait::eventually("it to say so", Duration::from_secs(20), || {
        let log = std::fs::read_to_string(dir.join("log")).unwrap();
        let version = link_signal::native::VERSION;
        log.contains("LNK_SIGNAL_CLI") && log.contains(&format!("signal-cli {version}"))
    });
}

/// With `groups = "never"`, nobody in a group is answered, the owner or a
/// member, and what came with their messages is deleted. The owner's own
/// chat is answered.
#[tokio::test]
async fn groups_never_answers_only_the_owners_chat() {
    let harness = link_connection_contract::acp::fake::serve_script(
        |_| link_connection_contract::acp::fake::Turn::once(async { "Hi.".to_string() }),
        |_| Vec::new(),
        |_| {},
    )
    .await;
    let fake: Shared<Fake> = Arc::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(accept(fake.clone(), listener));
    let dir = TempDir::new("signal-never");
    let program = dir.join("signal-cli");
    link_test_kit::write_program(&program, passed_to(port)).unwrap();
    let attachments = dir.join("state/.signal-cli/data/attachments");
    std::fs::create_dir_all(&attachments).unwrap();
    let settings = json!({"account": AGENT, "allowed_users": [OWNER]});
    let bridge = json!({"agent": "main", "endpoint": harness.endpoint,
        "settings": settings, "state": dir.join("state"), "spec": {"groups": "never"},
        "shared": ["g-RnJpZW5kcw"]});
    let _running = bridge_alone(&dir, &program, bridge);
    link_test_kit::eventually_async("signal-cli to run", Duration::from_secs(20), || {
        !fake.lock().unwrap().runs.is_empty()
    })
    .await;
    std::fs::write(attachments.join("g.jpg"), b"x").unwrap();
    let mention = |from: &str, timestamp: u64| {
        let mut said = text(from, timestamp, "\u{fffc} hello");
        let data = &mut said["params"]["envelope"]["dataMessage"];
        data["groupInfo"] = json!({"groupId": GROUP, "type": "DELIVER"});
        data["mentions"] = json!([{"number": AGENT, "start": 0, "length": 1}]);
        data["attachments"] = json!([{"contentType": "image/jpeg", "id": "g.jpg", "size": 1}]);
        said
    };
    fake.lock().unwrap().notifications.extend([
        mention(OWNER, 1),
        mention("+15550000000", 2),
        text(OWNER, 3, "Hello"),
    ]);
    link_test_kit::eventually_async("the owner's answer", Duration::from_secs(20), || {
        sent(&fake) == ["Hi."]
    })
    .await;
    assert_eq!(harness.asked.lock().unwrap().len(), 1);
    assert!(!attachments.join("g.jpg").exists());
    let elsewhere = |(_, params): &(String, Value)| params["recipient"] != json!([OWNER]);
    assert!(!fake.lock().unwrap().requests.iter().any(elsewhere));
}

/// A picture outlasts a bridge that read it and stopped before the harness
/// answered at all: the next one hands it on.
#[tokio::test]
async fn a_picture_outlasts_a_bridge_whose_harness_never_came() {
    use link_connection_contract::acp::fake;
    let service: Shared<Fake> = Arc::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(accept(service.clone(), listener));
    let dir = TempDir::new("signal-early");
    let program = dir.join("signal-cli");
    link_test_kit::write_program(&program, passed_to(port)).unwrap();
    let picture = dir.join("state/.signal-cli/data/attachments/p.jpg");
    std::fs::create_dir_all(picture.parent().unwrap()).unwrap();
    let bridge = |endpoint: &str| {
        json!({"agent": "main", "endpoint": endpoint, "parts": true,
            "settings": {"account": AGENT, "allowed_users": [OWNER]},
            "state": dir.join("state")})
    };
    // Bound and never answering: the harness is still starting.
    let starting = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", starting.local_addr().unwrap());
    let (first, stdin) = bridge_alone(&dir, &program, bridge(&endpoint));
    link_test_kit::eventually_async("signal-cli to run", Duration::from_secs(20), || {
        !service.lock().unwrap().runs.is_empty()
    })
    .await;
    std::fs::write(&picture, [0xff, 0xd8, 0xff, 0xe0]).unwrap();
    let message = received(
        OWNER,
        1,
        json!({"dataMessage": {"timestamp": 1, "message": "look",
            "attachments": [{"contentType": "image/jpeg", "id": "p.jpg", "size": 4}]}}),
    );
    service.lock().unwrap().notifications.push(message);
    // It types once it has read the picture.
    link_test_kit::eventually_async("it to type", Duration::from_secs(20), || {
        !service.lock().unwrap().steps.is_empty()
    })
    .await;
    drop(stdin);
    link_test_kit::eventually_async("it to end", Duration::from_secs(20), || {
        first.try_status().unwrap().is_some()
    })
    .await;
    assert_eq!(sent(&service), [link_connection_contract::constants::KEPT]);
    let harness = fake::serve_script(
        |_| fake::Turn::once(async { "Seen.".to_string() }),
        |_| Vec::new(),
        |_| {},
    )
    .await;
    let _second = bridge_alone(&dir, &program, bridge(&harness.endpoint));
    link_test_kit::eventually_async("its answer", Duration::from_secs(20), || {
        sent(&service).iter().any(|said| said == "Seen.")
    })
    .await;
    let asked = harness.asked.lock().unwrap()[0].text.clone();
    assert!(!asked.contains("eft out"), "{asked}");
    link_test_kit::eventually_async("the picture to go", Duration::from_secs(20), || {
        !picture.exists()
    })
    .await;
}

/// A bridge that's killed, or stopped, with a picture waiting: the next one
/// answers it once, the picture with it, and then the picture is deleted.
/// What it had already handed on isn't handed on again, whichever way
/// `signal-cli` gives it.
#[tokio::test]
async fn a_picture_that_waits_outlasts_its_bridge() {
    use link_connection_contract::acp::fake;
    for stopped in [false, true] {
        let harness = fake::serve_script(
            |asked| match asked.text.starts_with("first") {
                true => fake::Turn::once(std::future::pending()),
                false => fake::Turn::once(async { "Seen.".to_string() }),
            },
            |_| Vec::new(),
            |_| {},
        )
        .await;
        let service: Shared<Fake> = Arc::default();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(accept(service.clone(), listener));
        let dir = TempDir::new("signal-outlasts");
        let program = dir.join("signal-cli");
        link_test_kit::write_program(&program, passed_to(port)).unwrap();
        let picture = dir.join("state/.signal-cli/data/attachments/p.jpg");
        std::fs::create_dir_all(picture.parent().unwrap()).unwrap();
        let bridge = || {
            json!({"agent": "main", "endpoint": harness.endpoint, "parts": true,
                "settings": {"account": AGENT, "allowed_users": [OWNER]},
                "state": dir.join("state")})
        };
        let (mut first, stdin) = bridge_alone(&dir, &program, bridge());
        link_test_kit::eventually_async("signal-cli to run", Duration::from_secs(20), || {
            !service.lock().unwrap().runs.is_empty()
        })
        .await;
        std::fs::write(&picture, [0xff, 0xd8, 0xff, 0xe0]).unwrap();
        let messages = [
            text(OWNER, 1, "first"),
            received(
                OWNER,
                2,
                json!({"dataMessage": {"timestamp": 2, "message": "look",
                    "attachments": [{"contentType": "image/jpeg", "id": "p.jpg", "size": 4}]}}),
            ),
        ];
        service
            .lock()
            .unwrap()
            .notifications
            .extend(messages.clone());
        let waiting = dir.join("state/waiting.json");
        link_test_kit::eventually_async("the picture to wait", Duration::from_secs(20), || {
            let kept = std::fs::read_to_string(&waiting).unwrap_or_default();
            kept.contains("look") && harness.asked.lock().unwrap().len() == 1
        })
        .await;
        match stopped {
            true => {
                drop(stdin);
                link_test_kit::eventually_async("it to end", Duration::from_secs(20), || {
                    first.try_status().unwrap().is_some()
                })
                .await;
            }
            false => first.stop(),
        }
        assert!(picture.exists(), "stopped: {stopped}");
        service.lock().unwrap().notifications.extend(messages);
        let _second = bridge_alone(&dir, &program, bridge());
        link_test_kit::eventually_async("its answer", Duration::from_secs(20), || {
            sent(&service).iter().any(|said| said == "Seen.")
        })
        .await;
        link_test_kit::eventually_async("the picture to go", Duration::from_secs(20), || {
            !picture.exists()
        })
        .await;
        let asked: Vec<String> = (harness.asked.lock().unwrap().iter())
            .map(|asked| asked.text.clone())
            .collect();
        assert_eq!(asked.len(), 2, "{asked:?}");
        assert!(asked[1].starts_with("look"), "{asked:?}");
        assert!(!asked[1].contains("left out"), "{asked:?}");
    }
}

/// While Signal can't be reached, what's to be said is kept, across a
/// restart too, and said once it can be: the answer itself, and whose
/// message was begun is told.
#[tokio::test]
async fn what_signal_could_not_send_is_sent_once_it_can() {
    use link_connection_contract::acp::fake;
    let harness = fake::serve_script(
        |asked| match asked.text.starts_with("hangs") {
            true => fake::Turn::once(std::future::pending()),
            false => fake::Turn::once(async { "Seen.".to_string() }),
        },
        |_| Vec::new(),
        |_| {},
    )
    .await;
    let service: Shared<Fake> = Arc::default();
    service.lock().unwrap().offline = true;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(accept(service.clone(), listener));
    let dir = TempDir::new("signal-offline");
    let program = dir.join("signal-cli");
    link_test_kit::write_program(&program, passed_to(port)).unwrap();
    let start = || {
        bridge_alone(
            &dir,
            &program,
            json!({"agent": "main", "endpoint": harness.endpoint,
                "settings": {"account": AGENT, "allowed_users": [OWNER]},
                "state": dir.join("state")}),
        )
    };
    let tries = || -> usize {
        let service = service.lock().unwrap();
        let sends = |(method, _): &&(String, Value)| method == "send";
        service.requests.iter().filter(sends).count()
    };
    service.lock().unwrap().notifications = vec![text(OWNER, 1, "look"), text(OWNER, 2, "hangs")];
    let (mut first, _stdin) = start();
    link_test_kit::eventually_async("both asked", Duration::from_secs(20), || {
        tries() >= 1 && harness.asked.lock().unwrap().len() == 2
    })
    .await;
    first.stop();
    // Both are tried by the next in vain, as often as one turn tries.
    let before = tries();
    let _second = start();
    link_test_kit::eventually_async("both tried", Duration::from_secs(20), || {
        tries() >= before + 6
    })
    .await;
    service.lock().unwrap().requests.clear();
    service.lock().unwrap().offline = false;
    link_test_kit::eventually_async("both said", Duration::from_secs(30), || {
        let mut said = sent(&service);
        said.sort();
        said == [link_connection_contract::constants::LOST_MIDWAY, "Seen."]
    })
    .await;
}

/// A long answer goes on with the part that couldn't be sent, never from
/// its first again, and one `signal-cli` says can't be is let go at once.
#[tokio::test]
async fn a_long_answer_goes_on_with_the_part_that_was_not_sent() {
    let group_gone = json!({"code": -1, "message": "Group not found: RnJpZW5kcw=="});
    let untrusted =
        json!({"code": -4, "message": "Failed to send message due to untrusted identities"});
    for (error, lasts) in [
        (unsent("NETWORK_FAILURE"), false),
        (json!({"code": -5, "message": "Rate limited"}), false),
        (unsent("UNREGISTERED_FAILURE"), true),
        (group_gone, true),
        (untrusted, true),
    ] {
        let parts = ["a", "b", "c"].map(|part| part.repeat(1900));
        let answer = parts.join("\n\n");
        let answers = move |_: &str| answer.clone();
        let harness = link_connection_contract::acp::fake::serve(answers, Vec::new()).await;
        let service: Shared<Fake> = Arc::default();
        {
            let mut service = service.lock().unwrap();
            service.fails = Some(('b', error.clone()));
            service.notifications = vec![text(OWNER, 1, "tell me")];
        }
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(accept(service.clone(), listener));
        let dir = TempDir::new("signal-parts");
        let program = dir.join("signal-cli");
        link_test_kit::write_program(&program, passed_to(port)).unwrap();
        let start = || {
            bridge_alone(
                &dir,
                &program,
                json!({"agent": "main", "endpoint": harness.endpoint,
                    "settings": {"account": AGENT, "allowed_users": [OWNER]},
                    "state": dir.join("state")}),
            )
        };
        let kept = || -> Value {
            let kept = std::fs::read(dir.join("state/waiting.json")).unwrap_or_default();
            serde_json::from_slice(&kept).unwrap_or_default()
        };
        let tried = || sent(&service).iter().filter(|s| s.starts_with('b')).count();
        let (mut first, _stdin) = start();
        link_test_kit::eventually_async("the second part tried", Duration::from_secs(20), || {
            let messages = kept()["messages"].clone();
            tried() >= 1
                && match lasts {
                    true => messages == json!([]),
                    false => messages[0]["parts_sent"] == 1,
                }
        })
        .await;
        first.stop();
        if lasts {
            assert_eq!(sent(&service).len(), 2, "{error}");
            continue;
        }
        {
            let mut service = service.lock().unwrap();
            service.fails = None;
            service.requests.clear();
        }
        let _second = start();
        link_test_kit::eventually_async("the rest", Duration::from_secs(20), || {
            sent(&service).len() >= 2
        })
        .await;
        assert!(sent(&service) == parts[1..], "{error}");
    }
}
