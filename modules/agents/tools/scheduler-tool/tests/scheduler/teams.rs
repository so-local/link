//! A message between teammates, through the program as Link runs it:
//! `serve` takes the agent's `send`, and `run` carries it to the
//! teammate's bridge's way in (`--way-in-of`). The call waits for the
//! teammate's answer and gives it back; one later than its wait comes
//! back to the agent's own way in, as a message from the teammate. Both ways in are
//! the test's, each a Unix socket taking a bridge's call, proved as the
//! scout, and answering one line.

use std::io::Write;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use link_test_kit::TempDir;
use serde_json::{Value, json};

const SCOUT: &str = "a1b2c3d4e5f6";
const WRITER: &str = "g7h8j9k0m1n2";

fn dir() -> TempDir {
    TempDir::new("teams")
}

/// A bridge's way in at `socket`, checking calls against the keyring
/// in `keys`: what it's handed, and by whom, kept; each answered with
/// `answer`.
fn way_in(socket: &Path, keys: &Path, answer: &'static str) -> Arc<Mutex<Vec<Value>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = seen.clone();
    link_agent_contract::testing::stand_in_bridge(socket, keys, move |who, mut firing: Value| {
        firing["by"] = json!(who.agent);
        kept.lock().unwrap().push(firing);
        json!({"answer": answer})
    });
    seen
}

/// The caps and teams both halves take.
fn args(state: &Path) -> Vec<String> {
    [
        "--state",
        &state.display().to_string(),
        "--per-day",
        "100",
        "--subagents",
        "5",
        "--hops",
        "8",
        "--late",
        "run",
        "--time-zone",
        "local",
        "--agent-id",
        SCOUT,
        "--team-id",
        "research=t4m9q2x7k1ab",
        "--teammate",
        &format!("research/writer={WRITER}"),
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// A teammate that doesn't answer within the call's wait: the call says
/// so, and the answer comes back later as a message from the teammate.
#[test]
fn a_teammates_answer_comes_back_through_the_ways_in() {
    let dir = dir();
    let state = dir.join("state");
    // The scout's `send`, in its Telegram conversation, with no runner
    // yet to carry it: it waits a second and says the answer comes later.
    let answer = sent(&dir, &state, &["--wait", "1s"], Duration::from_secs(30));
    assert_eq!(answer["result"]["isError"], Value::Null, "{answer}");
    let reply = &answer["result"]["structuredContent"]["sent"][0]["reply"];
    assert_eq!(reply["kind"], "later", "{answer}");
    assert!(
        reply["why"].as_str().unwrap().contains("comes back here"),
        "{answer}"
    );

    // The runner: the scout's way in, and the writer's.
    let (own, theirs) = (dir.join("scout.sock"), dir.join("writer.sock"));
    let keys = dir.join("keys");
    link_store_contract::testing::bound(&keys, SCOUT);
    let scout = way_in(&own, &keys, "");
    let writer = way_in(&theirs, &keys, "Drafted: three pages.");
    let mut run = runner(&dir, &state, &own, &theirs, &keys);
    link_test_kit::wait::eventually("the answer back", Duration::from_secs(30), || {
        !scout.lock().unwrap().is_empty()
    });
    let _ = run.kill();
    let _ = run.wait();
    let writer = writer.lock().unwrap().clone();
    assert_eq!(writer.len(), 1);
    // Proved as the scout, its message from it.
    assert_eq!(writer[0]["by"], SCOUT);
    assert_eq!(writer[0]["from"], format!("agent:{SCOUT}"));
    assert_eq!(writer[0]["thread"], format!("agent-{SCOUT}"));
    assert_eq!(writer[0]["text"], "Draft the report.");
    assert_eq!(writer[0]["answer"], "nowhere");
    assert_eq!(writer[0]["hops"], 1);
    let scout = scout.lock().unwrap().clone();
    assert_eq!(scout.len(), 1);
    // The writer's answer, handed to the scout's own way in by the
    // scout's runner, as the scout.
    assert_eq!(scout[0]["by"], SCOUT);
    assert_eq!(scout[0]["from"], format!("agent:{WRITER}"));
    assert_eq!(scout[0]["thread"], "telegram:42");
    assert_eq!(scout[0]["text"], "Drafted: three pages.");
    assert_eq!(scout[0]["answer"], "chat");
    assert_eq!(scout[0]["hops"], 2);
}

/// The scout's `serve`, with `flags` besides the caps and teams: its
/// answer to one `send` of "Draft the report." to the writer from the
/// scout's Telegram conversation, within `deadline`.
fn sent(dir: &Path, state: &Path, flags: &[&str], deadline: Duration) -> Value {
    let program = env!("CARGO_BIN_EXE_lnk-scheduler-tool");
    let mut serve = link_test_kit::env::command(program, dir);
    serve
        .arg("serve")
        .args(["--floor", "owner"])
        .args(args(state))
        .args(flags)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut serve = serve.spawn().unwrap();
    let mut input = serve.stdin.take().unwrap();
    let meta = json!({"link.local/standing": "owner", "link.local/thread": "telegram:42",
        "link.local/hops": 0});
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "send", "arguments": {"to": "writer", "message": "Draft the report."},
        "_meta": meta}});
    writeln!(input, "{call}").unwrap();
    drop(input);
    let (done, ended) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = done.send(serve.wait_with_output());
    });
    let output = link_test_kit::wait::eventually("serve's answer to send", deadline, || {
        ended.try_recv().ok()
    })
    .unwrap();
    serde_json::from_slice(&output.stdout).unwrap()
}

/// The scout's runner, carrying its jobs to the writer's way in at
/// `theirs` and back to its own at `own`, proved with `keys`.
fn runner(dir: &Path, state: &Path, own: &Path, theirs: &Path, keys: &Path) -> std::process::Child {
    let program = env!("CARGO_BIN_EXE_lnk-scheduler-tool");
    link_test_kit::env::command(program, dir)
        .arg("run")
        .args(args(state))
        .args(["--timeout", "30s", "--way-in", &own.display().to_string()])
        .args(["--as", SCOUT, "--keyring", &keys.display().to_string()])
        .args(["--way-in-of", &format!("{WRITER}={}", theirs.display())])
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

/// A lead asked by a person asks a teammate: its `send` waits for the
/// teammate's answer and gives it back as the call's result, so the
/// lead answers the person with it in the same turn. The answer never
/// comes back again as a message of its own, which would start a turn
/// no one waits on.
#[test]
fn a_send_waits_for_the_teammates_answer_and_carries_it() {
    let dir = dir();
    let state = dir.join("state");
    let (own, theirs) = (dir.join("scout.sock"), dir.join("writer.sock"));
    let keys = dir.join("keys");
    link_store_contract::testing::bound(&keys, SCOUT);
    let scout = way_in(&own, &keys, "");
    let writer = way_in(&theirs, &keys, "Drafted: three pages.");
    let mut run = runner(&dir, &state, &own, &theirs, &keys);
    let answer = sent(&dir, &state, &[], Duration::from_secs(30));
    let _ = run.kill();
    let _ = run.wait();
    assert_eq!(answer["result"]["isError"], Value::Null, "{answer}");
    let sent = &answer["result"]["structuredContent"]["sent"];
    assert_eq!(sent[0]["to"], "writer", "{answer}");
    assert_eq!(
        sent[0]["reply"],
        json!({"kind": "answered", "answer": "Drafted: three pages."}),
        "{answer}"
    );
    assert_eq!(writer.lock().unwrap().len(), 1);
    // Carried in the call, the answer isn't handed to the scout again.
    assert!(
        scout.lock().unwrap().is_empty(),
        "{:?}",
        scout.lock().unwrap()
    );
}

/// What the scout's `send` to the writer says of it, given back long before
/// the call's wait would end.
fn told(dir: &Path, state: &Path) -> Value {
    let answer = sent(dir, state, &[], Duration::from_secs(20));
    assert_eq!(answer["result"]["isError"], Value::Null, "{answer}");
    answer["result"]["structuredContent"]["sent"][0]["reply"].clone()
}

/// A teammate that isn't running: the call says so at once and that the
/// message waits, rather than waiting in silence. Once the teammate runs,
/// it has the message, once, and its answer comes back.
#[test]
fn a_teammate_that_isnt_running_is_said_at_once() {
    let dir = dir();
    let state = dir.join("state");
    let (own, theirs) = (dir.join("scout.sock"), dir.join("writer.sock"));
    let keys = dir.join("keys");
    link_store_contract::testing::bound(&keys, SCOUT);
    let scout = way_in(&own, &keys, "");
    let mut run = runner(&dir, &state, &own, &theirs, &keys);
    let reply = told(&dir, &state);
    assert_eq!(reply["kind"], "later", "{reply}");
    let why = reply["why"].as_str().unwrap();
    for word in ["writer isn't running", "waits", "comes back here"] {
        assert!(why.contains(word), "{word}: {why}");
    }
    assert!(scout.lock().unwrap().is_empty());
    let writer = way_in(&theirs, &keys, "Drafted: three pages.");
    link_test_kit::wait::eventually("the answer back", Duration::from_secs(40), || {
        !scout.lock().unwrap().is_empty()
    });
    let _ = run.kill();
    let _ = run.wait();
    assert_eq!(writer.lock().unwrap().len(), 1);
    let scout = scout.lock().unwrap().clone();
    assert_eq!(scout.len(), 1);
    assert_eq!(scout[0]["text"], "Drafted: three pages.");
}

/// A teammate that stops while its answer is waited for: the wait ends
/// with that.
#[test]
fn a_teammate_that_stops_while_waited_for_is_said_at_once() {
    let dir = dir();
    let state = dir.join("state");
    let (own, theirs) = (dir.join("scout.sock"), dir.join("writer.sock"));
    let keys = dir.join("keys");
    link_store_contract::testing::bound(&keys, SCOUT);
    let _scout = way_in(&own, &keys, "");
    let listener = std::os::unix::net::UnixListener::bind(&theirs).unwrap();
    // It has the call, and ends.
    std::thread::spawn(move || drop(listener.accept()));
    let mut run = runner(&dir, &state, &own, &theirs, &keys);
    let reply = told(&dir, &state);
    let _ = run.kill();
    let _ = run.wait();
    assert_eq!(reply["kind"], "later", "{reply}");
    let why = reply["why"].as_str().unwrap();
    for word in ["writer went away before it answered", "tried again"] {
        assert!(why.contains(word), "{word}: {why}");
    }
}

/// A teammate whose model fails it for now: the wait ends with why, in the
/// words its bridge gave for a teammate, though it's tried again.
#[test]
fn a_teammate_whose_model_fails_it_is_said_at_once() {
    let dir = dir();
    let state = dir.join("state");
    let (own, theirs) = (dir.join("scout.sock"), dir.join("writer.sock"));
    let keys = dir.join("keys");
    link_store_contract::testing::bound(&keys, SCOUT);
    let _scout = way_in(&own, &keys, "");
    link_agent_contract::testing::stand_in_bridge(
        &theirs,
        &keys,
        |_, _: Value| json!({"error": "its provider is busy", "why": "failed"}),
    );
    let mut run = runner(&dir, &state, &own, &theirs, &keys);
    let reply = told(&dir, &state);
    let _ = run.kill();
    let _ = run.wait();
    assert_eq!(reply["kind"], "later", "{reply}");
    let why = reply["why"].as_str().unwrap();
    for word in ["writer", "its provider is busy", "tried again"] {
        assert!(why.contains(word), "{word}: {why}");
    }
}
