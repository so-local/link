//! What the calls of one agent hold of the bridge every agent shares: its
//! memory, its threads that ask, and its locks.

use super::*;

/// What `client` is answered, whole.
pub(super) async fn answered(mut client: tokio::io::DuplexStream) -> String {
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    answer
}

/// A session of `tools`' tool `name`, started: its ID.
async fn started(tools: &'static Tools, name: &str) -> String {
    let (client, serving) = post(tools, name, None, &initialize());
    let answer = answered(client).await;
    serving.await.unwrap().unwrap();
    let id = answer
        .lines()
        .find_map(|l| l.strip_prefix("Mcp-Session-Id: "));
    id.expect("a session").trim().to_string()
}

/// A server that answers its start, and `$1` to each call.
fn answering(calls: &str) -> String {
    format!(
        r#"while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([^,}}]*\).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*) printf '{{"jsonrpc":"2.0","id":%s,"result":{{}}}}\n' "$id" ;;
    *'"method":"tools/call"'*) {calls} ;;
  esac
done"#
    )
}

fn call(id: u64, arguments: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
        "params": {"name": "keep", "arguments": arguments}})
}

/// An agent whose calls wait on a server that never reads them holds no
/// more of the bridge's memory than its part: the call past it is refused
/// at once, the ones before it go on waiting, and another agent's call is
/// answered.
#[tokio::test]
async fn an_agent_filling_the_bridge_is_refused_and_no_other_is() {
    let room = Arc::new(Room::default());
    let unread = r#"IFS= read -r line
printf '{"jsonrpc":"2.0","id":1,"result":{}}\n'
exec sleep 60"#;
    let (hoarding, _one) = tool_in("hoards", unread, room.part("one"));
    let ok = r#"printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id""#;
    let (other, _other) = tool_in("answers", &answering(ok), room.part("other"));
    let session = started(hoarding, "hoards").await;
    let large = "A".repeat(link_sandbox_client::routes::TOOL_MESSAGE_MAX - 1024);
    let mut waiting = Vec::new();
    let mut refused = None;
    for id in 2..34 {
        let message = call(id, json!({ "file": large }));
        let (client, serving) = post(hoarding, "hoards", Some(&session), &message);
        let mut answer = tokio::spawn(answered(client));
        // Held for a server that isn't reading, or refused.
        let more = (waiting.len() + 1) * large.len() * 3;
        let held = || hoarding.room.held() >= more;
        link_test_kit::eventually_async(
            "the call held or refused",
            Duration::from_secs(20),
            || answer.is_finished() || held(),
        )
        .await;
        if answer.is_finished() {
            refused = Some((&mut answer).await.unwrap());
        }
        if refused.is_some() {
            assert!(serving.await.unwrap().is_err());
            break;
        }
        waiting.push((serving, answer));
    }
    let refused = refused.expect("an agent held every call it made");
    assert!(refused.starts_with("HTTP/1.1 429"), "{refused}");
    assert!(
        refused.contains("try again once one is answered"),
        "{refused}"
    );
    assert!(!waiting.is_empty(), "its first call was refused");
    assert!(waiting.iter().all(|(serving, _)| !serving.is_finished()));

    let session = started(other, "answers").await;
    let (client, serving) = post(
        other,
        "answers",
        Some(&session),
        &call(2, json!({ "file": large })),
    );
    let answer = answered(client).await;
    serving.await.unwrap().unwrap();
    assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
}

/// A small message whose values take far more once parsed is refused
/// before it's parsed, and an ordinary one after it is answered.
#[tokio::test]
async fn a_message_of_many_small_values_is_refused_before_its_parsed() {
    let ok = r#"printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id""#;
    let (tools, _root) = tool_running("small-values", &answering(ok));
    let session = started(tools, "small-values").await;
    let many: Value = vec![json!({"a": 0}); 800_000].into();
    let (client, serving) = post(tools, "small-values", Some(&session), &call(2, many));
    let answer = answered(client).await;
    assert!(serving.await.unwrap().is_err());
    assert!(answer.starts_with("HTTP/1.1 413"), "{answer}");
    let (client, serving) = post(tools, "small-values", Some(&session), &call(2, json!({})));
    let answer = answered(client).await;
    serving.await.unwrap().unwrap();
    assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
}

/// An answer that would take more than its caller's part once parsed
/// isn't held: the call says so, and the session's next one is answered.
#[tokio::test]
async fn an_answer_too_large_to_hold_fails_its_call_alone() {
    let answers = r#"case "$line" in
      *'"large"'*) printf '{"jsonrpc":"2.0","id":%s,"result":[' "$id"
        awk 'BEGIN { for (i = 0; i < 800000; i++) printf "{\"a\":0},"; printf "0" }'
        printf ']}\n' ;;
      *) printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id" ;;
    esac"#;
    let (tools, _root) = tool_running("large-answer", &answering(answers));
    let session = started(tools, "large-answer").await;
    let (client, serving) = post(
        tools,
        "large-answer",
        Some(&session),
        &call(2, json!({"large": 1})),
    );
    let answer = answered(client).await;
    serving.await.unwrap().unwrap();
    assert!(
        answer.contains("answer wasn't passed on"),
        "{}",
        &answer[..answer.len().min(300)]
    );
    let (client, serving) = post(tools, "large-answer", Some(&session), &call(3, json!({})));
    let answer = answered(client).await;
    serving.await.unwrap().unwrap();
    assert!(answer.contains(r#""id":3"#), "{answer}");
}

/// An agent's questions wait on threads every agent's calls share: past the
/// few it may have, its next is refused at once, in whichever of its
/// sessions, another agent's is asked, and its own are again once their
/// callers left.
#[tokio::test]
async fn an_agents_waiting_questions_are_few_and_its_own() {
    let room = Arc::new(Room::default());
    let answers = answering(":");
    let mut asking = Vec::new();
    for (name, agent) in [("asks", "one"), ("asks-again", "one"), ("others", "other")] {
        let (tools, root) = tool_in(name, &answers, room.part(agent));
        let mut tool = load(&tools.dir, name).unwrap();
        tool.ask = Ask::All;
        save(&tools.dir, &tool).unwrap();
        let store = crate::bridges::asks::presences(&tools.dir).unwrap();
        let present = store.presence("sandbox:t", None).unwrap();
        let mut patient = given_now(tools.dir.clone(), vec![name.into()]);
        patient.room = room.part(agent);
        patient.asking = Some(link_sandbox_client::routes::Asking {
            agent: "main".into(),
            id: "mainagent".into(),
            wait_secs: 60,
            unbound: true,
            vouches: false,
        });
        let tools: &'static Tools = Box::leak(Box::new(patient));
        let (session, _) = start(tools, &tool, &initialize()).await.ok().unwrap();
        asking.push((tools, Arc::new(tool), session, (root, present)));
    }
    let asks = |which: usize| {
        let (tools, tool, session, _) = &asking[which];
        let (tools, tool, session) = (*tools, tool.clone(), session.clone());
        async move {
            let mut message = call(2, json!({}));
            let waits = std::future::pending();
            let answer = gate(
                tools,
                &tool,
                &session,
                "keep",
                &mut message,
                waits,
                &Default::default(),
            )
            .await;
            answer.err().map(|why| why.to_string())
        }
    };
    // Its refusal, if it has one at once.
    let refused = async |which| {
        tokio::select! {
            biased;
            refused = asks(which) => refused,
            () = std::future::ready(()) => None,
        }
    };
    let mut waiting = tokio::task::JoinSet::new();
    for _ in 0..crate::constants::TOOL_QUESTIONS {
        waiting.spawn(asks(0));
    }
    link_test_kit::wait::eventually_await("they all wait", WITHIN, async || {
        refused(0).await.is_some()
    })
    .await;
    let why = refused(0).await.unwrap();
    assert!(why.contains("questions waiting"), "{why}");
    assert!(why.contains("try again once"), "{why}");
    assert!(refused(1).await.is_some(), "another session of its");
    assert_eq!(refused(2).await, None, "another agent's");
    waiting.shutdown().await;
    assert_eq!(refused(0).await, None, "its callers left");
}

/// A question holds its call as it's asked and as it's shown: with no room
/// for those it isn't asked, and the call says so.
#[tokio::test]
async fn a_question_there_is_no_room_for_isnt_asked() {
    let (tools, root) = tool_running("no-room", &answering(":"));
    let mut tool = load(&tools.dir, "no-room").unwrap();
    tool.ask = Ask::All;
    save(&tools.dir, &tool).unwrap();
    let store = crate::bridges::asks::presences(&tools.dir).unwrap();
    let _present = store.presence("sandbox:t", None).unwrap();
    let (session, _) = start(tools, &tool, &initialize()).await.ok().unwrap();
    let mut message = call(2, json!({"file": "x".repeat(4096)}));
    let _held = tools.room.take(room::PER_AGENT - 4096).unwrap();
    let whose = Default::default();
    let waits = std::future::pending();
    let asked = gate(tools, &tool, &session, "keep", &mut message, waits, &whose);
    let refused = tokio::time::timeout(WITHIN, asked).await;
    let why = refused
        .expect("it's refused at once")
        .err()
        .unwrap()
        .to_string();
    assert!(why.contains("wasn't asked about"), "{why}");
    drop(root);
}

/// A call its server doesn't read waits on that server alone: the lock
/// every agent's calls and your changes to tools take is free, whether the
/// call is part written or waits its turn behind one that is.
#[tokio::test]
async fn a_server_that_reads_nothing_holds_up_no_other_call() {
    let script = r#"read -r line
      printf '{"jsonrpc":"2.0","id":0,"result":{}}\n'
      exec sleep 60"#;
    let (tools, _root) = tool_running("deaf", script);
    let tool = load(&tools.dir, "deaf").unwrap();
    let mut hello = initialize();
    hello["id"] = json!(0);
    let (session, _) = start(tools, &tool, &hello).await.ok().unwrap();
    let kept = tools.keep(session.clone()).unwrap();
    let mut clients = Vec::new();
    for (id, pad) in [(2, 512 * 1024), (3, 0)] {
        let mut message = call(id, json!({}));
        message["params"]["arguments"]["pad"] = json!("x".repeat(pad));
        clients.push(post(tools, "deaf", Some(&kept), &message));
        link_test_kit::wait::eventually_async("the first is on its way", WITHIN, || {
            session.is_sending()
        })
        .await;
        for _ in 0..50 {
            let dir = tools.dir.clone();
            let locked =
                tokio::task::spawn_blocking(move || crate::bridges::tools::policy_fence(&dir));
            tokio::time::timeout(WITHIN, locked)
                .await
                .expect("another's call could be made")
                .unwrap()
                .unwrap();
        }
    }
    assert!(clients.iter().all(|(_, serving)| !serving.is_finished()));
}

const WITHIN: Duration = Duration::from_secs(10);
