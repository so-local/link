//! Callers that leave, and callers whose messages share a session.

use super::*;
use crate::bridges::tools::room::PER_AGENT;
use link_test_kit::wait::eventually_async;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::io::AsyncWriteExt as _;

const SOON: Duration = Duration::from_secs(10);

/// A session of a tool `name`, whose server is `script`.
async fn started(
    name: &str,
    script: &str,
) -> (&'static Tools, link_test_kit::TempDir, Arc<Session>, String) {
    let (tools, root) = tool_running(name, script);
    let (mut client, serving) = post(tools, name, None, &initialize());
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    serving.await.unwrap().unwrap();
    let id = answer
        .lines()
        .find_map(|l| l.strip_prefix("Mcp-Session-Id: "))
        .expect("a session")
        .trim()
        .to_string();
    let session = tools.session(&id, name).unwrap();
    (tools, root, session, id)
}

/// A notification whose client left waits for no server that isn't reading.
#[tokio::test]
async fn a_notification_goes_as_its_client_leaves() {
    let script = r#"IFS= read -r line
printf '{"jsonrpc":"2.0","id":1,"result":{}}\n'
exec sleep 600"#;
    let (tools, _root, _session, id) = started("unread", script).await;
    let told = json!({"jsonrpc": "2.0", "method": "notifications/progress",
        "params": {"p": "x".repeat(20_000)}});
    let mut serving = Vec::new();
    for _ in 0..8 {
        let (client, served) = post(tools, "unread", Some(&id), &told);
        serving.push(served);
        tokio::task::yield_now().await;
        drop(client);
    }
    let done = || serving.iter().all(|served| served.is_finished());
    eventually_async("each is let go", SOON, done).await;
}

/// Two calls waiting under one ID, which their client picks, each get their
/// own answer.
#[tokio::test]
async fn calls_under_one_id_get_their_own_answers() {
    let script = r#"IFS= read -r line
printf '{"jsonrpc":"2.0","id":1,"result":{}}\n'
IFS= read -r list; IFS= read -r call
of() { printf '%s' "$1" | sed 's/.*"id":\([^,}]*\).*/\1/'; }
printf '{"jsonrpc":"2.0","id":%s,"result":"list"}\n' "$(of "$list")"
printf '{"jsonrpc":"2.0","id":%s,"result":"call"}\n' "$(of "$call")"
exec sleep 600"#;
    let (tools, _root, session, id) = started("same", script).await;
    let list = json!({"id": 5, "jsonrpc": "2.0", "method": "tools/list"});
    let call = json!({"id": 5, "jsonrpc": "2.0", "method": "tools/call",
        "params": {"name": "write", "arguments": {}}});
    let (mut first, _serving) = post(tools, "same", Some(&id), &list);
    let waits = || session.pending().len() == 1;
    eventually_async("the first waits", SOON, waits).await;
    let (mut second, _serving) = post(tools, "same", Some(&id), &call);
    for (client, own) in [(&mut first, "list"), (&mut second, "call")] {
        let mut answer = String::new();
        let read = client.read_to_string(&mut answer);
        let read = tokio::time::timeout(SOON, read).await;
        read.expect("it's answered").unwrap();
        assert!(answer.contains(&format!(r#""{own}""#)), "{own}: {answer}");
        assert!(answer.contains(r#""id":5"#), "its own ID: {answer}");
    }
}

/// A session full of waiting calls refuses the next, and goes on.
#[tokio::test]
async fn a_full_session_refuses_one_call_and_goes_on() {
    let script = r#"IFS= read -r line
printf '{"jsonrpc":"2.0","id":1,"result":{}}\n'
while IFS= read -r line; do :; done"#;
    let (tools, _root, session, id) = started("full", script).await;
    let list = |id: usize| json!({"id": id, "jsonrpc": "2.0", "method": "tools/list"});
    let mut waiting = Vec::new();
    for n in 0..64 {
        waiting.push(post(tools, "full", Some(&id), &list(100 + n)));
    }
    let full = || session.pending().len() == 64;
    eventually_async("it's full", SOON, full).await;
    let (mut client, _serving) = post(tools, "full", Some(&id), &list(7));
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    assert!(answer.contains("calls waiting on it already"), "{answer}");
    assert!(tools.session(&id, "full").is_some(), "its session goes on");
}

/// Answers its start, says in `$HERE/pids` which process it is, and reads
/// on, answering nothing.
const SILENT: &str = r#"printf '%s\n' $$ >> "$HERE/pids"
while IFS= read -r line; do
  case "$line" in *'"method":"initialize"'*)
    id=$(printf '%s' "$line" | sed -n 's/.*"id":\([^,}]*\).*/\1/p')
    printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id" ;;
  esac
done"#;

/// A grant taken back while a call's body still arrives makes no call: what
/// was read as its head came is old by then.
#[tokio::test]
#[expect(clippy::disallowed_methods, reason = "past what a grant is good for")]
async fn a_grant_taken_back_as_the_body_arrives_makes_no_call() {
    let script = r#"while IFS= read -r line; do
  case "$line" in *tools/call*) echo called >> "$HERE/calls" ;; esac
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([^,}]*\).*/\1/p')
  [ -n "$id" ] && printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id"
done"#;
    let (tools, _root, _session, id) = started("slow-body", script).await;
    let granted = Arc::new(AtomicBool::new(true));
    let still = granted.clone();
    let reach = Reach::asking(move || {
        let tools = match still.load(Ordering::SeqCst) {
            true => vec!["slow-body".to_string()],
            false => vec![],
        };
        Ok(Authority::Agent(link_sandbox_client::grants::Current {
            tools,
            ..Default::default()
        }))
    });
    let body = serde_json::to_vec(&json!({"id": 5, "jsonrpc": "2.0", "method": "tools/call",
        "params": {"name": "write", "arguments": {}}}))
    .unwrap();
    let head = format!(
        "POST {}slow-body HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\nMcp-Session-Id: {id}\r\n\r\n",
        link_sandbox_client::routes::TOOLS,
        body.len()
    );
    let (mut client, server) = tokio::io::duplex(64 * 1024);
    let (first, rest) = (body[..20].to_vec(), body[20..].to_vec());
    let serving = tokio::spawn(async move {
        let server = link_sandbox_route::Unsaid(server);
        serve(
            server,
            head.as_bytes(),
            first,
            tools,
            &Authority::Run,
            &reach,
        )
        .await
    });
    tokio::time::sleep(crate::constants::GRANT_FRESH).await;
    granted.store(false, Ordering::SeqCst);
    tokio::time::sleep(crate::constants::GRANT_FRESH).await;
    client.write_all(&rest).await.unwrap();
    let mut answer = String::new();
    client.read_to_string(&mut answer).await.unwrap();
    assert!(serving.await.unwrap().is_err());
    assert!(answer.contains("taken from this sandbox"), "{answer}");
    assert!(!tools.dir.join("calls").exists());
}

/// A call its server has whole holds none of its agent's memory: a few large
/// ones waiting on a slow server refuse no other.
#[tokio::test]
async fn a_call_at_its_server_holds_no_memory() {
    let script = r#"IFS= read -r line
printf '{"jsonrpc":"2.0","id":1,"result":{}}\n'
cat > /dev/null"#;
    let (tools, _root, session, id) = started("reads", script).await;
    let text = "x".repeat(7 << 20);
    let mut waiting = Vec::new();
    for n in 0..5 {
        let call = json!({"id": n, "jsonrpc": "2.0", "method": "tools/call",
            "params": {"name": "write", "arguments": {"text": text}}});
        let (client, serving) = post(tools, "reads", Some(&id), &call);
        let has = || session.pending().len() == n + 1 && !session.is_sending();
        eventually_async("its server has it", SOON, || has() || serving.is_finished()).await;
        assert!(!serving.is_finished(), "call {n} is refused");
        waiting.push((client, serving));
    }
    let free = || tools.room.take(PER_AGENT).is_ok();
    eventually_async("nothing of them is held", SOON, free).await;
}

/// A call that needs no yes.
fn call(n: usize) -> Value {
    json!({"id": 5, "jsonrpc": "2.0", "method": "tools/call",
        "params": {"name": "write", "arguments": {"n": n}}})
}

/// How many of the servers that ran in `tools`' folder still do.
fn alive(tools: &Tools) -> usize {
    let pids = std::fs::read_to_string(tools.dir.join("pids")).unwrap();
    let runs = |pid: &&str| {
        // SAFETY: signal 0 only asks whether the process is there.
        unsafe { libc::kill(pid.parse().unwrap(), 0) == 0 }
    };
    pids.lines().filter(runs).count()
}

/// Calls whose callers left, each in a session of its own, keep no more
/// servers than an agent may have sessions.
#[tokio::test]
async fn an_agent_piles_up_no_servers() {
    // Reads its start and one call.
    let script = r#"printf '%s\n' $$ >> "$HERE/pids"
IFS= read -r line
printf '{"jsonrpc":"2.0","id":1,"result":{}}\n'
IFS= read -r line
exec sleep 600"#;
    let (tools, _root, session, _id) = started("piles", script).await;
    drop(session);
    for n in 0..40 {
        let (client, serving) = post(tools, "piles", None, &initialize());
        let answer = held::answered(client).await;
        serving.await.unwrap().unwrap();
        let id = answer
            .lines()
            .find_map(|l| l.strip_prefix("Mcp-Session-Id: "))
            .expect("a session")
            .trim();
        let session = tools.session(id, "piles").unwrap();
        let (client, serving) = post(tools, "piles", Some(id), &call(n));
        let has = || session.pending().len() == 1;
        eventually_async("its server has it", SOON, has).await;
        drop(client);
        assert!(serving.await.unwrap().is_err());
        // Every other one has half of another call too, given up.
        if n % 2 == 0 {
            let mut long = call(100 + n);
            long["params"]["arguments"]["text"] = json!("x".repeat(300_000));
            let (client, serving) = post(tools, "piles", Some(id), &long);
            eventually_async("half of it is sent", SOON, || session.is_sending()).await;
            drop(client);
            assert!(serving.await.unwrap().is_err());
        }
    }
    let few = || alive(tools) <= crate::settings::get().tool_sessions;
    eventually_async("the others are stopped", SOON, few).await;
    tools.sessions.lock().unwrap().clear();
    let none = || alive(tools) == 0;
    eventually_async("those of its sessions are too", SOON, none).await;
}

/// A session whose calls' callers left has room for the next.
#[tokio::test]
async fn calls_nobody_waits_for_fill_no_session() {
    let (tools, _root, session, id) = started("left-full", SILENT).await;
    for n in 0..70 {
        let (client, serving) = post(tools, "left-full", Some(&id), &call(n));
        let before = session.pending().len();
        let has = || session.pending().len() > before || serving.is_finished();
        eventually_async("its server has it", SOON, has).await;
        assert!(!serving.is_finished(), "call {n} is refused");
        drop(client);
        assert!(serving.await.unwrap().is_err());
        assert!(session.pending().is_empty(), "nobody waits for it");
    }
}

/// A call cancelled once its server has it is told there, by the ID it has
/// there, and no other call is: not one by that number, which is another's.
#[tokio::test]
async fn a_cancel_reaches_its_server_by_the_id_it_has_there() {
    let script = r#"while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([^,}]*\).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id" ;;
    *cancelled*) printf '%s\n' "$line" >> "$HERE/cancelled" ;;
    *) printf '%s\n' "$id" >> "$HERE/called" ;;
  esac
done"#;
    let (tools, _root, _session, id) = started("cancels", script).await;
    let said = |file: &str| std::fs::read_to_string(tools.dir.join(file)).unwrap_or_default();
    let list = json!({"id": 5, "jsonrpc": "2.0", "method": "tools/list"});
    let _waiting = post(tools, "cancels", Some(&id), &list);
    eventually_async("its server has it", SOON, || said("called").ends_with('\n')).await;
    let own: u64 = said("called").trim().parse().unwrap();
    assert_ne!(own, 5);
    // Its server's own number names no call of the client's.
    for theirs in [own, 5] {
        let cancel = json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
            "params": {"requestId": theirs, "reason": "changed my mind"}});
        let (client, serving) = post(tools, "cancels", Some(&id), &cancel);
        assert!(held::answered(client).await.starts_with("HTTP/1.1 202"));
        serving.await.unwrap().unwrap();
    }
    eventually_async("it's told", SOON, || said("cancelled").ends_with('\n')).await;
    let told: Value = serde_json::from_str(said("cancelled").trim()).unwrap();
    assert_eq!(told["params"]["requestId"], own);
    assert_eq!(told["params"]["reason"], "changed my mind");
}

/// Notes the ID of each call it's sent, and each word that one is cancelled.
const NOTES: &str = r#"while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([^,}]*\).*/\1/p')
  case "$line" in
    *'"method":"initialize"'*) printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id" ;;
    *cancelled*) printf '%s\n' "$line" >> "$HERE/cancelled" ;;
    *) printf '%s\n' "$id" >> "$HERE/called" ;;
  esac
done"#;

/// A server is told its call is cancelled once whoever made it leaves.
#[tokio::test]
async fn a_server_is_told_its_caller_left() {
    let (tools, _root, _session, id) = started("told", NOTES).await;
    let said = |file: &str| std::fs::read_to_string(tools.dir.join(file)).unwrap_or_default();
    let list = json!({"id": 5, "jsonrpc": "2.0", "method": "tools/list"});
    let (client, _serving) = post(tools, "told", Some(&id), &list);
    eventually_async("its server has it", SOON, || said("called").ends_with('\n')).await;
    drop(client);
    eventually_async("it's told", SOON, || said("cancelled").ends_with('\n')).await;
    let told: Value = serde_json::from_str(said("cancelled").trim()).unwrap();
    let own: u64 = said("called").trim().parse().unwrap();
    assert_eq!(told["params"]["requestId"], own);
    assert_eq!(told["params"]["reason"], "client disconnected");
}

/// A call answered as its client leaves was answered: nothing says it was
/// given up.
#[tokio::test]
async fn a_call_answered_as_its_client_leaves_isnt_given_up() {
    let (tools, _root, session, id) = started("just-then", NOTES).await;
    let list = json!({"id": 5, "jsonrpc": "2.0", "method": "tools/list"});
    // Which of the two is looked at first may be chance.
    for call in 1..=16 {
        let (client, serving) = post(tools, "just-then", Some(&id), &list);
        let own = || {
            let called = std::fs::read_to_string(tools.dir.join("called")).ok()?;
            let own = called.lines().nth(call - 1)?.to_string();
            called.ends_with('\n').then_some(own)
        };
        let own = eventually_async("its server has it", SOON, own).await;
        let asker = session.pending().remove(&own).unwrap();
        let answer = json!({"jsonrpc": "2.0", "id": own, "result": {}});
        let answered = crate::bridges::tools::session::Answered::new(answer, None);
        assert!(asker.send(answered).is_ok());
        drop(client);
        if let Err(err) = serving.await.unwrap() {
            assert!(!err.to_string().contains("the client left before"), "{err}");
        }
    }
}
