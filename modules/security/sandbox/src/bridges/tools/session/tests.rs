use super::*;
use crate::bridges::tools::left::{Follower, Left};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

struct Task(tokio::task::JoinHandle<()>);
impl Drop for Task {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct BrokenInput {
    left: usize,
    flush_fails: bool,
}

impl tokio::io::AsyncWrite for BrokenInput {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
        bytes: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        if self.left == 0 {
            return std::task::Poll::Ready(Err(std::io::ErrorKind::BrokenPipe.into()));
        }
        let accepted = self.left.min(bytes.len());
        self.left -= accepted;
        std::task::Poll::Ready(Ok(accepted))
    }

    fn poll_flush(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(if self.flush_fails {
            Err(std::io::ErrorKind::BrokenPipe.into())
        } else {
            Ok(())
        })
    }

    fn poll_shutdown(
        self: std::pin::Pin<&mut Self>,
        _cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        std::task::Poll::Ready(Ok(()))
    }
}

/// Only a write that delivered no byte can authorize replay elsewhere.
#[tokio::test]
async fn partial_writes_and_failed_flushes_never_authorize_replay() {
    for (left, flush_fails, replayable) in
        [(0, false, true), (5, false, false), (1024, true, false)]
    {
        let (session, _server) = silent();
        *session.stdin.lock().await = Box::new(BrokenInput { left, flush_fails });
        let err = session
            .send(&json!({"id":1,"method":"tools/call"}))
            .await
            .unwrap_err();
        assert_eq!(err.is::<InputGone>(), replayable, "{err:#}");
        assert!(session.ended());
    }
}

/// Calls that `count` callers made of `session`, each allowed by its owner,
/// and left, each followed by `left`.
async fn left_by_their_callers(
    session: &Arc<Session>,
    left: &Arc<Left>,
    count: u64,
) -> link_test_kit::TempDir {
    let root = link_test_kit::TempDir::new("left-calls");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    for id in 0..count {
        let call = json!({"id": id, "method": "tools/call"});
        let mut handed = session.hand(&call, None).await.ok().unwrap();
        handed.application = Some(crate::bridges::asks::tests::application(&dir));
        handed.follower = Some(Follower {
            left: left.clone(),
            agent: "main".into(),
        });
        // Long enough for its follower to start, and its caller leaves.
        let waits = tokio::time::timeout(Duration::from_millis(20), session.answered(handed));
        assert!(waits.await.is_err(), "nobody answers");
    }
    root
}

/// A call whose caller left and whose tool never answers is followed for so
/// long, and its given-up session's server is stopped then.
#[tokio::test]
async fn a_call_nobody_waits_for_keeps_its_server_only_so_long() {
    use tokio::io::AsyncReadExt;
    let (session, mut server) = silent();
    let left = Arc::new(Left::of(8, Duration::from_millis(200)));
    let _root = left_by_their_callers(&session, &left, 1).await;
    session.cut(&mut *session.stdin.lock().await);
    assert_eq!(session.pending().len(), 1, "it's followed");
    drop(session);
    let mut had = String::new();
    let stopped = tokio::time::timeout(SOON, server.read_to_string(&mut had));
    stopped.await.expect("its server is stopped").unwrap();
}

/// An agent has so many calls that nobody waits for: one more, and the
/// oldest is followed no longer.
#[tokio::test]
async fn an_agent_has_only_so_many_calls_nobody_waits_for() {
    let (session, _server) = silent();
    let left = Arc::new(Left::of(2, SOON * 6));
    let _root = left_by_their_callers(&session, &left, 3).await;
    let oldest = || session.pending().len() == 2;
    link_test_kit::wait::eventually_async("the oldest is let go", SOON, oldest).await;
    assert!(session.pending().remove("0").is_none());
}

/// A session over a pipe whose server reads what it's sent and never
/// answers, and the pipe's other end, kept open.
fn silent() -> (Arc<Session>, tokio::io::DuplexStream) {
    let (client, server) = tokio::io::duplex(1 << 20);
    let session = Arc::new(Session {
        tool: "silent".into(),
        started: Started {
            argv: vec![],
            env: Default::default(),
            shared: false,
        },
        stdin: tokio::sync::Mutex::new(Box::new(client)),
        input_fd: None,
        reads: Duration::from_secs(10),
        pending: Mutex::default(),
        word: Default::default(),
        own_client: Default::default(),
        part: Default::default(),
        hints: Mutex::default(),
        calls: Default::default(),
        describes: Default::default(),
        activity: Default::default(),
        ended: Default::default(),
        child: Mutex::new(None),
        serving: Mutex::new(None),
    });
    (session, server)
}

/// [`silent`], whose server's input holds `holds` bytes, and which may read
/// nothing for `reads`; and what the server says, sent by the other end.
fn small(holds: usize, reads: Duration) -> (Arc<Session>, tokio::io::DuplexStream, Task) {
    let (mut session, _server) = silent();
    let (client, server) = tokio::io::duplex(holds);
    let (says, stdin) = tokio::io::split(client);
    let ours = Arc::get_mut(&mut session).unwrap();
    ours.stdin = tokio::sync::Mutex::new(Box::new(stdin));
    ours.reads = reads;
    let reader = Task(tokio::spawn(read_server(Arc::downgrade(&session), says)));
    (session, server, reader)
}

const SOON: Duration = Duration::from_secs(10);

fn long(id: u64) -> Value {
    json!({"id": id, "method": "tools/call", "params": {"text": "x".repeat(9000)}})
}

/// A long message on its way to a server that isn't reading.
async fn on_its_way(
    session: &Arc<Session>,
    id: u64,
) -> tokio::task::JoinHandle<Result<Handed, Unsent>> {
    let ours = session.clone();
    let sending = tokio::spawn(async move { ours.hand(&long(id), None).await });
    let halfway = || session.is_sending();
    link_test_kit::wait::eventually_async("it's on its way", SOON, halfway).await;
    sending
}

/// A server that stopped reading keeps a message no longer than its time:
/// its session ends, and the message is never completed.
#[tokio::test]
async fn a_server_that_stopped_reading_ends_its_session() {
    use tokio::io::AsyncReadExt;
    let (session, mut server, _reader) = small(1024, Duration::from_millis(50));
    let err = session.hand(&long(2), None).await.err().unwrap();
    let Unsent::Failed(err) = err else {
        panic!("its server failed it");
    };
    assert!(err.to_string().contains("read nothing"), "{err:#}");
    assert!(session.ended());
    let call = json!({"id": 1, "method": "tools/call"});
    let next = session.hand(&call, None).await.err().unwrap();
    assert!(next.into_inner().is::<InputGone>(), "nothing more is sent");
    drop(session);
    let mut had = vec![0; 1024];
    server.read_exact(&mut had).await.unwrap();
    assert!(!had.contains(&b'\n'), "half a call");
}

/// A server at work on a call reads nothing for as long as it takes, and
/// answers it: another call given up on its way ends the session, and
/// neither that call nor the server under it.
#[tokio::test]
async fn a_message_given_up_halfway_leaves_the_calls_its_server_has() {
    let (session, mut server, _reader) = small(1024, Duration::from_millis(50));
    let call = json!({"id": 1, "method": "tools/call"});
    let had = session.hand(&call, None).await.ok().unwrap();
    let ours = session.clone();
    let had = tokio::spawn(async move { ours.answered(had).await });
    let given_up = on_its_way(&session, 2).await;
    #[expect(
        clippy::disallowed_methods,
        reason = "well past what an idle server is given"
    )]
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!given_up.is_finished(), "its server is at work");
    given_up.abort();
    assert!(given_up.await.is_err());
    assert!(session.ended());
    assert!(session.hand(&call, None).await.is_err(), "it takes no more");
    let says = b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":\"done\"}\n";
    server.write_all(says).await.unwrap();
    let answer = tokio::time::timeout(SOON, had)
        .await
        .expect("it's answered");
    assert_eq!(answer.unwrap().unwrap()["result"], "done");
}

/// A server that pings and says a long answer before it reads is heard,
/// though a message fills its input: neither waits for the other.
#[tokio::test]
async fn a_server_that_pings_before_it_reads_is_heard() {
    let (session, mut server, _reader) = small(1024, SOON);
    let call = json!({"id": 1, "method": "tools/call"});
    let had = session.hand(&call, None).await.ok().unwrap();
    let ours = session.clone();
    let had = tokio::spawn(async move { ours.answered(had).await });
    let sending = on_its_way(&session, 2).await;
    let done = "y".repeat(9000);
    let says = json!({"jsonrpc": "2.0", "id": "p", "method": "ping"}).to_string()
        + "\n"
        + &json!({"jsonrpc": "2.0", "id": 1, "result": done}).to_string()
        + "\n";
    let said = server.write_all(says.as_bytes());
    let said = tokio::time::timeout(Duration::from_secs(3), said).await;
    said.expect("its answer is read").unwrap();
    assert_eq!(had.await.unwrap().unwrap()["result"], *done);
    // Reading on, it has the message whole, then its ping's answer.
    let mut lines = tokio::io::BufReader::new(server).lines();
    for id in [json!(1), json!(2), json!("p")] {
        let line = lines.next_line().await.unwrap().unwrap();
        assert_eq!(serde_json::from_str::<Value>(&line).unwrap()["id"], id);
    }
    assert!(sending.await.unwrap().is_ok());
}

/// A server that never answers holds at most `MOST_PENDING` calls; the
/// next is refused, not kept.
#[tokio::test]
async fn a_silent_server_holds_only_so_many_calls() {
    let (session, _server) = silent();
    let mut waiting = Vec::new();
    for id in 0..MOST_PENDING {
        let call = json!({"jsonrpc":"2.0","id":id,"method":"tools/call"});
        waiting.push(session.hand(&call, None).await.ok().unwrap());
    }
    let over = json!({"jsonrpc":"2.0","id":MOST_PENDING,"method":"tools/call"});
    let refused = session.hand(&over, None).await.err().unwrap();
    let refused = refused.into_inner();
    assert!(
        format!("{refused:#}").contains("calls waiting"),
        "{refused:#}"
    );
    assert_eq!(session.pending.lock().unwrap().len(), MOST_PENDING);
}

/// A listing replaces what the server said before, a next page adds to
/// it, and no server grows the hints past `MOST_HINTS`.
#[test]
fn a_listing_replaces_the_hints() {
    let (session, _server) = silent();
    let listed = |names: std::ops::Range<usize>| {
        let tools: Vec<Value> = names
            .map(|n| json!({"name": format!("t{n}"), "annotations": {"readOnlyHint": true}}))
            .collect();
        json!({"result": {"tools": tools}})
    };
    session.keep_hints(&listed(0..2), true);
    session.keep_hints(&listed(2..3), false);
    assert_eq!(session.hints.lock().unwrap().len(), 3);
    session.keep_hints(&listed(5..6), true);
    assert_eq!(session.hints_of("t0"), Value::Null);
    assert_eq!(session.hints_of("t5"), json!({"readOnlyHint": true}));
    session.keep_hints(&listed(0..MOST_HINTS + 10), false);
    assert_eq!(session.hints.lock().unwrap().len(), MOST_HINTS);
}

/// A server that puts its `press` in words, and fails the test when it's
/// asked for them.
fn never_asked() -> (Arc<Session>, Task) {
    let (session, server) = silent();
    session.keep_describes(&json!({"result": {"capabilities": {"experimental":
        {"link.local/describe": {"calls": ["press"]}}}}}));
    let reader = Task(tokio::spawn(async move {
        let mut server = tokio::io::BufReader::new(server);
        let mut line = String::new();
        server.read_line(&mut line).await.unwrap();
        panic!("asked: {line}");
    }));
    (session, reader)
}

/// A call that doesn't say whose work it is, where its harness says so of
/// each, is refused before its server hears of it.
#[tokio::test]
async fn a_calls_work_is_checked_before_its_server_puts_it_in_words() {
    let root = link_test_kit::TempDir::new("work-before-words");
    let dir = link_files::layout::Hidden::Sandboxes.at(&root);
    let mut tools = super::super::route::Tools::new("main", dir, vec![]);
    tools.asking = Some(link_sandbox_client::routes::Asking {
        agent: "main".into(),
        id: "mainagent".into(),
        wait_secs: 60,
        unbound: false,
        vouches: false,
    });
    let argv = vec!["serve".into()];
    let tool = super::super::Tool::here("fake", argv, &[], super::super::Ask::All, vec![]).unwrap();
    let (session, _reader) = never_asked();
    let mut call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "press", "arguments": {}, "_meta": {"link.local/thread": "chat:one"}}});
    let whose = Default::default();
    let gated = super::super::gating::gate(
        &tools,
        &tool,
        &session,
        "press",
        &mut call,
        std::future::pending(),
        &whose,
    );
    let refused = tokio::time::timeout(Duration::from_secs(5), gated)
        .await
        .expect("its server was asked")
        .err()
        .expect("a call of no work was let through");
    assert!(refused.to_string().contains("work"), "{refused}");
}

/// A call whose `_meta` is no table is refused before its server is asked
/// to put it in words, since what was asked would have nowhere to go.
#[tokio::test]
async fn a_call_in_words_needs_its_meta_a_table() {
    let (session, _reader) = never_asked();
    for meta in [json!(["x"]), json!("x"), json!(1)] {
        let mut call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "press", "_meta": meta}});
        let asked = super::super::gating::described(&session, "press", &mut call);
        let refused = tokio::time::timeout(Duration::from_secs(5), asked)
            .await
            .expect("its server was asked")
            .unwrap_err();
        assert!(refused.contains("_meta"), "{refused}");
    }
}

/// A call whose answer there's no room for ran all the same: it's told what
/// it did stands, never to be sent again.
#[tokio::test]
async fn an_answer_there_is_no_room_for_says_its_call_ran() {
    use super::super::room::Full;
    for full in [Full::TooLarge, Full::Agent, Full::Shared] {
        let (session, _server) = silent();
        let call = json!({"id":1,"method":"tools/call"});
        let handed = session.hand(&call, None).await.ok().unwrap();
        session.unheld(br#"{"id":1,"result":{}}"#, full);
        let answer = handed.answer.await.unwrap();
        let why = answer["error"]["message"].as_str().unwrap();
        assert!(why.contains("what it did stands"), "{why}");
        assert!(!why.contains("try again"), "{why}");
    }
}

/// What's kept of such a call is what its tool said came of it.
#[tokio::test]
async fn an_answer_there_is_no_room_for_keeps_its_own_outcome() {
    use link_interactions::approval::EffectOutcome;
    for (said, done) in [
        (r#""result":{"content":[]}"#, true),
        (r#""result":{"content":[],"isError":false}"#, true),
        (r#""result":{"content":[],"isError":true}"#, false),
        (r#""error":{"code":1,"message":"no"}"#, false),
    ] {
        let (session, _server) = silent();
        let call = json!({"id":1,"method":"tools/call"});
        let handed = session.hand(&call, None).await.ok().unwrap();
        let line = format!(r#"{{"id":1,{said}}}"#);
        session.unheld(line.as_bytes(), super::super::room::Full::Agent);
        match super::answered::outcome(&Ok(handed.answer.await.unwrap())) {
            EffectOutcome::Applied { .. } => assert!(done, "{said}"),
            EffectOutcome::Failed { .. } => assert!(!done, "{said}"),
            EffectOutcome::Unknown { reason } => panic!("{said}: {reason}"),
        }
    }
}

/// A message given up partway leaves its server half a line, which the next
/// would be read as the rest of: the session is ended, and nothing more is
/// written.
#[tokio::test]
async fn a_message_given_up_partway_ends_its_session() {
    let (session, _server) = silent();
    let (input, _unread) = tokio::io::duplex(16);
    *session.stdin.lock().await = Box::new(input);
    let long = json!({"id":1,"method":"tools/call","params":"x".repeat(64)});
    tokio::select! {
        biased;
        sent = session.send(&long) => panic!("it was read: {sent:?}"),
        () = std::future::ready(()) => {}
    }
    assert!(session.ended());
    let next = json!({"id":2,"method":"tools/call"});
    let next = tokio::time::timeout(Duration::from_secs(10), session.send(&next)).await;
    let err = next.expect("it's refused at once").unwrap_err();
    assert!(err.is::<InputGone>(), "{err:#}");
}

/// A request given up before any of it is sent keeps no place, as if its
/// caller still waited.
#[tokio::test]
async fn a_request_given_up_unsent_keeps_no_place() {
    let (session, _server, _reader) = small(16, SOON);
    // Its input is full already.
    session
        .stdin
        .lock()
        .await
        .write_all(&[b' '; 16])
        .await
        .unwrap();
    let list = json!({"id": 1, "method": "tools/list"});
    let ours = session.clone();
    let asks = tokio::spawn(async move { ours.request(&list).await });
    let waits = || session.pending().len() == 1;
    link_test_kit::wait::eventually_async("it waits", SOON, waits).await;
    asks.abort();
    assert!(asks.await.is_err());
    assert!(session.pending().is_empty());
}

/// A call behind one given up halfway hears that its session ended, never
/// that its server closed its output, which it didn't.
#[tokio::test]
async fn a_call_behind_a_cut_session_hears_what_happened() {
    let (session, _server, _reader) = small(1024, SOON);
    let halfway = on_its_way(&session, 2).await;
    let ours = session.clone();
    let behind = json!({"id": 3, "method": "tools/call"});
    let behind = tokio::spawn(async move { ours.hand(&behind, None).await.err() });
    tokio::task::yield_now().await;
    halfway.abort();
    assert!(halfway.await.is_err());
    let why = behind.await.unwrap().expect("it's refused").into_inner();
    assert!(!format!("{why:#}").contains("closed its output"), "{why:#}");
}

/// A bridge that ends first ends its tools' servers whole, one still being
/// given its time to stop too, and what one started in a session of its own.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_bridge_ends_its_servers_before_itself() {
    let root = link_test_kit::TempDir::new("finish");
    let at = root.join("pid");
    let script = format!(
        "setsid -f sh -c 'echo $$ > {0}.new; mv {0}.new {0}; exec sleep 300'; \
         trap '' TERM; while :; do sleep 1; done",
        at.display()
    );
    let tool: crate::bridges::tools::Tool = serde_json::from_value(json!({
        "id": "t1t2t3t4t5t6", "name": "slow", "argv": ["/bin/sh", "-c", script],
        "env": {"PATH": "/usr/bin:/bin"}, "ask": "none"
    }))
    .unwrap();
    let network = link_sandbox_contract::owner_network::OwnerNetwork::here();
    let session = Session::start(&tool, &[], &network).unwrap();
    let started = || std::fs::read_to_string(&at).ok();
    let pid = link_test_kit::wait::eventually_async("its program", SOON, started).await;
    drop(session);
    crate::bridges::stop::finish();
    // Killed is ended, reaped by its new parent or not yet.
    let stat = std::fs::read_to_string(format!("/proc/{}/stat", pid.trim())).unwrap_or_default();
    let runs = !stat.is_empty() && !stat.contains(") Z ") && !stat.contains(") X ");
    let pid: libc::pid_t = pid.trim().parse().unwrap();
    // SAFETY: a signal to the program this test started.
    unsafe { libc::kill(pid, libc::SIGKILL) };
    assert!(!runs, "what the server detached outlived the bridge's end");
}
