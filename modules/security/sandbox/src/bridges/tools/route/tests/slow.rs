//! A tool that answers `initialize` and then reads nothing until it's let:
//! a call to it longer than its input holds waits, and only that call.

use super::*;
use link_interactions::questions::{Found, Outcome, Questions, Settled};
use link_interactions::stops::{Change, Stops};
use link_interactions::{Ingress, InputKind, sources};
use link_test_kit::wait::eventually_async;
use std::sync::atomic::{AtomicBool, Ordering};

const NAME: &str = "slow";
const CHAT: &str = "telegram:42";
const SOON: Duration = Duration::from_secs(10);
/// Reads on once `$HERE/read` is there, and says in `$HERE/calls` when it's
/// called. It closes its output once `$HERE/close` is there.
const SLOW: &str = r#"IFS= read -r line
printf '{"jsonrpc":"2.0","id":1,"result":{}}\n'
while [ ! -e "$HERE/read" ]; do
  if [ -e "$HERE/close" ]; then exec >&-; fi
  sleep 0.02
done
while IFS= read -r line; do
  case "$line" in *'"method":"tools/call"'*) echo called >> "$HERE/calls" ;; esac
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([^,}]*\).*/\1/p')
  [ -n "$id" ] && printf '{"jsonrpc":"2.0","id":%s,"result":{}}\n' "$id"
done"#;

/// A call its owner said yes to, halfway to a tool that isn't reading.
struct Halfway {
    tools: &'static Tools,
    client: tokio::io::DuplexStream,
    serving: tokio::task::JoinHandle<anyhow::Result<()>>,
    /// Whether the sandbox may still reach the tool.
    granted: Arc<AtomicBool>,
    asked: (link_interactions::Requester, link_interactions::RequestId),
    session: Arc<Session>,
    _root: link_test_kit::TempDir,
    _present: Box<dyn std::any::Any>,
}

async fn halfway() -> Halfway {
    on_its_way(300_000, |_| ()).await.0
}

/// A call of `long` bytes its owner said yes to, with `held` taken before
/// they did.
async fn on_its_way<H>(long: usize, held: impl FnOnce(&Tools) -> H) -> (Halfway, H) {
    let (tools, root, session, present) =
        asking_running(NAME, SLOW, Ask::All, Box::new(|_| {})).await;
    let granted = Arc::new(AtomicBool::new(true));
    let still = granted.clone();
    let reach = Reach::asking(move || {
        let tools = match still.load(Ordering::SeqCst) {
            true => vec![NAME.to_string()],
            false => vec![],
        };
        Ok(Authority::Agent(link_sandbox_client::grants::Current {
            tools,
            ..Default::default()
        }))
    });
    let approvals = crate::bridges::asks::approvals(&tools.dir).unwrap();
    let number = Stops::of(&approvals, "mainagent")
        .unwrap()
        .make()
        .unwrap()
        .number;
    let call = json!({"id": 5, "jsonrpc": "2.0", "method": "tools/call", "params": {
        "name": "write", "arguments": {"text": "x".repeat(long)},
        "_meta": {"link.local/thread": CHAT, "link.local/number": number,
            "link.local/call": "call-1"}}});
    let (client, server) = tokio::io::duplex(64 * 1024);
    let serving = sent(
        server,
        tools,
        NAME,
        Some(&session),
        &call,
        Authority::Run,
        reach,
    );
    let code = asked(&tools.dir).await;
    let question = questions(tools).find(&code).unwrap().unwrap();
    let question = question.asked.question();
    let asked = (question.requester.clone(), question.id.clone());
    let held = held(tools);
    let said = crate::bridges::asks::answer(&tools.dir, &code, true).unwrap();
    assert!(crate::bridges::asks::counts(&said));
    let sending = tools.session(&session, NAME).unwrap();
    eventually_async("the call on its way", SOON, || sending.is_sending()).await;
    let halfway = Halfway {
        tools,
        client,
        serving,
        granted,
        asked,
        session: sending,
        _root: root,
        _present: Box::new(present),
    };
    (halfway, held)
}

fn questions(tools: &Tools) -> Questions {
    let store = crate::bridges::asks::presences(&tools.dir).unwrap();
    Questions::of(store.approvals(), "mainagent").unwrap()
}

impl Halfway {
    fn calls(&self) -> usize {
        let calls = std::fs::read_to_string(self.tools.dir.join("calls"));
        calls.unwrap_or_default().lines().count()
    }

    /// Does `act`, which waits for no tool.
    async fn meanwhile(&mut self, act: impl FnOnce() + Send + 'static) {
        let mut act = tokio::task::spawn_blocking(act);
        if let Ok(done) = tokio::time::timeout(SOON, &mut act).await {
            return done.unwrap();
        }
        // The thread that waits ends before the test does.
        self.read_on().await;
        act.await.unwrap();
        panic!("it waited for a tool that isn't reading");
    }

    /// Lets the tool read, and gives what its caller hears and how its
    /// question was settled.
    async fn read_on(&mut self) -> (String, Settled) {
        std::fs::write(self.tools.dir.join("read"), "").unwrap();
        self.heard().await
    }

    /// Has the tool close its output, once its session heard of it.
    async fn close(&self) {
        std::fs::write(self.tools.dir.join("close"), "").unwrap();
        eventually_async("its output's end", SOON, || self.session.ended()).await;
    }

    /// What the caller hears, and how its question was settled.
    async fn heard(&mut self) -> (String, Settled) {
        let mut answer = String::new();
        let read = self.client.read_to_string(&mut answer);
        let read = tokio::time::timeout(SOON, read).await;
        read.expect("the call is answered").unwrap();
        let ended = tokio::time::timeout(SOON, &mut self.serving).await;
        let _outcome = ended.expect("the call ends").unwrap();
        let (by, id) = &self.asked;
        let look = || match questions(self.tools).requested(by, id).unwrap() {
            Some(Found::Settled(settled)) => Some(*settled),
            _ => None,
        };
        (answer, eventually_async("it's settled", SOON, look).await)
    }
}

/// The owner, typing in `route`.
fn owner(route: &str) -> Ingress {
    Ingress {
        actor: sources::owner(),
        route: route.into(),
        surface: "telegram".into(),
        input_kind: InputKind::Typed,
    }
}

/// What every `/stop` takes, and whoever adds or removes a tool, waits for
/// no tool; and the call is made, once, when its tool reads on.
#[tokio::test]
async fn a_tool_that_isnt_reading_holds_up_its_own_call_alone() {
    let mut halfway = halfway().await;
    let dir = halfway.tools.dir.clone();
    let others = halfway.meanwhile(move || {
        let approvals = crate::bridges::asks::approvals(&dir).unwrap();
        let stops = Stops::of(&approvals, "mainagent").unwrap();
        stops
            .change("cli:other", Change::Stop, owner("cli:other"))
            .unwrap();
        let mut other = load(&dir, NAME).unwrap();
        other.name = "other".into();
        save(&dir, &other).unwrap();
    });
    others.await;
    let (answer, settled) = halfway.read_on().await;
    assert!(answer.contains("200 OK"), "{answer}");
    assert_eq!((halfway.calls(), settled.outcome), (1, Outcome::Ran));
}

/// What's stopped or taken away while a call is on its way isn't followed
/// by that call: the tool never has all of it, however it reads on, and its
/// owner hears that it was never made.
#[tokio::test]
async fn a_call_on_its_way_is_never_made_once_its_stopped_or_taken_away() {
    type Ends = fn(&Tools, &AtomicBool);
    let ends: [(&str, Ends); 4] = [
        ("no tool", |tools, _| {
            assert!(crate::bridges::tools::remove(&tools.dir, NAME).unwrap());
        }),
        ("paused", |tools, _| {
            link_sandbox_proxy::wire::pause(&tools.dir, &tools.sandbox, "a test").unwrap();
        }),
        ("taken from this sandbox", |_, granted| {
            granted.store(false, Ordering::SeqCst);
        }),
        ("conversation was stopped", |tools, _| {
            let approvals = crate::bridges::asks::approvals(&tools.dir).unwrap();
            let stops = Stops::of(&approvals, "mainagent").unwrap();
            stops.change(CHAT, Change::Stop, owner(CHAT)).unwrap();
            assert!(stops.none_going_out().unwrap(), "the stop waits for a tool");
        }),
    ];
    for (why, end) in ends {
        let mut halfway = halfway().await;
        let (tools, granted) = (halfway.tools, halfway.granted.clone());
        halfway.meanwhile(move || end(tools, &granted)).await;
        let (answer, settled) = halfway.read_on().await;
        assert!(answer.contains(why), "{why}: {answer}");
        assert_eq!(halfway.calls(), 0, "{why}");
        let Outcome::NeverMade { why: told } = settled.outcome else {
            panic!("{why}: never made, not {:?}", settled.outcome);
        };
        assert!(told.contains(why), "{why}: {told}");
    }
}

/// Another program's lock on the tools, as one that changes them holds it.
fn tools_lock(tools: &Tools) -> impl Sized + use<> {
    crate::bridges::tools::policy_fence(&tools.dir).unwrap()
}

/// A grant taken back while the call waits for another program's lock is
/// followed by no call.
#[tokio::test]
async fn a_grant_taken_back_while_a_lock_is_held_makes_no_call() {
    let (mut halfway, lock) = on_its_way(10, tools_lock).await;
    #[expect(clippy::disallowed_methods, reason = "past what a grant is good for")]
    tokio::time::sleep(crate::constants::GRANT_FRESH * 3).await;
    halfway.granted.store(false, Ordering::SeqCst);
    drop(lock);
    let (answer, settled) = halfway.read_on().await;
    assert!(answer.contains("taken from this sandbox"), "{answer}");
    assert_eq!(halfway.calls(), 0);
    assert!(matches!(settled.outcome, Outcome::NeverMade { .. }));
}

/// A tool that closes its output answers nothing more, so it's sent no
/// call: one on its way, or waiting for a lock, is never made, and its
/// caller hears so at once.
#[tokio::test]
async fn a_tool_that_closed_its_output_gets_no_call() {
    let mut halfway = halfway().await;
    halfway.close().await;
    let (_answer, settled) = halfway.heard().await;
    assert!(matches!(settled.outcome, Outcome::NeverMade { .. }));
    let (mut waiting, lock) = on_its_way(10, tools_lock).await;
    waiting.close().await;
    drop(lock);
    let (_answer, settled) = waiting.read_on().await;
    assert!(matches!(settled.outcome, Outcome::NeverMade { .. }));
    assert_eq!((halfway.calls(), waiting.calls()), (0, 0));
}
